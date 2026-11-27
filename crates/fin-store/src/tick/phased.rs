//! The phased tick ([`Store::tick_phased`]): a tick's folder I/O runs without the store, so
//! short calls (reads, commits) are not held up by a follower's import or a holder's export
//! (module docs, "Locking").

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use fin_core::CoreError;

use super::{TickOptions, TickReport, poll_every};
use crate::export;
use crate::import::{ImportPlan, ImportRead, ImportReport};
use crate::lease::LeaseLost;
use crate::lease::authority::LeaseFence;
use crate::{Store, StoreError};

/// Where a phased tick finds the store between its steps ([`Store::tick_phased`]): typically
/// a mutex the caller's other threads share it through.
pub trait StoreAccess {
    /// Runs `f` on the store (under the caller's lock), or `None` when the store is not
    /// available now (closed, or taken by a long call): the tick then stops.
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R>;
}

/// A store the caller already has: the unphased tick, `close`, open and the long calls.
pub(crate) struct Direct<'a>(pub(crate) &'a mut Store);

impl StoreAccess for Direct<'_> {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        Some(f(self.0))
    }
}

/// The phased tick's state in the store.
#[derive(Debug, Default)]
pub(crate) struct Phase {
    /// Bumped by everything that changes what an import pass reads the folder against: an
    /// applied pass, a marked export, compaction, a rebuild, a recovery, the lease in force
    /// changing, a project-file write (`set_collect`). A pass whose read started at another
    /// value is not applied.
    pub(crate) io_gen: u64,
    /// A tick is running: one at a time ([`TickGuard`]).
    ticking: Arc<AtomicBool>,
    /// A tick's import pass reading the folder without the store: when it started (the lease
    /// clock) and the `io_gen` it was planned at (`Phase::reading_pass`).
    reading: Option<(Instant, u64)>,
    /// Why the last background replay step failed: the next runs at a poll, not every tick,
    /// and status warns `SEED_UNCOMPARED` while diffs stay pending.
    /// The branch it replayed and the error code.
    pub(crate) replay_failed: Option<(String, String)>,
    /// Why the database was not reopened after a swap: every tick fails, saying so
    /// (`Store::reconnect`, #762).
    pub(crate) disconnected: Option<String>,
    /// The in-session seed rebuild waits until then (`crate::rebuild::live`; on the lease
    /// clock).
    pub(crate) seed_rebuild_wait: Option<Instant>,
    /// In-session seed rebuilds discarded because the database changed while they built,
    /// since the last swap (status `SEED_DIFFERS` `details.discarded`).
    pub(crate) seed_rebuild_discarded: u32,
    /// The wait after the in-session seed rebuild's next disk failure (`None`: the first,
    /// `crate::rebuild::live`'s `WAIT_DISK_FIRST`; #762).
    pub(crate) seed_rebuild_backoff: Option<std::time::Duration>,
    /// Rows this store's connection changed in committed transactions
    /// (`crate::rebuild::watch_commits`).
    pub(crate) commits: Arc<crate::rebuild::Commits>,
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) hooks: super::hooks::TickHooks,
}

impl Phase {
    /// When the tick's import pass that is reading the folder now started, if one is and it
    /// will be applied (nothing changed what it reads against since its plan): D2's "a tick
    /// pass that started after the acquisition and is running" (`super::gate`).
    pub(crate) fn reading_pass(&self) -> Option<Instant> {
        let (started, io_gen) = self.reading?;
        (io_gen == self.io_gen && self.ticking.load(Ordering::SeqCst)).then_some(started)
    }

    /// A fresh state whose connection's commits are counted into `commits`.
    pub(crate) fn counting(commits: Arc<crate::rebuild::Commits>) -> Phase {
        Phase {
            commits,
            ..Phase::default()
        }
    }
}

/// Held while a tick runs; dropping it lets the next one start, also when the store is gone.
struct TickGuard(Arc<AtomicBool>);

impl TickGuard {
    fn take(flag: &Arc<AtomicBool>) -> Option<TickGuard> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| TickGuard(flag.clone()))
    }
}

impl Drop for TickGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// An import pass as a tick runs it: planned under the lock, read without it.
pub(crate) struct PassPlan {
    started: Instant,
    plan: ImportPlan,
}

fn overtaken() -> StoreError {
    CoreError::new("INTERNAL", "the import pass was overtaken by another").into()
}

impl Store {
    /// [`Store::tick_with`] through `access`, taking the store only around database work and
    /// in-memory steps: the import's scan, the export's writes and the lease re-check run
    /// without it, and what they found is checked again before it is applied (module docs,
    /// "Locking"). `None` when the tick did not run to its end: another tick of this store
    /// was running (one at a time), or `access` lost the store (closed, a long call); the
    /// next tick starts afresh.
    ///
    /// A caller that drains events itself ([`Store::take_events`] inside its `with`, so they
    /// reach its listeners before the lock is released) gets none in the report.
    pub fn tick_phased<A: StoreAccess>(
        access: &mut A,
        now: Instant,
        opts: TickOptions,
    ) -> Result<Option<TickReport>, StoreError> {
        let Some(Some(_guard)) = access.with(|s| {
            let guard = TickGuard::take(&s.phase.ticking);
            if guard.is_some() {
                // An earlier tick's pass that never reached its apply reads nothing now.
                s.phase.reading = None;
            }
            guard
        }) else {
            return Ok(None);
        };
        if let Some(Some(e)) = access.with(|s| s.disconnected_error()) {
            return Err(e);
        }
        run(access, now, opts)
    }

    /// One step of the compaction a tick found due ([`Store::due_work`]): one manifest's
    /// phase 2 or one branch's phase 1 (a later tick finds the rest due). Through `access`,
    /// taking the store only around database work and in-memory steps: the `compaction/`
    /// listing, the fresh reads, the writes and the fences run without it, and every delete is
    /// checked with it against the database as it is then (`crate::compact` module docs,
    /// "Locking"). Like a tick, one at a time: `None` when a tick of this store was running, or
    /// `access` lost the store between two steps (the step is due again at the next tick).
    pub fn run_due_compaction_step_phased<A: StoreAccess>(
        access: &mut A,
    ) -> Result<Option<crate::CompactReport>, StoreError> {
        let Some(Some(_guard)) = access.with(|s| TickGuard::take(&s.phase.ticking)) else {
            return Ok(None);
        };
        if access.with(|s| s.due.compaction = false).is_none() {
            return Ok(None);
        }
        crate::compact::run_with(access, crate::commit::now_ms(), false, 1)
    }

    /// Events of import passes (and rebuilds) not yet taken, then a `Status` event queued at
    /// the end of a tick if the status changed.
    pub fn take_events(&mut self) -> Vec<crate::StoreEvent> {
        std::mem::take(&mut self.follow.queued)
    }

    pub(crate) fn pass_plan(&mut self) -> Result<PassPlan, StoreError> {
        Ok(PassPlan {
            started: self.ctl.now(),
            plan: self.import_plan()?,
        })
    }

    /// [`Store::import_pass`] for what `read` found; `None` when it was not applied
    /// ([`Store::import_apply`]).
    pub(crate) fn pass_apply(
        &mut self,
        started: Instant,
        mut read: ImportRead,
    ) -> Result<Option<ImportReport>, StoreError> {
        self.phase.reading = None;
        let file = read.project_file.take();
        let copies = std::mem::take(&mut read.project_file_copies);
        let Some(r) = self.import_apply(read)? else {
            return Ok(None);
        };
        // Only an applied pass's read: an overtaken one may predate a write (`set_collect`).
        if let Some(f) = file {
            self.observe_project_file(&f);
        }
        self.after_pass(started, &r, copies);
        Ok(Some(r))
    }

    /// An import pass that also lifts the ordering rule's block when it may (module docs).
    /// Its rewinds, then its applied records, are queued for the next `tick`'s events.
    pub(crate) fn import_pass(&mut self) -> Result<ImportReport, StoreError> {
        let p = self.pass_plan()?;
        let read = p.plan.read();
        self.pass_apply(p.started, read)?.ok_or_else(overtaken)
    }

    /// Test hook: this store's tick hooks.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn tick_hooks(&self) -> super::hooks::TickHooks {
        self.phase.hooks.clone()
    }
}

/// One import pass through `access`; `Some(None)` when it was not applied.
fn pass<A: StoreAccess>(access: &mut A) -> Result<Option<Option<ImportReport>>, StoreError> {
    let Some(p) = access.with(|s| {
        let p = s.pass_plan();
        if let Ok(p) = &p {
            s.phase.reading = Some((p.started, s.phase.io_gen));
        }
        p
    }) else {
        return Ok(None);
    };
    let p = p?;
    let read = p.plan.read();
    access.with(|s| s.pass_apply(p.started, read)).transpose()
}

/// One lease's fencing re-check, as a poll's folder I/O found it.
type LeaseCheck = Result<u64, LeaseLost>;

/// The tick (module docs, "One tick"), one step at a time through `access`.
fn run<A: StoreAccess>(
    access: &mut A,
    now: Instant,
    opts: TickOptions,
) -> Result<Option<TickReport>, StoreError> {
    let mut out = TickReport::default();
    let Some(due) = access.with(|s| s.poll_due(now)) else {
        return Ok(None);
    };
    // A twin found by another project of this server id (spec 4 §4.9.1) drops the lease
    // before this tick's export can write.
    access.with(|s| {
        if s.holding() && s.shared_refusal().is_some() {
            s.drop_shared();
        }
    });
    if due {
        let Some(r) = pass(access)? else {
            return Ok(None);
        };
        out.imports.extend(r);
    }
    let Some(report) = export::export_with(access, now, false)? else {
        return Ok(None);
    };
    out.export = report;
    if out.export.segments_written > 0 {
        access.with(|s| s.follow.last_export_ms = Some(crate::commit::now_ms()));
    }
    if due {
        // The fencing re-check's folder I/O, of the leases in force now (the real ones).
        let Some(fences) = access.with(|s| s.recheck_fences()) else {
            return Ok(None);
        };
        let checked: Vec<_> = fences
            .into_iter()
            .map(|(b, f)| {
                let r = f.check();
                (b, f, r)
            })
            .collect();
        let Some(again) = access.with(|s| s.lease_steps(checked)) else {
            return Ok(None);
        };
        if again {
            let Some(r) = pass(access)? else {
                return Ok(None);
            };
            out.imports.extend(r);
        }
        access.with(|s| s.backup_step(opts));
        // Holder only, writable, caught up (`compact`); after the export and lease steps.
        let Some(compact) = compact_step(access, opts)? else {
            return Ok(None);
        };
        out.compact = compact;
    }
    access.with(|s| s.replay_step(due));
    // Two steps: a caller that drains events in its `with` has them after the first.
    access.with(Store::queue_status_change);
    let Some(events) = access.with(Store::take_events) else {
        return Ok(None);
    };
    out.events = events;
    Ok(Some(out))
}

/// Step 6 of a poll: a compaction run (`TickOptions::compaction`), or noting it due; both
/// through `access`, their folder I/O without the store (`crate::compact`, "Locking").
fn compact_step<A: StoreAccess>(
    access: &mut A,
    opts: TickOptions,
) -> Result<Option<crate::CompactReport>, StoreError> {
    let now_ms = crate::commit::now_ms();
    if opts.compaction {
        return crate::compact::run_with(access, now_ms, false, usize::MAX);
    }
    let Some(due) = crate::compact::due_with(access, now_ms)? else {
        return Ok(None);
    };
    if due && access.with(|s| s.due.compaction = true).is_none() {
        return Ok(None);
    }
    Ok(Some(crate::CompactReport::default()))
}

impl Store {
    /// Whether this tick polls the folder (the cadence, [`poll_every`]).
    fn poll_due(&mut self, now: Instant) -> bool {
        let every = poll_every(self.storage_kind());
        let due = self
            .ctl
            .last_poll
            .is_none_or(|t| now.saturating_duration_since(t) >= every);
        if due {
            self.ctl.last_poll = Some(now);
        }
        due
    }

    /// The leases a poll re-checks: the real ones held (not a test lease), by branch.
    fn recheck_fences(&self) -> Vec<(String, Arc<dyn LeaseFence>)> {
        if self.ctl.is_fixed() {
            return Vec::new();
        }
        self.export
            .leases
            .held()
            .into_iter()
            .filter_map(|b| {
                let f = self.export.leases.real(&b)?.fence();
                Some((b, f))
            })
            .collect()
    }

    /// Steps 3–4 of a poll, under the lock: the re-check's verdicts (`checked`, taken without
    /// it, each applied only to the lease it checked), lost leases dropped, then the
    /// acquisition of each branch that has rows to export and no lease (spec 4 §4.9.3: an
    /// export is a write; reads, idle branches and compaction acquire nothing here: a
    /// compaction run takes its leases when it starts). Whether an import pass is to run at
    /// once (an acquisition whose block needs no wait).
    fn lease_steps(&mut self, checked: Vec<(String, Arc<dyn LeaseFence>, LeaseCheck)>) -> bool {
        if self.ctl.is_fixed() {
            return false;
        }
        for (b, fence, r) in checked {
            if self.export.leases.real(&b).is_some_and(|l| fence.is(l)) {
                self.recheck_result(&b, r);
            }
        }
        // A twin found by another project of this server id (spec 4 §4.9.1).
        if self.holding() && self.shared_refusal().is_some() {
            self.drop_shared();
            return false;
        }
        self.release_lost_all();
        self.observe_main();
        // Acquiring stays under the lock: a takeover (a long call) must not race it. Each
        // attempt reads the folder, so a refused branch is tried again only after a beat.
        let acquired = self.acquire_unexported();
        let now = self.ctl.now();
        acquired
            .iter()
            .any(|b| self.ctl.gate_of(b).is_some_and(|p| p.waited(now)))
    }

    /// Step 5 of a poll: the daily backup, or noting it due.
    fn backup_step(&mut self, opts: TickOptions) {
        if self.ctl.is_fixed() {
            return;
        }
        let now_ms = crate::commit::now_ms();
        if opts.backup {
            self.daily_tick(now_ms);
        } else if self.backup_due(now_ms) {
            self.due.backup = true;
        }
    }

    /// The background replay of a seeded rebuild (#384, option B; `crate::diffs::step`): one
    /// interval of one branch per tick, `main` first, then a branch none of whose ancestors
    /// is pending (its replay starts from its parent's state, which would otherwise be filled
    /// whole inside this tick). A failed step is retried at the next poll; a read below the
    /// seed meets the error itself.
    fn replay_step(&mut self, poll: bool) {
        if self.phase.replay_failed.is_some() && !poll {
            return;
        }
        let Ok(pending) = crate::diffs::pending_all(&self.conn) else {
            return;
        };
        let ancestor_pending = |b: &str| {
            let mut at = b.to_string();
            // Bounded: a corrupt index with a cycle must not loop.
            for _ in 0..pending.len() + 64 {
                match crate::branch::index::get(&self.conn, &at) {
                    Ok(Some(i)) => match i.parent {
                        Some(p) if pending.contains_key(&p) => return true,
                        Some(p) => at = p,
                        None => return false,
                    },
                    _ => return false,
                }
            }
            false
        };
        let Some(branch) = pending
            .keys()
            .find(|b| *b == crate::MAIN)
            .or_else(|| pending.keys().find(|b| !ancestor_pending(b)))
            .or_else(|| pending.keys().next())
        else {
            return;
        };
        self.phase.replay_failed = crate::diffs::step(&self.conn, branch)
            .err()
            .map(|e| (branch.clone(), fin_core::CoreError::from(e).code));
    }

    /// Queues [`crate::StoreEvent::Status`] if the status changed (lease ages ignored).
    fn queue_status_change(&mut self) {
        if let Some(status) = self.status_if_changed() {
            let e = crate::StoreEvent::Status(Box::new(status));
            self.follow.queued.push(e);
        }
    }
}
