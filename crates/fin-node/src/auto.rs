//! Automatic maintenance (spec §3.10): the daily backup and compaction a tick finds due
//! (`Store::due_work`). Neither ever makes a call fail with `ENGINE_BUSY`:
//!
//! - **When:** only once the engine has been quiet for [`AUTO_IDLE`] (no short call since, nor
//!   since the open), or the work has waited [`AUTO_DEFER_MAX`] since it was first found due.
//! - **Backup:** off the store, on a thread of its own (`fin-node-backup`): the store hands
//!   out a `DailyBackup` and keeps serving calls while it copies, verifies and moves the copy
//!   into place on its own connection (a WAL snapshot; `fin_store::backup` module docs). A
//!   long call (`verify`, `rebuild`, …, `close`) cancels it first and waits for it to stop; a
//!   cancelled backup is due again (and still waits for a quiet engine).
//! - **Compaction:** on the maintenance thread, one step per tick (a manifest's phase 2 or a
//!   branch's phase 1), through the tick's step-by-step access
//!   (`Store::run_due_compaction_step_phased`): its folder I/O (the fresh reads, the pack
//!   writes, the fences) runs without the store mutex, so calls answer meanwhile; the checks
//!   against the database and each delete take it briefly (fin-store's `compact` module docs,
//!   "Locking"). A long call that takes the store meanwhile ends the step there.
//!
//! - **Seed rebuild** (#578, spec 4 §3.8): a database whose seed differs from the log is
//!   rebuilt off the store on a thread of its own (`fin-node-seed-rebuild`,
//!   `fin_store::SeedRebuild`) and swapped in under the store mutex by
//!   `Store::finish_seed_rebuild` (local work only), so no call meets `ENGINE_BUSY`; until
//!   then the affected branches answer `CATCHING_UP`. Never beside the backup (one waits for
//!   the other), and no compaction step starts while it runs. A long call (`close` too)
//!   cancels it and waits for it to stop; what it built is dropped, and it is due again.
//!
//! A compaction failure is a non-fatal `error` event; a panic, in a step under the mutex or in
//! its folder I/O between steps, a fatal one (the engine is dead and the maintenance thread
//! ends). A failed backup is retried after the store's retry
//! wait (10 min).

use std::panic::{AssertUnwindSafe, catch_unwind};
#[cfg(feature = "test-hooks")]
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use fin_store::{
    BackupCancel, BackupOutcome, DailyBackup, RebuildCancel, SeedRebuild, SeedRebuildOutcome,
};

use crate::engine::{Shared, State, lock};

/// How long the engine must be quiet (no short call) before automatic work starts.
pub(crate) const AUTO_IDLE: Duration = Duration::from_secs(30);
/// Work found due this long ago starts even while calls keep coming.
pub(crate) const AUTO_DEFER_MAX: Duration = Duration::from_secs(10 * 60);

/// What a backup thread hands back when it could not report to the store itself (a long call
/// had it).
type Unreported = Option<(DailyBackup, BackupOutcome)>;

struct Running {
    cancel: Arc<BackupCancel>,
    thread: JoinHandle<Unreported>,
}

/// What a seed rebuild thread hands back when it could not report to the store itself.
type UnreportedRebuild = Option<(SeedRebuild, SeedRebuildOutcome)>;

struct RunningRebuild {
    cancel: Arc<RebuildCancel>,
    thread: JoinHandle<UnreportedRebuild>,
}

/// An engine's automatic-work state.
pub(crate) struct Auto {
    base: Instant,
    /// Milliseconds after `base` of the last short call (0: none since the open).
    last_call: AtomicU64,
    backup_since: Mutex<Option<Instant>>,
    compaction_since: Mutex<Option<Instant>>,
    backup: Mutex<Option<Running>>,
    /// What a finished backup could not tell the store when its slot was reaped (a long call
    /// had the store): the long call takes it ([`stop_backup`]), or the next reap tells the
    /// store. Written only under the `backup` lock.
    backup_unreported: Mutex<Unreported>,
    rebuild_since: Mutex<Option<Instant>>,
    rebuild: Mutex<Option<RunningRebuild>>,
    /// Test hooks: the quiet time required (`u64::MAX`: [`AUTO_IDLE`]), the pause inside
    /// each backup and at the end of each seed rebuild's build.
    idle_ms: AtomicU64,
    pause_ms: AtomicU64,
    rebuild_pause_ms: AtomicU64,
    /// Test hooks: the next seed rebuild's reconnect fails; the next reap of a running backup
    /// is held ([`hold_reap_for_test`]: 0 off, 1 armed, 2 holding, then 3 released in order, 4
    /// not: the backup had finished before the long call took the store, or the wait timed out).
    #[cfg(feature = "test-hooks")]
    fail_reconnect: AtomicBool,
    #[cfg(feature = "test-hooks")]
    reap_hold: AtomicU8,
    /// Test hook: backups started, and outcomes told to the store ([`report_backup`]).
    #[cfg(feature = "test-hooks")]
    backup_counts: [AtomicU32; 2],
    /// Test hook: what the last [`stop_seed_rebuild`] found (0 none, 1 cancelled, 2 built, 3
    /// failed, 4 reported).
    #[cfg(feature = "test-hooks")]
    rebuild_stop: AtomicU8,
}

impl Default for Auto {
    fn default() -> Auto {
        Auto {
            base: Instant::now(),
            last_call: AtomicU64::new(0),
            backup_since: Mutex::new(None),
            compaction_since: Mutex::new(None),
            backup: Mutex::new(None),
            backup_unreported: Mutex::new(None),
            rebuild_since: Mutex::new(None),
            rebuild: Mutex::new(None),
            idle_ms: AtomicU64::new(u64::MAX),
            pause_ms: AtomicU64::new(0),
            rebuild_pause_ms: AtomicU64::new(0),
            #[cfg(feature = "test-hooks")]
            fail_reconnect: AtomicBool::new(false),
            #[cfg(feature = "test-hooks")]
            reap_hold: AtomicU8::new(0),
            #[cfg(feature = "test-hooks")]
            backup_counts: [AtomicU32::new(0), AtomicU32::new(0)],
            #[cfg(feature = "test-hooks")]
            rebuild_stop: AtomicU8::new(0),
        }
    }
}

impl Auto {
    /// A short call ran: automatic work waits for the engine to be quiet again.
    pub(crate) fn touch(&self) {
        let ms = u64::try_from(self.base.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last_call.store(ms.max(1), Ordering::SeqCst);
    }

    fn quiet_for(&self) -> Duration {
        let last = Duration::from_millis(self.last_call.load(Ordering::SeqCst));
        self.base.elapsed().saturating_sub(last)
    }

    fn idle(&self) -> Duration {
        match self.idle_ms.load(Ordering::SeqCst) {
            u64::MAX => AUTO_IDLE,
            ms => Duration::from_millis(ms),
        }
    }

    /// Whether due work (first seen due at `since`, updated here) may start now.
    fn may_start(&self, since: &Mutex<Option<Instant>>, due: bool) -> bool {
        let mut since = lock(since);
        if !due {
            *since = None;
            return false;
        }
        let first = *since.get_or_insert_with(Instant::now);
        ready(self.quiet_for(), self.idle(), first.elapsed())
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn set_idle_for_test(&self, ms: u64) {
        self.idle_ms.store(ms, Ordering::SeqCst);
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn set_backup_pause_for_test(&self, ms: u64) {
        self.pause_ms.store(ms, Ordering::SeqCst);
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn set_rebuild_pause_for_test(&self, ms: u64) {
        self.rebuild_pause_ms.store(ms, Ordering::SeqCst);
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn fail_next_reconnect_for_test(&self) {
        self.fail_reconnect.store(true, Ordering::SeqCst);
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn hold_next_reap_for_test(&self) {
        self.reap_hold.store(1, Ordering::SeqCst);
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn reap_hold_for_test(&self) -> &'static str {
        match self.reap_hold.load(Ordering::SeqCst) {
            1 => "armed",
            2 => "holding",
            3 => "inOrder",
            4 => "outOfOrder",
            _ => "off",
        }
    }

    /// Backups started, and outcomes told to the store.
    #[cfg(feature = "test-hooks")]
    pub(crate) fn backup_counts_for_test(&self) -> Vec<u32> {
        self.backup_counts
            .iter()
            .map(|n| n.load(Ordering::SeqCst))
            .collect()
    }

    /// What the last [`stop_seed_rebuild`] found the rebuild had done.
    #[cfg(feature = "test-hooks")]
    pub(crate) fn rebuild_stop_for_test(&self) -> &'static str {
        match self.rebuild_stop.load(Ordering::SeqCst) {
            1 => "cancelled",
            2 => "built",
            3 => "failed",
            4 => "reported",
            _ => "none",
        }
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn rebuild_running(&self) -> bool {
        lock(&self.rebuild)
            .as_ref()
            .is_some_and(|r| !r.thread.is_finished())
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn backup_running(&self) -> bool {
        lock(&self.backup)
            .as_ref()
            .is_some_and(|r| !r.thread.is_finished())
    }
}

/// The start rule (module docs): quiet for `idle`, or due for [`AUTO_DEFER_MAX`].
fn ready(quiet: Duration, idle: Duration, due_for: Duration) -> bool {
    quiet >= idle || due_for >= AUTO_DEFER_MAX
}

/// After each tick: starts the due backup, runs a due compaction step. `false` once the
/// engine is dead (a compaction panicked).
pub(crate) fn after_tick(inner: &Shared) -> bool {
    let (due, rebuild_due) = match &*lock(&inner.state) {
        State::Open(s) => (s.due_work(), s.seed_rebuild_due()),
        _ => return true,
    };
    let auto = &inner.auto;
    let idle_backup = !backup_running(inner);
    let idle_rebuild = !rebuild_running(inner);
    // Never beside each other: whichever runs, the other waits for it.
    if auto.may_start(&auto.rebuild_since, rebuild_due && idle_rebuild) && idle_backup {
        start_rebuild(inner);
    }
    let idle_rebuild = !rebuild_running(inner);
    if auto.may_start(&auto.backup_since, due.backup && idle_backup) && idle_rebuild {
        start_backup(inner);
    }
    // Not while a seed rebuild builds: its swap must not land between a step's checks and
    // its deletes (a step runs to its end before the next tick starts anything).
    if auto.may_start(&auto.compaction_since, due.compaction) && !rebuild_running(inner) {
        return compaction_step(inner);
    }
    true
}

fn backup_running(inner: &Shared) -> bool {
    let mut slot = lock(&inner.auto.backup);
    #[cfg(feature = "test-hooks")]
    hold_reap_for_test(inner, slot.as_ref());
    let mut done = lock(&inner.auto.backup_unreported).take();
    if slot.as_ref().is_some_and(|r| r.thread.is_finished())
        && let Some(r) = slot.take()
    {
        // It reported to the store itself (the store was there when it finished), or a long
        // call had the store: its outcome is told now (#762).
        done = r.thread.join().ok().flatten().or(done);
    }
    if let Some((job, outcome)) = done {
        match &mut *lock(&inner.state) {
            State::Open(s) => report_backup(inner, s, &job, &outcome),
            // Kept for the long call that has the store (`stop_backup`).
            _ => *lock(&inner.auto.backup_unreported) = Some((job, outcome)),
        }
    }
    slot.is_some()
}

/// Test hook: an armed reap of a running backup waits here, holding the slot (so a long call's
/// [`stop_backup`] waits too), until a long call has the store, then until the backup has
/// finished: the backup could not tell the store, and this reap finds the store `Busy` (#762).
#[cfg(feature = "test-hooks")]
fn hold_reap_for_test(inner: &Shared, running: Option<&Running>) {
    let Some(r) = running else { return };
    let hold = &inner.auto.reap_hold;
    if hold
        .compare_exchange(1, 2, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let end = Instant::now() + Duration::from_secs(30);
    let wait = |done: &dyn Fn() -> bool| {
        while !done() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        done()
    };
    let busy = wait(&|| matches!(*lock(&inner.state), State::Busy { .. }));
    let in_order = busy && !r.thread.is_finished() && wait(&|| r.thread.is_finished());
    hold.store(if in_order { 3 } else { 4 }, Ordering::SeqCst);
}

fn start_backup(inner: &Shared) {
    // Held until the thread is recorded, so a long call that takes the store meanwhile either
    // finds no backup to hand out or this one to cancel (`stop_backup`).
    let mut slot = lock(&inner.auto.backup);
    let job = match &mut *lock(&inner.state) {
        State::Open(s) => s.take_due_backup(),
        _ => None,
    };
    let Some(job) = job else { return };
    let cancel = Arc::new(BackupCancel::default());
    cancel.pause_for_test(inner.auto.pause_ms.load(Ordering::SeqCst));
    let (shared, c) = (inner.clone(), cancel.clone());
    let spawned = std::thread::Builder::new()
        .name("fin-node-backup".to_string())
        .spawn(move || {
            let outcome = catch_unwind(AssertUnwindSafe(|| job.run(&c))).unwrap_or_else(|_| {
                BackupOutcome::Failed(
                    fin_core::CoreError::new("INTERNAL", "the backup panicked").into(),
                )
            });
            match &mut *lock(&shared.state) {
                State::Open(s) => {
                    report_backup(&shared, s, &job, &outcome);
                    None
                }
                _ => Some((job, outcome)),
            }
        });
    // Not started: due again at the next poll.
    if let Ok(thread) = spawned {
        #[cfg(feature = "test-hooks")]
        inner.auto.backup_counts[0].fetch_add(1, Ordering::SeqCst);
        *slot = Some(Running { cancel, thread });
        *lock(&inner.auto.backup_since) = None;
    }
}

/// Tells the store what an automatic backup did (every path: the backup's own thread, a reap,
/// a long call's [`stop_backup`]).
pub(crate) fn report_backup(
    inner: &Shared,
    s: &mut fin_store::Store,
    job: &DailyBackup,
    outcome: &BackupOutcome,
) {
    #[cfg(feature = "test-hooks")]
    inner.auto.backup_counts[1].fetch_add(1, Ordering::SeqCst);
    let _ = inner;
    s.finish_backup(job, outcome);
}

/// Cancels a running automatic backup and waits for it to stop (a long call, `close`). What
/// it did, when it could not tell the store (the caller has the store now).
pub(crate) fn stop_backup(inner: &Shared) -> Unreported {
    // Under the slot's lock, as a reap keeps an outcome.
    let (running, kept) = {
        let mut slot = lock(&inner.auto.backup);
        (slot.take(), lock(&inner.auto.backup_unreported).take())
    };
    let Some(running) = running else { return kept };
    running.cancel.cancel();
    running.thread.join().ok().flatten().or(kept)
}

fn rebuild_running(inner: &Shared) -> bool {
    let mut slot = lock(&inner.auto.rebuild);
    if slot.as_ref().is_some_and(|r| r.thread.is_finished()) {
        // It reported to the store itself (the store was there when it finished), or a long
        // call had the store: what it built is dropped (it is due again).
        if let Some(r) = slot.take()
            && let Ok(Some((_, outcome))) = r.thread.join()
        {
            outcome.discard();
        }
    }
    slot.is_some()
}

fn start_rebuild(inner: &Shared) {
    // Held until the thread is recorded, so a long call that takes the store meanwhile either
    // finds no rebuild to hand out or this one to cancel (`stop_seed_rebuild`).
    let mut slot = lock(&inner.auto.rebuild);
    let job = match &mut *lock(&inner.state) {
        State::Open(s) => s.take_due_seed_rebuild(),
        _ => None,
    };
    let Some(job) = job else { return };
    let cancel = Arc::new(RebuildCancel::default());
    cancel.pause_for_test(inner.auto.rebuild_pause_ms.load(Ordering::SeqCst));
    let (shared, c) = (inner.clone(), cancel.clone());
    let spawned = std::thread::Builder::new()
        .name("fin-node-seed-rebuild".to_string())
        .spawn(move || {
            let outcome = catch_unwind(AssertUnwindSafe(|| job.run(&c))).unwrap_or_else(|_| {
                SeedRebuildOutcome::Failed(
                    fin_core::CoreError::new("INTERNAL", "the seed rebuild panicked").into(),
                )
            });
            let mut guard = lock(&shared.state);
            let State::Open(s) = &mut *guard else {
                return Some((job, outcome));
            };
            #[cfg(feature = "test-hooks")]
            if shared.auto.fail_reconnect.swap(false, Ordering::SeqCst) {
                // fin-store's hook is per thread: armed on this one, which swaps.
                fin_store::fail_next_rebuild_reconnect_for_test();
            }
            // A swap is local work under the mutex, never a long call (spec 4 §3.10). Its
            // `rebuilt` event reaches the fonts and JS with the next tick's events.
            if let Err(payload) =
                catch_unwind(AssertUnwindSafe(|| s.finish_seed_rebuild(&job, outcome)))
            {
                // The store may be half swapped: the engine is dead, as after a tick's panic.
                let store = std::mem::replace(&mut *guard, State::Panicked);
                drop(guard);
                let _ = catch_unwind(AssertUnwindSafe(move || drop(store)));
                let e = crate::panic_error(payload.as_ref());
                shared
                    .events
                    .emit(crate::maintenance::error_json(&serde_json::json!(e), true));
            }
            None
        });
    // Not started: due again at the next poll.
    if let Ok(thread) = spawned {
        *slot = Some(RunningRebuild { cancel, thread });
        *lock(&inner.auto.rebuild_since) = None;
    }
}

/// Cancels a running seed rebuild and waits for it to stop (a long call, `close`); what it
/// built and could not hand to the store is dropped (it is due again).
pub(crate) fn stop_seed_rebuild(inner: &Shared) {
    let Some(running) = lock(&inner.auto.rebuild).take() else {
        return;
    };
    running.cancel.cancel();
    let joined = running.thread.join();
    #[cfg(feature = "test-hooks")]
    inner.auto.rebuild_stop.store(
        match &joined {
            Ok(Some((_, SeedRebuildOutcome::Cancelled))) => 1,
            Ok(Some((_, SeedRebuildOutcome::Built(_)))) => 2,
            Ok(Some((_, SeedRebuildOutcome::Failed(_)))) | Err(_) => 3,
            Ok(None) => 4,
        },
        Ordering::SeqCst,
    );
    if let Ok(Some((_, outcome))) = joined {
        outcome.discard();
    }
}

fn compaction_step(inner: &Shared) -> bool {
    crate::maintenance::phased(inner, false, |access| {
        fin_store::Store::run_due_compaction_step_phased(access).map(|_| ())
    })
}
