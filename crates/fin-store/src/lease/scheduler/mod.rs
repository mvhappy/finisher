//! The beat and the scheduler thread per open project (spec 4 §4.9.3 "The holder: one
//! scheduler thread per open project"; U2 stage 3 Task 3).
//!
//! A server's per-branch leases ([`super::branch::BranchLease`]) are entries in one table per
//! project folder, server and process run ([`Handle`]), not threads. One `fin-lease-beat`
//! thread per table beats `leases/<hash>.beat` ([`super::beat`]) every
//! [`Params::heartbeat`] (5 s; 60 s on a sync folder) while the table is not empty:
//! 1. re-probes server time if due (as the project lease's heartbeat);
//! 2. runs the shared fence pass ([`pass`]): evidence against a branch loses it alone; a record
//!    that cannot be read withdraws that branch's trust only (lost alone once no pass has read
//!    it held for 2×TTL); only a listing error (`LEASE_CHECK`) is a failed beat, retried after
//!    1 s, as §3.5's;
//! 3. checks in memory that the one self-fence deadline has not passed;
//! 4. rewrites the beat with `beat + 1` and reads it back. The same device hash under another
//!    `run` is a live twin (§4.9.1 "Twins detected at run time"): `SERVER_ID_SHARED`, every
//!    lease of the table is lost and the id is marked shared (`server-id.shared`), so every
//!    store open under it refuses writes until the next open renews it;
//! 5. the due releases: each lease dropped while held (`LetGo`) whose fence no longer exists
//!    anywhere is released (its entry stays in the table, beaten for, until then), and so is a
//!    holder's release whose write failed (the authority retries it from the next beat on; the
//!    record reads held until it lands); then the idle releases ([`idle`]): a held lease whose
//!    branch showed no activity for its window, retried at the next beat when its write fails
//!    (the lease reads as held meanwhile). This step runs every poll, not only after a beat.
//!    A poll reads the clock once: its beat and its step 5 judge the same instant, so a release
//!    falling due at a beat's time comes after that beat, never in the poll before it.
//!
//! **One self-fence deadline**: the last beat that passed every step (or, before the first,
//! the acquisition that filled an empty table) + 2×TTL, for every lease of the table at once.
//! A branch whose record could not be read does not fail step 2; it has its own bound ([`pass`]).
//! Once it passes, or a twin is found, the table is fenced for good: the thread ends and an
//! acquisition after that starts a new table. A beat that finishes past the deadline revives
//! nothing.
//!
//! **`beat.lock`** ([`super::BeatLock`]): a table is made only by the process that holds its
//! server data's `beat.lock`, so the beat file has one writer per server data; another process
//! of the same server data finds it busy and follows. The process holds it for its whole life
//! (§4.9.3): one hold (`beat_lock::BeatHold`) is shared by every table of the run on that
//! lock and so by every lease and fence of them, and goes only with the last. A fenced table
//! keeps it while its leases live; its successor in this process shares it.

use std::collections::{BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

mod beating;
mod idle;
mod let_go;
mod pass;
#[cfg(any(test, feature = "test-hooks"))]
mod test_hooks;

pub(crate) use idle::Idle;
use idle::Watch;
pub(crate) use let_go::{LetGo, Released};
use let_go::{Pending, releases};
pub(crate) use pass::Mend;

use super::beat_lock::{self, BeatHold, BeatLock};
use super::clock::{ServerClock, lock};
use super::{JOIN_WAIT, LeaseLost, LostKind, Params, RETRY_AFTER, names};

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
    /// The restart shortcut may use this table's `beat.lock` (module docs of `beat_lock`).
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
    /// When a fence pass last found each lease held (monotonic, the pass's start), while it may
    /// be trusted.
    trust: HashMap<(String, u64), Instant>,
    /// When a pass last read each lease held, or its acquisition: the per-branch bound's clock
    /// ([`pass`]); a failed beat does not clear it.
    seen: HashMap<(String, u64), Instant>,
    /// Each held lease's repair of its own torn record ([`Mend`]).
    menders: HashMap<(String, u64), Arc<dyn Mend>>,
    /// Each held lease's idle window and release ([`idle`]).
    idle: HashMap<(String, u64), Watch>,
    /// Leases lost by the per-branch bound, still in `leases`, owed a release once let go.
    owed: BTreeSet<(String, u64)>,
    /// Leases a pass lost, and why (out of `leases`, or `owed`).
    evicted: HashMap<(String, u64), LeaseLost>,
    /// The last beat that passed every step, or the acquisition that filled an empty table.
    last_ok: Option<Instant>,
    lost: Option<LeaseLost>,
    /// The beat counter last written.
    counter: u64,
    beats: u64,
    failed: u64,
    /// Bumped by every [`Shared::untrust`]: a pass running across one stores no trust.
    distrusts: u64,
    /// Leases let go whose release step 5 wrote (or found written).
    released: u64,
    /// Leases let go whose record step 5 found another's: nothing written.
    not_ours: u64,
    /// Held leases step 5 released after their idle window.
    idle_released: u64,
    /// Release writes (idle, or a holder's that failed) that failed and wait for a retry.
    failed_releases: u64,
    /// Times step 5 ran (a test waits for it).
    steps: u64,
    /// Beats attempted (passed plus failed) as of the last step 5: a test waits for the step 5
    /// of the poll that made a given attempt.
    stepped: u64,
    fail_next: u32,
    stop: bool,
    exited: bool,
}

#[cfg(any(test, feature = "test-hooks"))]
#[derive(Default)]
struct Hooks {
    before_read_back: Option<Box<dyn FnOnce() + Send>>,
    during_pass: Option<Box<dyn FnOnce() + Send>>,
    during_fence_pass: Option<Box<dyn FnOnce() + Send>>,
    before_mend_write: Option<Box<dyn FnOnce() + Send>>,
    before_release_write: Option<Box<dyn FnOnce() + Send>>,
}

impl State {
    /// `entry` leaves the table, with everything kept for it.
    fn forget(&mut self, entry: &(String, u64)) {
        self.leases.remove(entry);
        self.trust.remove(entry);
        self.seen.remove(entry);
        self.menders.remove(entry);
        self.idle.remove(entry);
        self.owed.remove(entry);
        self.evicted.remove(entry);
    }
}

enum Failed {
    Retry,
    Lost(LeaseLost),
    Stopped,
}

/// The table of `who`, made (taking `beat.lock` when `lock` is given) unless one lives that is
/// not fenced. One past its deadline is fenced here: its thread may not have looked yet (#861),
/// and a lease joining it would be fenced with it right after it was taken.
pub(crate) fn join(who: &Who<'_>, lock: Option<&BeatLock>) -> Result<Arc<Handle>, Busy> {
    let key = (spelling(who.dot), who.own.to_string(), who.run.to_string());
    // Declared before the guard, so dropped after it: a table's last `Arc` runs its `Drop`,
    // which takes `tables()`.
    let old: Option<Arc<Handle>>;
    let mut t = super::clock::lock(tables());
    old = t.get(&key).and_then(Weak::upgrade);
    if let Some(h) = &old
        && h.shared.deadline().is_ok()
    {
        return Ok(h.clone());
    }
    let (held, shortcut) = match lock {
        None => (None, false),
        Some(l) => match beat_lock::hold_beat(&l.path, who.run) {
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

/// Whether a table of this process for server `own` and run `run`, on any path, still has
/// `(branch, epoch)` (held, or let go and awaiting its release) and is not fenced: then a lease
/// of this process may still write that record. A record of ours and our run that no table has
/// is a leftover of this process (its project folder renamed, so the registry's key by path no
/// longer finds it): nothing of ours writes it any more (`super::branch` observe).
pub(crate) fn held_anywhere(own: &str, run: &str, branch: &str, epoch: u64) -> bool {
    let entry = (branch.to_string(), epoch);
    let live: Vec<Arc<Handle>> = lock(tables())
        .iter()
        .filter(|(k, _)| k.1 == own && k.2 == run)
        .filter_map(|(_, h)| h.upgrade())
        .collect();
    live.iter().any(|h| {
        let s = lock(&h.shared.state);
        s.lost.is_none() && s.leases.contains(&entry)
    })
}

impl Handle {
    /// Whether the restart shortcut may use this table's `beat.lock`.
    pub(crate) fn shortcut(&self) -> bool {
        self.shared.shortcut
    }

    /// Adds `(branch, epoch)`, acquired at `stamped` (monotonic), with the repair of its own torn
    /// record and its idle release, starting the thread if it is not running. A fenced table
    /// refuses (`Err`: why).
    pub(crate) fn register(
        &self,
        branch: &str,
        epoch: u64,
        stamped: Instant,
        mend: Arc<dyn Mend>,
        idle: Arc<dyn Idle>,
    ) -> Result<(), LeaseLost> {
        let mut s = lock(&self.shared.state);
        if let Some(l) = &s.lost {
            return Err(l.clone());
        }
        if s.leases.is_empty() {
            s.last_ok = Some(s.last_ok.map_or(stamped, |t| t.max(stamped)));
        }
        let entry = (branch.to_string(), epoch);
        s.seen.insert(entry.clone(), stamped);
        s.menders.insert(entry.clone(), mend);
        s.idle.insert(entry.clone(), Watch::new(idle, stamped));
        s.leases.insert(entry);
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
                    self.shared.lose(LostKind::Unavailable, reason.clone());
                    self.shared.exited();
                    return Err(LeaseLost::lost(LostKind::Unavailable, reason));
                }
            }
        }
        Ok(())
    }

    /// Keeps `(branch, epoch)`, dropped while held or owed a release ([`Handle::owes`]), until
    /// step 5 releases it (module docs), not before `after` (a holder's release whose write
    /// failed waits for the next beat); a fenced or stopping table only removes it.
    pub(crate) fn let_go(&self, branch: &str, epoch: u64, lease: Box<dyn LetGo>, after: Duration) {
        let entry = (branch.to_string(), epoch);
        let mut s = lock(&self.shared.state);
        if s.lost.is_some() || s.stop || !s.leases.contains(&entry) {
            s.forget(&entry);
            return;
        }
        // Its lease is gone: nothing asks for its eviction or mends its record any more.
        s.owed.remove(&entry);
        s.evicted.remove(&entry);
        s.menders.remove(&entry);
        s.idle.remove(&entry);
        if !after.is_zero() {
            s.failed_releases += 1;
        }
        let not_before = self.shared.now() + after;
        s.let_go.push(Pending {
            entry,
            lease,
            not_before,
        });
    }

    /// Removes `(branch, epoch)` (the lease was released or lost), unless it is owed a release:
    /// that waits for its lease to be dropped ([`Handle::let_go`]).
    pub(crate) fn unregister(&self, branch: &str, epoch: u64) {
        let entry = (branch.to_string(), epoch);
        let mut s = lock(&self.shared.state);
        if !s.owed.contains(&entry) {
            s.forget(&entry);
        }
    }

    /// Whether `(branch, epoch)` was lost by the per-branch bound and is owed a release when
    /// its lease is dropped ([`pass`]).
    pub(crate) fn owes(&self, branch: &str, epoch: u64) -> bool {
        lock(&self.shared.state)
            .owed
            .contains(&(branch.to_string(), epoch))
    }

    /// The one self-fence deadline (module docs): `Err` once it passed or the table is fenced.
    pub(crate) fn deadline(&self) -> Result<(), LeaseLost> {
        self.shared.deadline()
    }

    /// [`Shared::untrust`] for `(branch, epoch)` (the holder's release, around its write).
    pub(crate) fn untrust(&self, branch: &str, epoch: u64) {
        self.shared.untrust(&(branch.to_string(), epoch));
    }

    /// Why the table is fenced, if it is.
    pub fn lost(&self) -> Option<String> {
        lock(&self.shared.state)
            .lost
            .as_ref()
            .map(|l| l.reason.clone())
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

    /// How long ago the last beat that passed every step was (or the acquisition that filled
    /// an empty table), by the lease's clock; `None` before either.
    pub fn since_beat(&self) -> Option<Duration> {
        let last = lock(&self.shared.state).last_ok?;
        Some(self.shared.now().saturating_duration_since(last))
    }

    /// Leases in the table (those let go but not released yet among them).
    pub fn held(&self) -> usize {
        lock(&self.shared.state).leases.len()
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

    /// `entry`'s trust withdrawn, and none stored by a pass running now ([`pass`]): called under
    /// the lease's I/O right before a release write and again right after it, so the lease's next
    /// fence runs a pass of its own whatever the write did (one that landed but counts as failed
    /// leaves the lease held while its record reads released).
    fn untrust(&self, entry: &(String, u64)) {
        let mut s = lock(&self.state);
        s.trust.remove(entry);
        s.distrusts += 1;
    }

    fn lose(&self, kind: LostKind, reason: String) {
        let mut s = lock(&self.state);
        if s.lost.is_none() {
            s.lost = Some(LeaseLost::lost(kind, reason));
        }
        self.wake.notify_all();
    }

    fn deadline(&self) -> Result<(), LeaseLost> {
        let now = self.now();
        let mut s = lock(&self.state);
        if s.lost.is_none()
            && !s.leases.is_empty()
            && s.last_ok.is_some_and(|t| now >= t + self.params.self_fence)
        {
            s.lost = Some(LeaseLost::lost(
                LostKind::SelfFenced,
                format!(
                    "self-fenced: no successful beat for {} s",
                    self.params.self_fence.as_secs()
                ),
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
        shared.lose(
            LostKind::Unavailable,
            "the beat thread panicked".to_string(),
        );
    }
    let mut n = lock(threads());
    if let Some(c) = n.get_mut(folder) {
        *c -= 1;
        if *c == 0 {
            n.remove(folder);
        }
    }
    drop(n);
    // Fenced: its leases' records are no longer written by this process (`Idle::stopped`).
    let fenced: Vec<Arc<dyn Idle>> = {
        let s = lock(&shared.state);
        match &s.lost {
            Some(_) => s.idle.values().map(|w| w.idle.clone()).collect(),
            None => Vec::new(),
        }
    };
    for idle in fenced {
        idle.stopped();
    }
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
        let now = s.now();
        if now >= next {
            let outcome = beating::beat(s);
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
        // 5. The due releases: leases let go, then the idle ones.
        releases(s, now);
        idle::releases(s, now);
        let mut st = lock(&s.state);
        st.steps += 1;
        st.stepped = st.beats + st.failed;
        drop(st);
        s.wake.notify_all();
    }
}

/// Test hook: the live `fin-lease-beat` threads on the folder whose `.finisher/` is `dot`.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn beat_threads_for_test(dot: &Path) -> usize {
    lock(threads()).get(&spelling(dot)).copied().unwrap_or(0)
}
