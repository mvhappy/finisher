//! The store's lease control ([`LeaseCtl`]): acquiring `main`'s lease, its fencing re-check
//! and what follows a loss, a takeover and the test lease (`super` module docs, steps 3 and 4,
//! and "The ordering rule").

use std::sync::Arc;
use std::time::Instant;

use fin_core::CoreError;

use crate::export::StoreLease;
use crate::lease::activity::{Activity, Binding};
use crate::lease::authority::{HeldLease, Holder, LeaseAuthority, LeaseContender, LeaseScope};
use crate::lease::branch::BranchLease;
use crate::lease::{LeaseLost, LeaseState, LostKind, Params};
use crate::{Store, StoreError};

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
    /// Kept between attempts while not holding: staleness needs observations over time.
    contender: Option<Box<dyn LeaseContender>>,
    /// The last attempt's answer while not holding.
    pub(crate) seen: LeaseState,
    pub(crate) gate: Gate,
    /// The last fencing check that failed only because the folder could not be listed.
    pub(crate) check_error: Option<String>,
    pub(super) last_poll: Option<Instant>,
    /// A test lease is in force: no acquisition, no re-check.
    pub(super) fixed: bool,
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

impl Store {
    /// `main` has rows to export while the database holds any unexported, from any run: rows
    /// an earlier run left behind keep its record unreleased when the lease is let go, as this
    /// run's commits do (at open and at every acquisition).
    pub(crate) fn note_unexported_at_rest(&self) {
        let unexported = crate::export::any_unexported(&self.conn);
        self.ctl.activity.set_unexported(unexported);
    }
}

impl Store {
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
            if let Some(why) = self.not_ours_here(true) {
                return Err(CoreError::new("LEASE_TAKEOVER_REFUSED", why)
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

    /// Whether this store holds the lease now (in memory, no folder I/O).
    pub(crate) fn holding(&self) -> bool {
        self.export.lease.quick_check().is_ok()
    }

    fn contender(&mut self) -> &mut dyn LeaseContender {
        let LeaseCtl {
            contender,
            authority,
            activity,
            ..
        } = &mut self.ctl;
        let who = Holder::new(self.server_id.clone())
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
        if let Some(why) = self.not_ours_here(false) {
            self.release_lost();
            self.ctl.seen = LeaseState::lost(LostKind::Unavailable, why);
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
        self.note_unexported_at_rest();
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
    pub(super) fn recheck_result(&mut self, checked: Result<u64, LeaseLost>) {
        match checked {
            Ok(_) => self.ctl.check_error = None,
            Err(l) if l.transient => self.ctl.check_error = Some(l.reason),
            Err(_) => self.release_lost(),
        }
    }

    /// A lease that is no longer held (lost, self-fenced) is dropped: `LEASE_LOST` until the
    /// next acquisition.
    pub(super) fn release_lost(&mut self) {
        if let Some(lease) = self.export.lease.real() {
            self.ctl.seen = lease.state();
            self.ctl.check_error = None;
            self.ctl.gate = Gate::Open;
            self.export.lease = StoreLease::default();
            self.phase.io_gen += 1;
        }
    }

    /// The lease state as status reports it.
    pub fn lease_state(&self) -> LeaseState {
        match &self.export.lease.0 {
            Some(l) => l.state(),
            None => self.ctl.seen.clone(),
        }
    }

    /// The local lease of `main` ([`crate::lease::authority::FolderLeaseAuthority`]'s), while
    /// one is in force.
    pub fn lease(&self) -> Option<&BranchLease> {
        self.export.lease.0.as_ref()?.as_any().downcast_ref()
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
}

impl LeaseCtl {
    /// The block can lift on the very next pass (no directory-cache wait).
    pub(super) fn gate_needs_no_wait(&self) -> bool {
        matches!(self.gate, Gate::Pending { wait_until: None })
    }
}
