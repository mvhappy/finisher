//! The beat and the scheduler thread per open project (spec 4 §4.9.3 "The holder: one
//! scheduler thread per open project"; U2 stage 3 Task 3).
//!
//! A server's per-branch leases ([`super::branch::BranchLease`]) are entries in one table per
//! project folder, server and process run ([`Handle`]), not threads. One `fin-lease-beat`
//! thread per table beats `leases/<hash>.beat` ([`super::beat`]) every
//! [`Params::heartbeat`] (5 s; 60 s on a sync folder) while the table is not empty:
//! 1. re-probes server time if due (as the project lease's heartbeat);
//! 2. runs the shared fence pass ([`pass`]): evidence against a branch loses it alone; a pass
//!    that could not tell for any branch (a failed or torn read, a listing error) is a failed
//!    beat, retried after 1 s, as §3.5's;
//! 3. checks in memory that the one self-fence deadline has not passed;
//! 4. rewrites the beat with `beat + 1` and reads it back. The same device hash under another
//!    `run` is a live twin (§4.9.1 "Twins detected at run time"): `SERVER_ID_SHARED`, every
//!    lease of the table is lost and the id is marked shared (`server-id.shared`), so every
//!    store open under it refuses writes until the next open renews it;
//! 5. the due releases: each lease dropped while held (`LetGo`) whose fence no longer exists
//!    anywhere is released (its entry stays in the table, beaten for, until then); Task 5 adds
//!    the idle releases. This step runs every poll, not only after a beat.
//!
//! **One self-fence deadline**: the last beat that passed every step (or, before the first,
//! the acquisition that filled an empty table) + 2×TTL, for every lease of the table at once.
//! Once it passes, or a twin is found, the table is fenced for good: the thread ends and an
//! acquisition after that starts a new table. A beat that finishes past the deadline revives
//! nothing.
//!
//! **`beat.lock`** ([`super::BeatLock`]): a table is made only by the process that holds its
//! server data's `beat.lock`, so the beat file has one writer per server data; another process
//! of the same server data finds it busy and follows. The process holds it for its whole life
//! (§4.9.3): one hold (`server_lock::BeatHold`) is shared by every table of the run on that
//! lock and so by every lease and fence of them, and goes only with the last. A fenced table
//! keeps it while its leases live; its successor in this process shares it.

use std::collections::{BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread::JoinHandle;
use std::time::Instant;

mod let_go;
mod pass;

pub(crate) use let_go::{LetGo, Released};
use let_go::{Pending, releases};

use super::beat::{self, Beat};
use super::clock::{ServerClock, lock};
use super::server_lock::{self, BeatHold, BeatLock};
use super::{JOIN_WAIT, Params, RETRY_AFTER, names};
use crate::fsio;

/// What makes one table: the folder (`.finisher/`, as spelled), the device hash and the run.
type Key = (PathBuf, String, String);

fn tables() -> &'static Mutex<HashMap<Key, Weak<Handle>>> {
    static TABLES: OnceLock<Mutex<HashMap<Key, Weak<Handle>>>> = OnceLock::new();
    TABLES.get_or_init(Mutex::default)
}

/// Live beat threads per folder (a test hook counts them: [`beat_threads_for_test`]).
fn threads() -> &'static Mutex<HashMap<PathBuf, usize>> {
    static THREADS: OnceLock<Mutex<HashMap<PathBuf, usize>>> = OnceLock::new();
    THREADS.get_or_init(Mutex::default)
}

fn spelling(dot: &Path) -> PathBuf {
    std::fs::canonicalize(dot).unwrap_or_else(|_| dot.to_path_buf())
}

/// Who beats: the folder, this server (raw id and device hash), the run and the timing.
pub(crate) struct Who<'a> {
    pub dot: &'a Path,
    pub server_id: &'a str,
    pub own: &'a str,
    pub run: &'a str,
    pub params: &'a Params,
}

/// Another process of this server data holds `beat.lock`: it beats the project, this one
/// follows.
#[derive(Debug)]
pub(crate) struct Busy;

/// One server's table of held branch leases in one project folder, and its beat thread.
pub struct Handle {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

struct Shared {
    key: Key,
    /// `.finisher/leases/`.
    dir: PathBuf,
    own: String,
    run: String,
    server_id: String,
    params: Params,
    clock: Mutex<ServerClock>,
    /// `beat.lock`, this process's hold, shared (module docs); `None` without a lock.
    #[allow(dead_code)]
    beat_lock: Option<BeatHold>,
    /// Where a twin is marked.
    server_data: Option<PathBuf>,
    /// The restart shortcut may use this table's `beat.lock` (module docs of `server_lock`).
    shortcut: bool,
    /// One fence pass at a time ([`pass`]), so fences asking together share one.
    passing: Mutex<()>,
    state: Mutex<State>,
    wake: Condvar,
    #[cfg(any(test, feature = "test-hooks"))]
    hooks: Mutex<Hooks>,
}

#[derive(Default)]
struct State {
    leases: BTreeSet<(String, u64)>,
    /// Leases dropped while held, waiting for their release (step 5); still in `leases`.
    let_go: Vec<Pending>,
    /// When a fence pass last found each lease held (monotonic, the pass's start).
    trust: HashMap<(String, u64), Instant>,
    /// Leases a pass found evidence against, and why (out of `leases`).
    evicted: HashMap<(String, u64), String>,
    /// The last beat that passed every step, or the acquisition that filled an empty table.
    last_ok: Option<Instant>,
    lost: Option<String>,
    /// The beat counter last written.
    counter: u64,
    beats: u64,
    failed: u64,
    /// Leases let go whose release step 5 wrote (or found written).
    released: u64,
    /// Leases let go whose record step 5 found another's: nothing written.
    not_ours: u64,
    fail_next: u32,
    stop: bool,
    exited: bool,
}

#[cfg(any(test, feature = "test-hooks"))]
#[derive(Default)]
struct Hooks {
    before_read_back: Option<Box<dyn FnOnce() + Send>>,
}

enum Failed {
    Retry,
    Lost(String),
    Stopped,
}

/// The table of `who`, made (taking `beat.lock` when `lock` is given) unless one lives that is
/// not fenced.
pub(crate) fn join(who: &Who<'_>, lock: Option<&BeatLock>) -> Result<Arc<Handle>, Busy> {
    let key = (spelling(who.dot), who.own.to_string(), who.run.to_string());
    let mut t = super::clock::lock(tables());
    if let Some(h) = t.get(&key).and_then(Weak::upgrade)
        && h.lost().is_none()
    {
        return Ok(h);
    }
    let (held, shortcut) = match lock {
        None => (None, false),
        Some(l) => match server_lock::hold_beat(&l.path, who.run) {
            Ok(Some(h)) => (Some(h), l.shortcut && l.id == who.server_id),
            Ok(None) => (None, false),
            Err(()) => return Err(Busy),
        },
    };
    let shared = Arc::new(Shared {
        dir: who.dot.join(names::LEASES_DIR),
        own: who.own.to_string(),
        run: who.run.to_string(),
        server_id: who.server_id.to_string(),
        clock: Mutex::new(ServerClock::new(who.dot, who.own, who.params.clock.clone())),
        params: who.params.clone(),
        beat_lock: held,
        server_data: lock.map(|l| l.server_data.clone()),
        shortcut,
        passing: Mutex::default(),
        state: Mutex::default(),
        wake: Condvar::new(),
        #[cfg(any(test, feature = "test-hooks"))]
        hooks: Mutex::default(),
        key: key.clone(),
    });
    let h = Arc::new(Handle {
        shared,
        thread: Mutex::new(None),
    });
    t.insert(key, Arc::downgrade(&h));
    Ok(h)
}

impl Handle {
    /// Whether the restart shortcut may use this table's `beat.lock`.
    pub(crate) fn shortcut(&self) -> bool {
        self.shared.shortcut
    }

    /// Adds `(branch, epoch)`, acquired at `stamped` (monotonic), starting the thread if it is
    /// not running. A fenced table refuses (`Err`: why).
    pub(crate) fn register(
        &self,
        branch: &str,
        epoch: u64,
        stamped: Instant,
    ) -> Result<(), String> {
        let mut s = lock(&self.shared.state);
        if let Some(l) = &s.lost {
            return Err(l.clone());
        }
        if s.leases.is_empty() {
            s.last_ok = Some(s.last_ok.map_or(stamped, |t| t.max(stamped)));
        }
        s.leases.insert((branch.to_string(), epoch));
        drop(s);
        let mut thread = lock(&self.thread);
        if thread.is_none() {
            let shared = self.shared.clone();
            let folder = self.shared.key.0.clone();
            *lock(threads()).entry(folder.clone()).or_default() += 1;
            let spawned = std::thread::Builder::new()
                .name("fin-lease-beat".into())
                .spawn(move || run(&shared, &folder));
            match spawned {
                Ok(t) => *thread = Some(t),
                Err(e) => {
                    let mut n = lock(threads());
                    if let Some(c) = n.get_mut(&self.shared.key.0) {
                        *c -= 1;
                    }
                    drop(n);
                    let reason = format!("cannot start the beat thread: {e}");
                    self.shared.lose(reason.clone());
                    self.shared.exited();
                    return Err(reason);
                }
            }
        }
        Ok(())
    }

    /// Keeps `(branch, epoch)`, dropped while held, until step 5 releases it (module docs); a
    /// fenced or stopping table only removes it.
    pub(crate) fn let_go(&self, branch: &str, epoch: u64, lease: Box<dyn LetGo>) {
        let entry = (branch.to_string(), epoch);
        let mut s = lock(&self.shared.state);
        if s.lost.is_some() || s.stop || !s.leases.contains(&entry) {
            s.leases.remove(&entry);
            s.trust.remove(&entry);
            s.evicted.remove(&entry);
            return;
        }
        let not_before = self.shared.now();
        s.let_go.push(Pending {
            entry,
            lease,
            not_before,
        });
    }

    /// Removes `(branch, epoch)` (the lease was released or lost).
    pub(crate) fn unregister(&self, branch: &str, epoch: u64) {
        let entry = (branch.to_string(), epoch);
        let mut s = lock(&self.shared.state);
        s.leases.remove(&entry);
        s.trust.remove(&entry);
        s.evicted.remove(&entry);
    }

    /// The one self-fence deadline (module docs): `Err` once it passed or the table is fenced.
    pub(crate) fn deadline(&self) -> Result<(), String> {
        self.shared.deadline()
    }

    /// Why the table is fenced, if it is.
    pub fn lost(&self) -> Option<String> {
        lock(&self.shared.state).lost.clone()
    }

    /// Beats that passed every step so far.
    pub fn beats(&self) -> u64 {
        lock(&self.shared.state).beats
    }

    /// Beats that failed and were retried.
    pub fn failed_beats(&self) -> u64 {
        lock(&self.shared.state).failed
    }

    /// Leases dropped while held that the beat released (step 5).
    pub fn released(&self) -> u64 {
        lock(&self.shared.state).released
    }

    /// Leases in the table (those let go but not released yet among them).
    pub fn held(&self) -> usize {
        lock(&self.shared.state).leases.len()
    }

    /// Test hook: the next `n` beats fail before touching the folder (`u32::MAX`: all).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn fail_beats(&self, n: u32) {
        lock(&self.shared.state).fail_next = n;
    }

    /// Test hook: the next beat runs `f` between its write and its read-back.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn before_next_read_back(&self, f: impl FnOnce() + Send + 'static) {
        lock(&self.shared.hooks).before_read_back = Some(Box::new(f));
    }

    /// Test hook: waits (real time, up to 5 s) until beats passed plus beats failed reach
    /// `n`, or the table is fenced; the number reached.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn wait_attempts(&self, n: u64) -> u64 {
        let s = lock(&self.shared.state);
        let (s, _) = self
            .shared
            .wake
            .wait_timeout_while(s, std::time::Duration::from_secs(5), |s| {
                s.beats + s.failed < n && s.lost.is_none()
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.beats + s.failed
    }
}

impl std::fmt::Debug for Handle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = lock(&self.shared.state);
        f.debug_struct("scheduler::Handle")
            .field("dir", &self.shared.dir)
            .field("leases", &s.leases)
            .field("beats", &s.beats)
            .field("lost", &s.lost)
            .finish()
    }
}

impl Drop for Handle {
    /// Stops the thread, waiting up to [`JOIN_WAIT`] for it (one stuck in I/O keeps
    /// `beat.lock` until it ends and checks `stop` before any write).
    fn drop(&mut self) {
        let shared = &self.shared;
        let thread = lock(&self.thread).take();
        let mut s = lock(&shared.state);
        s.stop = true;
        shared.wake.notify_all();
        let (s, _) = shared
            .wake
            .wait_timeout_while(s, JOIN_WAIT, |s| !s.exited && thread.is_some())
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let done = s.exited;
        drop(s);
        if done && let Some(t) = thread {
            let _ = t.join();
        }
        let mut t = lock(tables());
        if t.get(&shared.key).is_some_and(|w| w.strong_count() == 0) {
            t.remove(&shared.key);
        }
    }
}

impl Shared {
    fn now(&self) -> Instant {
        self.params.clock.now()
    }

    fn lose(&self, reason: String) {
        let mut s = lock(&self.state);
        if s.lost.is_none() {
            s.lost = Some(reason);
        }
        self.wake.notify_all();
    }

    fn deadline(&self) -> Result<(), String> {
        let now = self.now();
        let mut s = lock(&self.state);
        if s.lost.is_none()
            && !s.leases.is_empty()
            && s.last_ok.is_some_and(|t| now >= t + self.params.self_fence)
        {
            s.lost = Some(format!(
                "self-fenced: no successful beat for {} s",
                self.params.self_fence.as_secs()
            ));
            self.wake.notify_all();
        }
        match &s.lost {
            Some(l) => Err(l.clone()),
            None => Ok(()),
        }
    }

    /// The thread ended: nothing of this table writes any more (`beat.lock` stays with the
    /// table's leases, module docs).
    fn exited(&self) {
        let mut s = lock(&self.state);
        s.exited = true;
        s.let_go.clear();
        drop(s);
        self.wake.notify_all();
    }
}

fn run(shared: &Arc<Shared>, folder: &Path) {
    if catch_unwind(AssertUnwindSafe(|| beat_until_stopped(shared))).is_err() {
        shared.lose("the beat thread panicked".to_string());
    }
    let mut n = lock(threads());
    if let Some(c) = n.get_mut(folder) {
        *c -= 1;
        if *c == 0 {
            n.remove(folder);
        }
    }
    drop(n);
    shared.exited();
}

fn beat_until_stopped(s: &Shared) {
    let mut next = s.now();
    loop {
        {
            let st = lock(&s.state);
            if st.stop || st.lost.is_some() {
                return;
            }
            let (st, _) = s
                .wake
                .wait_timeout(st, s.params.poll)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if st.stop || st.lost.is_some() {
                return;
            }
            // Nothing held: nothing to keep alive, and no deadline runs.
            if st.leases.is_empty() {
                continue;
            }
        }
        if s.deadline().is_err() {
            return;
        }
        if s.now() >= next {
            let outcome = beat(s);
            let mut st = lock(&s.state);
            match outcome {
                Ok(stamped) => {
                    st.beats += 1;
                    next = stamped + s.params.heartbeat;
                }
                Err(Failed::Retry) => {
                    // §3.5: the next fence runs a pass rather than trust one from before, or
                    // one still running (`failed` is what a pass checks before storing trust).
                    st.trust.clear();
                    st.failed += 1;
                    next = s.now() + RETRY_AFTER;
                }
                Err(Failed::Lost(reason)) => {
                    st.lost.get_or_insert(reason);
                    s.wake.notify_all();
                    return;
                }
                Err(Failed::Stopped) => return,
            }
            s.wake.notify_all();
        }
        // 5. The due releases (Task 5 adds the idle ones).
        releases(s);
    }
}

/// One beat (module docs). Returns the monotonic instant it started, which a pass moves the
/// deadline to.
fn beat(s: &Shared) -> Result<Instant, Failed> {
    let started = s.now();
    {
        let mut st = lock(&s.state);
        if st.fail_next > 0 {
            st.fail_next = st.fail_next.saturating_sub(1);
            return Err(Failed::Retry);
        }
    }
    // 1. Server time.
    let stamp = {
        let mut clock = lock(&s.clock);
        if clock.needs_probe(started) {
            let _ = clock.probe();
        }
        clock.now_server_ms(s.now())
    };
    let Some(stamp) = stamp else {
        return Err(Failed::Retry);
    };
    // 2. The shared fence pass.
    pass::step(s).map_err(|()| Failed::Retry)?;
    // 3. The deadline, in memory, right before writing.
    let previous = in_memory(s)?;
    let counter = lock(&s.state).counter;
    let n = if counter > 0 {
        counter
    } else {
        read_counter(s)
    } + 1;
    // 4. Write, then read back.
    if crate::reserved::no_links(&s.dir).is_err() {
        return Err(Failed::Retry);
    }
    let path = s.dir.join(names::beat(&s.own));
    let bytes = beat::encode(&Beat::new(&s.own, &s.run, n, stamp));
    if fsio::write_in_place_or_create(&path, &bytes).is_err() {
        return Err(Failed::Retry);
    }
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(f) = lock(&s.hooks).before_read_back.take() {
        f();
    }
    match fsio::read_uncached_once(&path)
        .ok()
        .and_then(|b| beat::decode(&b))
    {
        Some(b) if b.server_id == s.own && b.run != s.run => {
            return Err(Failed::Lost(twin(s, &b.run)));
        }
        Some(b) if b.server_id == s.own && b.beat >= n => {}
        // Torn, missing (deleted: the next beat creates it again) or an older beat of ours.
        _ => return Err(Failed::Retry),
    }
    // The deadline again, from the previous success: a beat finishing past it revives nothing.
    if s.now() >= previous + s.params.self_fence {
        s.deadline().map_err(Failed::Lost)?;
    }
    let mut st = lock(&s.state);
    if st.stop {
        return Err(Failed::Stopped);
    }
    st.lost
        .as_ref()
        .map_or(Ok(()), |l| Err(Failed::Lost(l.clone())))?;
    st.counter = n;
    st.last_ok = Some(started);
    Ok(started)
}

/// Step 3: not stopped, not fenced; the last success.
fn in_memory(s: &Shared) -> Result<Instant, Failed> {
    s.deadline().map_err(Failed::Lost)?;
    let st = lock(&s.state);
    if st.stop {
        return Err(Failed::Stopped);
    }
    Ok(st.last_ok.unwrap_or_else(|| s.now()))
}

/// The counter in our beat file (any run of ours), so a new run's beats count on.
fn read_counter(s: &Shared) -> u64 {
    fsio::read_uncached_once(&s.dir.join(names::beat(&s.own)))
        .ok()
        .and_then(|b| beat::decode(&b))
        .filter(|b| b.server_id == s.own)
        .map_or(0, |b| b.beat)
}

/// A read-back naming our device hash under another run: a live twin (module docs). The id
/// is marked shared so every store open under it refuses writes until the next open renews it.
fn twin(s: &Shared, run: &str) -> String {
    if let Some(data) = &s.server_data {
        let _ = crate::server_id::mark_shared(data, &s.server_id);
    }
    format!(
        "SERVER_ID_SHARED: the beat read back under another run ({run}): another live server uses this server's id; every branch lease is let go until the next open renews the id"
    )
}

/// Test hook: the live `fin-lease-beat` threads on the folder whose `.finisher/` is `dot`.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn beat_threads_for_test(dot: &Path) -> usize {
    lock(threads()).get(&spelling(dot)).copied().unwrap_or(0)
}
