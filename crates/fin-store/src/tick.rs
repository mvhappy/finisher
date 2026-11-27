//! `Store::tick`: following the folder, exporting, and driving the lease (plan Task 11).
//!
//! # One tick ([`Store::tick`])
//!
//! Folder work runs once per poll, at the storage kind's cadence ([`poll_every`]: local 2 s,
//! network 1 s, sync 10 s); calls in between only export (the export has its own delay) and
//! report status changes. A poll:
//! 1. **import** ([`Store::import`]); records taken out of a branch's history become
//!    [`StoreEvent::Rewound`], then applied records [`StoreEvent::Applied`]. Every import
//!    pass queues its events, also those run outside `tick` (open, a takeover, a rebuild,
//!    which also queues [`StoreEvent::Rebuilt`] first); each tick returns the queue;
//! 2. **export** if holding and writable;
//! 3. **fencing re-check** while holding ([`HeldLease::check`]: `main`'s lease, U2 stage 3
//!    Task 5a): a lost lease is dropped (the
//!    store is `LEASE_LOST`); a check that only could not list the folder is reported in
//!    status and changes nothing;
//! 4. **lease retry** when not holding (right after a loss too): one
//!    [`LeaseContender::try_acquire`] of `main`'s lease, always at a fresh epoch (a confirmed-stale holder is taken
//!    over where `auto_takeover`; a sync folder needs [`Store::takeover`]). After any
//!    acquisition the ordering rule applies (below), and when it needs no wait an import pass
//!    runs at once;
//! 5. temp-file cleanup runs inside the export; then the daily backup of the database
//!    ([`Store::daily_backup`], on every server: it is a copy of local state; checked once per
//!    poll, taken once per local calendar day, a failure retried after
//!    [`BACKUP_RETRY_MS`]);
//! 6. compaction (`crate::compact`; holder only, writable and caught up), also under a test
//!    lease.
//!
//! Every tick (poll or not) then runs one step of a seeded rebuild's background replay
//! (`crate::diffs::step`, #384), after a failed step only on polls.
//!
//! Step 5's backup and step 6 can take seconds: with [`TickOptions`] off, the tick only notes
//! them as due ([`Store::due_work`]) for the caller to run outside its tick.
//!
//! (The plan lists the retry before the re-check; re-checking first lets a loss found by
//! this poll be retried by the same poll.)
//!
//! Every call ends with [`StoreEvent::Status`] if the status changed (lease ages ignored).
//!
//! # Locking
//!
//! [`Store::tick_phased`] runs a tick through a [`StoreAccess`] (fin-node: the engine's
//! mutex), taking the store only around database work and in-memory steps, never across
//! folder I/O ([`Store::tick_with`] is the same tick on a store the caller has):
//! - an import pass is planned with the store (`Store::import_plan` takes out the scanner and
//!   the verified-segment cache), reads the folder without it (project-file reread, scan,
//!   hydration, verification, the full lease check, the lease files) and is applied with it
//!   (`Store::import_apply`: the one transaction) unless something changed what it read
//!   against since it was planned (`Phase::io_gen`: another pass, a marked export,
//!   compaction, a rebuild, a recovery, the lease in force, a project-file write); then the
//!   next poll reads afresh, and the pass's project-file read is not observed either;
//! - an export writes segment by segment: rows read with the store, the fence, encoding,
//!   write and read-back without it (fenced by the planned lease: one the store let go since
//!   fails), marked with it only if the rows are still exactly the next unexported ones; it
//!   exports what was pending when its delay passed;
//! - the re-check's folder read runs without the store, applied only to the lease it checked;
//!   acquisition and the backup run with it;
//! - compaction (a run, or the light tick's due check) is phased too: its listing, fresh reads,
//!   writes and fences run without the store, its checks against the database and every
//!   delete with it, and a run something overtook ends (`crate::compact` module docs,
//!   "Locking"); [`Store::run_due_compaction_step_phased`] is the light tick's due step the
//!   same way;
//! - one tick at a time ([`Store::tick_phased`] returns `None` while another runs); a store
//!   that goes away between two steps ends the tick there.
//!
//! # The ordering rule
//!
//! The rule is per branch (spec 4 §4.9.3 "The ordering rule is per branch"; U2 stage 3 Task
//! 7). After an acquisition of branch `b` (a write's, the restart shortcut at open, a poll's
//! for rows to export, a compaction run's, a takeover) commits and exports **on `b`** are
//! blocked (`CATCHING_UP`, `details {branch, retryAfterMs}`) until an import pass that started
//! after the acquisition has resolved `b` and its ancestor chain (fork points included) with
//! nothing `waiting` and no import error. The other branches keep committing and exporting.
//! Otherwise a stale local tail, or a commit on top of it, would be written at the new epoch
//! and beat records other servers exported meanwhile (it would launder: the export labels
//! segments with the commit epoch, but a new commit raises the tail's epoch). A brand-new
//! branch of this device needs no pass: nothing can exist under a fresh id.
//!
//! When `b`'s replaced record (`leases/<b>.json`) names another server (or was damaged), or a
//! claim of `b` above the highest epoch of `b` in our database belongs to another server, or
//! the record was missing while `segments/<b>/` holds a segment by another writer or above our
//! epochs of `b`, that server may have exported files our directory listing does not show yet.
//! Then the pass that lifts the block must start at least the folder's directory-cache window
//! after the acquisition (monotonic; [`Store::dir_cache`], [`DirCache::on`]): 10 s
//! ([`DIR_CACHE_WINDOW`], the Windows SMB directory cache), 65 s on a network share mounted by
//! macOS ([`MACOS_DIR_CACHE_WINDOW`]), or a Linux NFS mount's directory attribute timeout (the
//! larger of `acdirmin` and `acdirmax`) plus 5 s (65 s by default). Passes before that still
//! import. Re-taking our own released record needs no wait. A wait an acquisition armed
//! survives the lease's release and re-acquisition in the process (D2), and a lease whose
//! block is pending is not idle-released.
//!
//! *Limit (#43):* the NFS window is sized from the mount's options as read at open, and
//! measured only on a loopback share. A client that caches directory attributes longer than
//! its options say (a remount with a longer `actimeo` after open, a caching layer in front of
//! the server) can show a listing older than the wait, and the rule then lifts the block too
//! early; per branch, the inline pass trusts the same window.
//!
//! On a sync folder the block also stays while any file under `segments/<b>/` has not arrived
//! (a placeholder, or incomplete); other branches' directories do not hold it. The window is a
//! directory-cache bound, not a propagation bound: after a confirmed takeover on a sync folder
//! the other machine's last edits may still be on their way; status lists what is arriving
//! (`SYNC_ARRIVING`), and nothing bounds what has not started arriving.
//!
//! The tick's full pass lifts every block it may (`Store::after_pass`). A write (D2 (a)),
//! and every other acquisition outside the tick, lifts the blocks of the branches it named
//! whose wait is over itself (`tick::gate`): a tick pass that has lifted a block is used, a
//! running one is not waited for, and one inline pass, the ordinary pass filtered to those
//! branches and their ancestor chains, runs beside it on a snapshot of the scanner's cache
//! (`crate::import::filtered`). Its bound: one uncached listing per
//! chain directory, applying nothing; if the chain has anything to import (a segment of `b`
//! not imported yet) or the sync gate of `segments/<b>/` is closed, the write is refused
//! `CATCHING_UP` with the next poll as `retryAfterMs` and the poll finishes the work. While
//! the wait runs, `retryAfterMs` is what is left of it. A write to several branches lifts them
//! in one pass and is refused for all of them at once (`details {branches, retryAfterMs}`,
//! the largest), keeping the leases it acquired.

use std::time::{Duration, Instant};

use fin_core::CoreError;

use crate::export::{self, ExportReport};
use crate::import::ImportReport;
use crate::status::StoreEvent;
#[cfg(any(test, feature = "test-hooks"))]
use crate::storage_kind::MountFacts;
#[cfg(any(test, doc))]
use crate::storage_kind::{DIR_CACHE_WINDOW, MACOS_DIR_CACHE_WINDOW};
use crate::storage_kind::{DirCache, StorageKind};
use crate::{Store, StoreError};

impl Store {
    /// The project folder's directory cache: the ordering rule's wait and whether scans
    /// refresh listings ([`DirCache::on`] for the storage kind in use and the mount the
    /// folder was on at open).
    pub fn dir_cache(&self) -> DirCache {
        DirCache::on(self.storage_kind(), &self.mount, cfg!(target_os = "macos"))
    }

    /// Test hook: replaces what the mount table said about the folder's mount at open.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn set_test_mount(&mut self, mount: MountFacts) {
        self.mount = mount;
    }
}

/// The poll cadence for `kind` (spec §3.6, Decision 3). A share polls every second for
/// follow latency (an import pass is one listing per branch directory; verified segments are
/// cached, so an idle poll reads no file); sync folders poll slowly because their client
/// delivers files seconds apart anyway.
pub fn poll_every(kind: StorageKind) -> Duration {
    match kind {
        StorageKind::Local => Duration::from_secs(2),
        StorageKind::Network => Duration::from_secs(1),
        StorageKind::Sync(_) => Duration::from_secs(10),
    }
}

/// How long after a failed daily backup the next attempt waits.
pub(crate) const BACKUP_RETRY_MS: i64 = 10 * 60 * 1000;

/// What the daily backup last did (by unix ms, local date).
#[derive(Debug, Clone, Default)]
pub(crate) struct DailyState {
    /// The local date that has its backup.
    done: Option<(i64, i64, i64)>,
    /// When the last attempt failed.
    failed_at: Option<i64>,
}

/// Which heavy steps a tick runs itself ([`Store::tick_with`]). Both default to `true`.
///
/// The daily backup (`VACUUM INTO`) and compaction can take seconds (minutes on a slow share).
/// A caller that must not hold the store that long inside its tick turns them off: the tick
/// then only notes that they are due ([`Store::due_work`]) and the caller runs them when it
/// can ([`Store::run_due_backup`], [`Store::run_due_compaction_step_phased`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickOptions {
    pub backup: bool,
    pub compaction: bool,
}

impl Default for TickOptions {
    fn default() -> Self {
        TickOptions {
            backup: true,
            compaction: true,
        }
    }
}

/// Heavy work found due by a tick that did not run it ([`TickOptions`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DueWork {
    pub backup: bool,
    pub compaction: bool,
}

/// What one tick did ([`Store::tick_report`]).
#[derive(Debug, Clone, Default)]
pub struct TickReport {
    pub events: Vec<StoreEvent>,
    /// The import passes of this tick (none between polls; two after an acquisition).
    pub imports: Vec<ImportReport>,
    pub export: ExportReport,
    /// Compaction (on polls only; [`crate::CompactReport::skipped`] says why it did not run).
    pub compact: crate::CompactReport,
}

impl Store {
    /// Periodic folder work (module docs); call it often (the maintenance thread: every
    /// 500 ms). `now` drives the poll cadence and the export delay. A folder failure is
    /// reported in [`Store::status`], never as `Err`, which is a database failure.
    pub fn tick(&mut self, now: Instant) -> Result<Vec<StoreEvent>, StoreError> {
        Ok(self.tick_report(now)?.events)
    }

    /// [`Store::tick`], with what each step did.
    pub fn tick_report(&mut self, now: Instant) -> Result<TickReport, StoreError> {
        self.tick_with(now, TickOptions::default())
    }

    /// [`Store::tick_report`], running the heavy steps only as `opts` says (else noting them
    /// in [`Store::due_work`]).
    pub fn tick_with(&mut self, now: Instant, opts: TickOptions) -> Result<TickReport, StoreError> {
        // `None`: a phased tick of this store is running (another thread's, between its steps).
        Ok(Store::tick_phased(&mut Direct(self), now, opts)?.unwrap_or_default())
    }

    /// Flushes the export without waiting for the delay (when writable), then closes the
    /// store. A holder with nothing left unexported releases the lease (`export::close`), so
    /// another server takes it at once; otherwise others wait out its staleness. Dropping a
    /// `Store` flushes nothing and does no folder I/O itself (it can block for seconds on a
    /// network share, and a drop must not): its lease is let go, and its table's thread
    /// releases it once nothing of it can write, unless the database still holds rows not yet
    /// exported, from any run (then it goes stale and the rows stay ours, U2 stage 3 Task 5a).
    pub fn close(mut self) -> Result<ExportReport, StoreError> {
        let now = self.ctl.now();
        export::close(&mut self, now)
    }

    /// The heavy work ticks under [`TickOptions`] found due and left for the caller.
    pub fn due_work(&self) -> DueWork {
        self.due
    }

    /// Takes the daily backup a tick found due (failures are retried later, never raised).
    pub fn run_due_backup(&mut self) {
        self.due.backup = false;
        self.daily_tick(crate::commit::now_ms());
    }

    /// Whether the daily backup of unix ms `now_ms` is still to take.
    pub(crate) fn backup_due(&self, now_ms: i64) -> bool {
        let today = crate::localdate::local_ymd(now_ms);
        self.daily.done != Some(today)
            && !self
                .daily
                .failed_at
                .is_some_and(|t| now_ms.saturating_sub(t) < BACKUP_RETRY_MS)
    }

    /// Queues [`StoreEvent::Rebuilt`] for the next tick.
    pub(crate) fn queue_rebuilt(&mut self) {
        let incarnation = self.incarnation();
        self.follow.queued.push(StoreEvent::Rebuilt { incarnation });
    }

    /// The daily backup of a poll (module docs, step 5); failures are retried later, never
    /// raised.
    fn daily_tick(&mut self, now_ms: i64) {
        if !self.backup_due(now_ms) {
            return;
        }
        match self.daily_backup(now_ms) {
            Ok(_) => self.backup_done(now_ms),
            Err(_) => self.backup_failed(now_ms),
        }
    }

    /// The local day of unix ms `now_ms` has its backup.
    pub(crate) fn backup_done(&mut self, now_ms: i64) {
        self.daily.done = Some(crate::localdate::local_ymd(now_ms));
        self.daily.failed_at = None;
    }

    /// A backup attempt at unix ms `now_ms` failed: retried after [`BACKUP_RETRY_MS`].
    pub(crate) fn backup_failed(&mut self, now_ms: i64) {
        self.daily.failed_at = Some(now_ms);
    }

    /// After an import pass that started at `started` (by the lease's clock): queues its
    /// events, notes what it found for status and lifts each branch's ordering-rule block it
    /// may (module docs). `copies`: the project file's conflict copies, listed with the pass.
    fn after_pass(&mut self, started: Instant, r: &ImportReport, copies: Vec<String>) {
        // A newer project file or segment lets go of the lease (`crate::newer`).
        self.follow_if_newer();
        self.follow
            .queued
            .extend(r.rewound.iter().map(|w| StoreEvent::Rewound {
                branch: w.branch.clone(),
                from_rev: w.from_rev,
                quarantined: w.quarantined,
                own: w.own,
                generation: w.generation,
            }));
        self.follow
            .queued
            .extend(r.applied.iter().cloned().map(StoreEvent::Applied));
        let kind = self.storage_kind();
        self.follow
            .observe(r, kind, &self.project_dir, copies, started);
        if r.error.is_some() {
            return;
        }
        // Each branch's block, by its own chain and directory (Task 7).
        for b in self.ctl.gate().branches() {
            let Some(p) = self.ctl.gate_of(&b) else {
                continue;
            };
            // A branch the pass took out (orphaned, deleted): its block guards nothing (its
            // writes fail `BRANCH_NOT_FOUND`), and kept it would hold the lease from its idle
            // release until the store closes.
            if p.known
                && crate::db::latest_rev(&self.conn, &b)
                    .ok()
                    .flatten()
                    .is_none()
            {
                self.ctl.open_gate(&b);
                continue;
            }
            let arriving = kind.is_sync()
                && crate::folder::FolderKey::segments(&b)
                    .is_ok_and(|d| self.follow.arriving_in(&self.folder.describe(&d)));
            if p.lifted_by(started)
                && self.holds(&b)
                && !arriving
                && self.settled(&self.chain_of(&b))
            {
                self.ctl.open_gate(&b);
            }
        }
    }

    /// What the project file says now: a newer `minReaderVersion` or `schemaVersion` (another
    /// machine upgraded) makes the project `NEWER_FORMAT` ([`ProjectFile::is_newer`]); a file
    /// that cannot be read changes nothing.
    ///
    /// [`ProjectFile::is_newer`]: crate::ProjectFile::is_newer
    fn reread_project_file(&mut self) {
        if let Ok(f) = crate::project_file::read_once_in(self.folder.as_ref()) {
            self.observe_project_file(&f);
        }
    }

    /// The last export failure, cleared by the next successful export.
    pub fn export_error(&self) -> Option<&CoreError> {
        self.export.error.as_ref()
    }

    /// Test hook: the next export stops at `point` with `TEST_FAULT`, as if the process died
    /// there.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn fail_next_export_at(&mut self, point: crate::FailPoint) {
        self.export.fail_at = Some(point);
    }

    /// Test hook: forgets when the last poll ran, so the next `tick` polls.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn poll_now_for_test(&mut self) {
        self.ctl.last_poll = None;
    }
}

mod acquire;
mod floor;
mod gate;
#[cfg(any(test, feature = "test-hooks"))]
pub mod hooks;
mod leases;
mod phased;
mod relay;
#[cfg(test)]
mod tests;

pub(crate) use acquire::{Attempt, Begin, in_id_order};
pub(crate) use floor::raise_in;
#[cfg(test)]
pub(crate) use leases::Pending;
pub(crate) use leases::{Gate, LeaseCtl};
pub use phased::StoreAccess;
pub(crate) use phased::{Direct, Phase};
