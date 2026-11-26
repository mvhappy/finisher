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
//! After every acquisition (at open, an automatic re-acquisition or takeover, a manual
//! takeover) commits and exports are blocked (`CATCHING_UP`) until an import pass at the new
//! epoch has resolved every branch with nothing `waiting` and no import error. Otherwise a
//! stale local tail, or a commit on top of it, would be written at the new epoch and beat
//! records other servers exported meanwhile (it would launder: the export labels segments with
//! the commit epoch, but a new commit raises the tail's epoch).
//!
//! When the replaced record (`leases/main.json`) names another server (or was damaged), or a
//! claim above the highest epoch in our database belongs to another server, or the record was
//! missing while
//! the folder holds a segment by another writer or above our epochs, that server may have
//! exported files our directory listing does not show yet. Then the pass that lifts the block must
//! start at least the folder's directory-cache window after the acquisition (monotonic;
//! [`Store::dir_cache`], [`DirCache::on`]): 10 s ([`DIR_CACHE_WINDOW`], the Windows SMB
//! directory cache), 65 s on a network share mounted by macOS ([`MACOS_DIR_CACHE_WINDOW`]),
//! or a Linux NFS mount's directory attribute timeout (the larger of `acdirmin` and
//! `acdirmax`) plus 5 s (65 s by default). Passes before that still import.
//!
//! On a sync folder the block also stays while any file under `segments/` has not arrived
//! (a placeholder, or incomplete). The window is a directory-cache bound, not a propagation
//! bound: after a confirmed takeover on a sync folder the other machine's last edits may
//! still be on their way; status lists what is arriving (`SYNC_ARRIVING`), and nothing
//! bounds what has not started arriving.

use std::sync::Arc;
use std::time::{Duration, Instant};

use fin_core::CoreError;

use crate::export::{self, ExportReport, StoreLease};
use crate::import::ImportReport;
use crate::lease::activity::{Activity, Binding};
use crate::lease::authority::{HeldLease, Holder, LeaseAuthority, LeaseContender, LeaseScope};
use crate::lease::branch::BranchLease;
use crate::lease::{LeaseLost, LeaseState, LostKind, Params, describe_holder};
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

/// Whether commits and exports wait for an import (module docs, "The ordering rule").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gate {
    Open,
    /// Blocked until a clean import pass that started at or after `wait_until`.
    Pending {
        wait_until: Option<Instant>,
    },
}

/// The lease as the store drives it. The lease in force (the fence) is
/// `ExportState::lease`.
pub(crate) struct LeaseCtl {
    pub(crate) params: Params,
    holder: String,
    /// Kept between attempts while not holding: staleness needs observations over time.
    contender: Option<Box<dyn LeaseContender>>,
    /// The last attempt's answer while not holding.
    pub(crate) seen: LeaseState,
    pub(crate) gate: Gate,
    /// The last fencing check that failed only because the folder could not be listed.
    pub(crate) check_error: Option<String>,
    last_poll: Option<Instant>,
    /// A test lease is in force: no acquisition, no re-check.
    fixed: bool,
    /// Where leases come from (`folder::Backends::authority`; the folder's own by default).
    authority: Arc<dyn LeaseAuthority>,
    /// `main`'s activity, handed to every lease of it at its acquisition (U2 stage 3 Task 5a:
    /// the store takes `main`'s lease, under which every branch writes until Task 6).
    pub(crate) activity: Activity,
    /// The store binds `main` for its life, so its lease is never idle-released under a live
    /// store (today's behaviour; Task 6 replaces it with acquisition on demand).
    _bound: Binding,
}

impl LeaseCtl {
    pub(crate) fn new(params: Params, authority: Arc<dyn LeaseAuthority>) -> LeaseCtl {
        let activity = Activity::new();
        LeaseCtl {
            _bound: activity.bind(),
            activity,
            params,
            holder: describe_holder(env!("CARGO_PKG_VERSION")),
            contender: None,
            seen: LeaseState::lost(LostKind::Unavailable, "not acquired yet"),
            gate: Gate::Open,
            check_error: None,
            last_poll: None,
            fixed: false,
            authority,
        }
    }

    /// Now, by the lease's monotonic clock.
    pub(crate) fn now(&self) -> Instant {
        self.params.clock.now()
    }

    /// A commit landed: `main`'s idle window starts again, and it has rows to export until an
    /// export finds none ([`LeaseCtl::note_exported`]).
    pub(crate) fn note_committed(&self) {
        self.activity.committed();
        self.activity.set_unexported(true);
    }

    /// An export pass found nothing left to export.
    pub(crate) fn note_exported(&self) {
        self.activity.set_unexported(false);
    }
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
    /// `Store` flushes and releases nothing: folder I/O can block for seconds on a network
    /// share, and a drop must not.
    pub fn close(mut self) -> Result<ExportReport, StoreError> {
        let now = self.ctl.now();
        export::close(&mut self, now)
    }

    /// Takes `main`'s lease over (`fin project takeover [--confirm]`, spec §3.5): see
    /// [`BranchContender::takeover`](crate::lease::branch::BranchContender::takeover) for what `confirm` allows and the `LEASE_TAKEOVER_REFUSED`
    /// reasons. On success an import pass runs before this returns, and the ordering rule
    /// applies as after any acquisition. Holding already: the status, unchanged. A project
    /// that needs a newer Finisher is refused (`NEWER_FORMAT`, `crate::newer`).
    pub fn takeover(&mut self, confirm: bool) -> Result<crate::ProjectStatus, StoreError> {
        self.reread_project_file();
        if self.follow_if_newer() {
            return Err(self.newer_takeover_refused());
        }
        // A twin takes no lease until the next open renews its id (spec 4 §4.9.1).
        if let Some(e) = self.shared_refusal() {
            return Err(e);
        }
        if !self.holding() {
            if !self.folder.dot_is_dir() {
                return Err(CoreError::new(
                    "LEASE_TAKEOVER_REFUSED",
                    "the project folder cannot be reached",
                )
                .with_details(serde_json::json!({ "reason": "UNAVAILABLE" }))
                .into());
            }
            self.ctl.fixed = false;
            let mut floor = self.segment_floor();
            let lease = self.contender().takeover(confirm, &mut floor)?;
            self.acquired(lease);
            self.import_pass()?;
        }
        Ok(self.status())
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

    /// Whether this store holds the lease now (in memory, no folder I/O).
    pub(crate) fn holding(&self) -> bool {
        self.export.lease.quick_check().is_ok()
    }

    fn contender(&mut self) -> &mut dyn LeaseContender {
        let LeaseCtl {
            contender,
            holder,
            authority,
            activity,
            ..
        } = &mut self.ctl;
        let who = Holder::new(self.server_id.clone(), holder.clone())
            .in_project(&self.project_id)
            .with_activity(activity);
        let main = LeaseScope::Branch(fin_core::branch::MAIN.to_string());
        contender
            .get_or_insert_with(|| authority.contender(&main, &who))
            .as_mut()
    }

    /// The highest epoch in a segment name under `.finisher/segments/*/` (0 if none; a listing
    /// cut short refuses the claim), asked by an acquisition right before its claim: with every
    /// lease file gone, the segments still carry the epochs used, so none is repeated.
    fn segment_floor(&self) -> impl FnMut() -> Result<u64, LeaseLost> + use<> {
        let folder = self.folder.clone();
        move || folder.highest_segment_epoch()
    }

    /// One acquisition attempt. Never creates `.finisher/`: a project folder that vanished
    /// must not come back empty.
    pub(crate) fn try_acquire(&mut self) -> bool {
        if self.follow_if_newer() || self.shared_refusal().is_some() {
            return false;
        }
        if !self.folder.dot_is_dir() {
            self.ctl.seen = LeaseState::lost(
                LostKind::Unavailable,
                format!("{} cannot be reached", self.project_dir.display()),
            );
            return false;
        }
        let mut floor = self.segment_floor();
        match self.contender().try_acquire(&mut floor) {
            Ok(lease) => {
                self.acquired(lease);
                true
            }
            Err(state) => {
                self.ctl.seen = state;
                false
            }
        }
    }

    /// A new lease is in force: block until caught up (module docs).
    fn acquired(&mut self, lease: Box<dyn HeldLease>) {
        // A database that cannot say counts as knowing nothing: wait.
        let known = crate::db::max_epoch(&self.conn).unwrap_or(0);
        let previous = lease.previous();
        let missing = previous.record.is_none() && !previous.damaged;
        // A branch lease's files name servers by their device hash.
        let own = crate::lease::names::own_id(&self.project_id, &self.server_id);
        let wait = previous.other_writer_since(&own, known)
            || (missing && self.folder_has_other_writes(known));
        self.note_acquired(previous, lease.epoch(), wait);
        let now = self.ctl.now();
        let window = self.dir_cache().window;
        self.ctl.gate = Gate::Pending {
            wait_until: wait.then(|| now + window),
        };
        self.ctl.contender = None;
        self.ctl.check_error = None;
        self.ctl.seen = lease.state();
        self.export.lease = StoreLease::held(lease);
        self.phase.io_gen += 1;
    }

    /// The lease record was missing (deleted, or not synced yet): whether the folder still shows
    /// another server's writes (a segment by another writer, or above the epochs we know).
    /// A folder that cannot be listed counts as yes.
    fn folder_has_other_writes(&mut self, known: u64) -> bool {
        let own = crate::devices::own_hashes(&self.conn, &self.project_id, &self.server_id)
            .unwrap_or_default();
        match self
            .import
            .scanner
            .scan_folder_for(self.folder.as_ref(), self.dir_cache())
        {
            Ok(entries) => entries.iter().any(|e| {
                matches!(e, crate::scan::Entry::Segment { seg, .. }
                    if !own.contains(&seg.header.writer_id) || seg.header.epoch > known)
            }),
            Err(_) => true,
        }
    }

    /// What the fencing re-check of a poll found (module docs, step 3).
    fn recheck_result(&mut self, checked: Result<u64, LeaseLost>) {
        match checked {
            Ok(_) => self.ctl.check_error = None,
            Err(l) if l.transient => self.ctl.check_error = Some(l.reason),
            Err(_) => self.release_lost(),
        }
    }

    /// A lease that is no longer held (lost, self-fenced) is dropped: `LEASE_LOST` until the
    /// next acquisition.
    fn release_lost(&mut self) {
        if let Some(lease) = self.export.lease.real() {
            self.ctl.seen = lease.state();
            self.ctl.check_error = None;
            self.ctl.gate = Gate::Open;
            self.export.lease = StoreLease::default();
            self.phase.io_gen += 1;
        }
    }

    /// After an import pass that started at `started` (by the lease's clock): queues its
    /// events, notes what it found for status and lifts the ordering rule's block when it may
    /// (module docs). `copies`: the project file's conflict copies, listed with the pass.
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
        if let Gate::Pending { wait_until } = self.ctl.gate
            && wait_until.is_none_or(|t| started >= t)
            && r.waiting.is_empty()
            && r.error.is_none()
            && !(kind.is_sync() && self.follow.arriving())
            && self.holding()
        {
            self.ctl.gate = Gate::Open;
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

    /// The lease state as status reports it.
    pub fn lease_state(&self) -> LeaseState {
        match &self.export.lease.0 {
            Some(l) => l.state(),
            None => self.ctl.seen.clone(),
        }
    }

    /// The last export failure, cleared by the next successful export.
    pub fn export_error(&self) -> Option<&CoreError> {
        self.export.error.as_ref()
    }

    /// The local lease of `main` ([`crate::lease::authority::FolderLeaseAuthority`]'s), while
    /// one is in force.
    pub fn lease(&self) -> Option<&BranchLease> {
        self.export.lease.0.as_ref()?.as_any().downcast_ref()
    }

    /// Test hook: the next export stops at `point` with `TEST_FAULT`, as if the process died
    /// there.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn fail_next_export_at(&mut self, point: crate::FailPoint) {
        self.export.fail_at = Some(point);
    }

    /// Test hook: this store holds (or has lost) a lease at `epoch`, replacing the real one.
    /// Commits and export write only while `held`, at `epoch`; `tick` no longer acquires or
    /// re-checks, and the ordering rule does not apply.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn set_test_lease(&mut self, epoch: u64, held: bool) {
        self.export.lease = StoreLease::held(Box::new(crate::lease::authority::FixedLease::new(
            epoch, held,
        )));
        self.phase.io_gen += 1;
        self.ctl.seen = self.lease_state();
        self.ctl.fixed = true;
        self.ctl.gate = Gate::Open;
        self.ctl.contender = None;
    }

    /// Test hook: forgets when the last poll ran, so the next `tick` polls.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn poll_now_for_test(&mut self) {
        self.ctl.last_poll = None;
    }
}

impl LeaseCtl {
    /// The block can lift on the very next pass (no directory-cache wait).
    fn gate_needs_no_wait(&self) -> bool {
        matches!(self.gate, Gate::Pending { wait_until: None })
    }
}

#[cfg(any(test, feature = "test-hooks"))]
pub mod hooks;
mod phased;
#[cfg(test)]
mod tests;

pub use phased::StoreAccess;
pub(crate) use phased::{Direct, Phase};
