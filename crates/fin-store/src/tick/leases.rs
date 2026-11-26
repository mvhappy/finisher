//! The store's lease control ([`LeaseCtl`]): a lease per branch, acquired on demand (spec 4
//! §4.9.3 "Acquisition on demand"; U2 stage 3 Task 6), its fencing re-check and what follows a
//! loss, a takeover and the test lease (`super` module docs, steps 3 and 4, and "The ordering
//! rule").
//!
//! A branch's lease is acquired by the first write to it ([`Store::acquire`], from
//! `crate::write`), by the restart shortcut at open (rows an earlier run left unexported), by a
//! poll for a branch with rows still to export, and by a takeover. Reads never acquire. Each
//! branch keeps its own contender (staleness needs observations over time), its last answer
//! and its activity signal. Until Task 7 the ordering rule's gate is one for the store: any
//! acquisition makes it pending, as the project lease's did.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use fin_core::CoreError;
use fin_core::branch::MAIN;

use crate::lease::activity::Activity;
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

/// The leases as the store drives them. The leases in force (the fences) are
/// `ExportState::leases`.
pub(crate) struct LeaseCtl {
    pub(crate) params: Params,
    /// Per branch, kept between attempts while not holding: staleness needs observations over
    /// time.
    contenders: BTreeMap<String, Box<dyn LeaseContender>>,
    /// Per branch: the last attempt's answer, or why its lease went, while not holding.
    seen: BTreeMap<String, LeaseState>,
    /// Per branch not held: another server its record names, as the last observation found
    /// ([`Store::observe_main`]; no attempt made).
    observed: BTreeMap<String, LeaseState>,
    pub(crate) gate: Gate,
    /// The last fencing check that failed only because the folder could not be listed.
    pub(crate) check_error: Option<String>,
    pub(super) last_poll: Option<Instant>,
    /// A test lease is in force (`Store::set_test_lease`): every branch is held at this epoch
    /// (or lost), with no acquisition and no re-check.
    pub(super) fixed: Option<(u64, bool)>,
    /// Where leases come from (`folder::Backends::authority`; the folder's own by default).
    authority: Arc<dyn LeaseAuthority>,
    /// Per branch: its activity, handed to every lease of it at its acquisition (spec 4
    /// §4.9.3 "Idle release"; one signal per branch for the store's life).
    activities: BTreeMap<String, Activity>,
}

impl LeaseCtl {
    pub(crate) fn new(params: Params, authority: Arc<dyn LeaseAuthority>) -> LeaseCtl {
        LeaseCtl {
            params,
            contenders: BTreeMap::new(),
            seen: BTreeMap::new(),
            observed: BTreeMap::new(),
            gate: Gate::Open,
            check_error: None,
            last_poll: None,
            fixed: None,
            authority,
            activities: BTreeMap::new(),
        }
    }

    /// Now, by the lease's monotonic clock.
    pub(crate) fn now(&self) -> Instant {
        self.params.clock.now()
    }

    /// `branch`'s activity signal (made on first use).
    pub(crate) fn activity(&mut self, branch: &str) -> Activity {
        self.activities
            .entry(branch.to_string())
            .or_default()
            .clone()
    }

    /// A commit landed on `branch`: its idle window starts again, and it has rows to export
    /// until an export finds none ([`LeaseCtl::note_exported`]).
    pub(crate) fn note_committed(&mut self, branch: &str) {
        let a = self.activity(branch);
        a.committed();
        a.set_unexported(true);
    }

    /// An export pass found nothing left to export on `branch`.
    pub(crate) fn note_exported(&self, branch: &str) {
        if let Some(a) = self.activities.get(branch) {
            a.set_unexported(false);
        }
    }

    /// Why `branch` is not held, while it is not: the last attempt's answer, or why its lease
    /// went; never taken: [`LostKind::NotTaken`].
    pub(crate) fn seen(&self, branch: &str) -> LeaseState {
        let quiet = |s: &LeaseState| {
            matches!(
                s,
                LeaseState::Lost {
                    kind: LostKind::NotTaken | LostKind::Released | LostKind::IdleReleased,
                    ..
                }
            )
        };
        match (self.seen.get(branch), self.observed.get(branch)) {
            (Some(s), Some(o)) if quiet(s) => o.clone(),
            (Some(s), _) => s.clone(),
            (None, Some(o)) => o.clone(),
            (None, None) => {
                LeaseState::lost(LostKind::NotTaken, "not taken: the next write takes it")
            }
        }
    }

    /// Notes why `branch` is not held.
    pub(crate) fn set_seen(&mut self, branch: &str, state: LeaseState) {
        self.observed.remove(branch);
        self.seen.insert(branch.to_string(), state);
    }

    /// Notes `state` for every branch this store has met (a newer format, a twin).
    pub(crate) fn set_seen_all(&mut self, branches: &[String], state: &LeaseState) {
        for b in branches.iter().map(String::as_str).chain([MAIN]) {
            self.seen.insert(b.to_string(), state.clone());
        }
        for s in self.seen.values_mut() {
            *s = state.clone();
        }
    }

    /// Whether a test lease is in force.
    pub(crate) fn is_fixed(&self) -> bool {
        self.fixed.is_some()
    }

    /// The block can lift on the very next pass (no directory-cache wait).
    pub(crate) fn gate_needs_no_wait(&self) -> bool {
        matches!(self.gate, Gate::Pending { wait_until: None })
    }
}

impl Store {
    /// Seeds every branch's activity from the database (at open): rows an earlier run left
    /// unexported keep that branch's record unreleased when its lease is let go, as this run's
    /// commits do.
    pub(crate) fn note_unexported_at_rest(&mut self) {
        let pending = crate::export::unexported_branches(&self.conn);
        let mut known: BTreeSet<String> = self.ctl.activities.keys().cloned().collect();
        known.extend(pending.iter().flatten().cloned());
        for b in known {
            let unexported = pending.as_ref().is_none_or(|p| p.contains(&b));
            self.ctl.activity(&b).set_unexported(unexported);
        }
    }

    /// [`Store::note_unexported_at_rest`] for `branch` alone (at its acquisition).
    fn note_unexported_of(&mut self, branch: &str) {
        let unexported =
            crate::export::unexported_branches(&self.conn).is_none_or(|p| p.contains(branch));
        self.ctl.activity(branch).set_unexported(unexported);
    }

    /// Takes `main`'s lease over: [`Store::takeover_branch`] of `main`.
    pub fn takeover(&mut self, confirm: bool) -> Result<crate::ProjectStatus, StoreError> {
        self.takeover_branch(MAIN, confirm)
    }

    /// Takes branch `branch`'s lease over (`fin project takeover [--confirm]`, spec §3.5 and
    /// §4.9.3 "Takeover"; an id or a name): see
    /// [`BranchContender::takeover`](crate::lease::branch::BranchContender::takeover) for what
    /// `confirm` allows and the `LEASE_TAKEOVER_REFUSED` reasons. On success an import pass runs
    /// before this returns, and the ordering rule applies as after any acquisition. Holding
    /// already: the status, unchanged. A project that needs a newer Finisher is refused
    /// (`NEWER_FORMAT`, `crate::newer`).
    pub fn takeover_branch(
        &mut self,
        branch: &str,
        confirm: bool,
    ) -> Result<crate::ProjectStatus, StoreError> {
        self.reread_project_file();
        if self.follow_if_newer() {
            return Err(self.newer_takeover_refused());
        }
        // A twin takes no lease until the next open renews its id (spec 4 §4.9.1).
        if let Some(e) = self.shared_refusal() {
            return Err(e);
        }
        let branch = self.branch_or_raw(branch);
        if !self.holds(&branch) {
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
            self.clear_test_lease();
            let mut floor = self.segment_floor(&branch);
            let lease = self.contender(&branch).takeover(confirm, &mut floor)?;
            self.acquired(&branch, lease);
            self.import_pass()?;
        }
        Ok(self.status())
    }

    /// Whether this store holds any lease now (in memory, no folder I/O).
    pub(crate) fn holding(&self) -> bool {
        self.export.leases.any_held()
    }

    /// Whether this store holds `branch`'s lease now (in memory, no folder I/O).
    pub(crate) fn holds(&self, branch: &str) -> bool {
        self.export.leases.holds(branch)
    }

    fn contender(&mut self, branch: &str) -> &mut dyn LeaseContender {
        let activity = self.ctl.activity(branch);
        let LeaseCtl {
            contenders,
            authority,
            ..
        } = &mut self.ctl;
        let who = Holder::new(self.server_id.clone())
            .in_project(&self.project_id)
            .with_activity(&activity);
        let scope = LeaseScope::Branch(branch.to_string());
        contenders
            .entry(branch.to_string())
            .or_insert_with(|| authority.contender(&scope, &who))
            .as_mut()
    }

    /// The highest epoch in a segment name under `.finisher/segments/<branch>/` (0 if none; a
    /// listing cut short refuses the claim), asked by an acquisition right before its claim:
    /// with every lease file gone, the segments still carry the epochs used, so none is
    /// repeated (spec 4 §4.9.3: `base` per branch).
    fn segment_floor(&self, branch: &str) -> impl FnMut() -> Result<u64, LeaseLost> + use<> {
        let folder = self.folder.clone();
        let branch = branch.to_string();
        move || folder.highest_branch_segment_epoch(&branch)
    }

    /// While `main` is not held and nothing else says why: whom its record names as holder, read
    /// without contending (a poll's and an open's look, so status shows `LEASE_HELD` before any
    /// write attempts the lease; U2 stage 3 Task 8 makes it per branch).
    pub(crate) fn observe_main(&mut self) {
        if self.holds(MAIN) || self.ctl.is_fixed() {
            return;
        }
        let own = crate::lease::names::own_id(&self.project_id, &self.server_id);
        let scope = LeaseScope::Branch(MAIN.to_string());
        match self.ctl.authority.holder(&scope) {
            Some((holder, epoch)) if holder != own => {
                let state = LeaseState::HeldElsewhere {
                    holder,
                    epoch,
                    age_server_ms: None,
                };
                self.ctl.observed.insert(MAIN.to_string(), state);
            }
            _ => {
                self.ctl.observed.remove(MAIN);
            }
        }
    }

    /// One acquisition attempt of `branch`'s lease, outside any database lock: whether it was
    /// acquired now (held already: `false`), else this attempt's answer (`HeldElsewhere`, …).
    /// Never creates `.finisher/`: a project folder that vanished must not come back empty.
    pub(crate) fn acquire(&mut self, branch: &str) -> Result<bool, LeaseState> {
        if self.holds(branch) {
            return Ok(false);
        }
        if self.follow_if_newer() {
            return Err(self.ctl.seen(branch));
        }
        if self.shared_refusal().is_some() {
            self.drop_shared();
            return Err(self.ctl.seen(branch));
        }
        if let Some((epoch, held)) = self.ctl.fixed {
            #[cfg(any(test, feature = "test-hooks"))]
            {
                let lease = crate::lease::authority::FixedLease::new(epoch, held);
                self.export.leases.insert(branch, Box::new(lease));
                self.phase.io_gen += 1;
                return if held {
                    Ok(true)
                } else {
                    Err(self.lease_state_of(branch))
                };
            }
            #[cfg(not(any(test, feature = "test-hooks")))]
            let _ = (epoch, held);
        }
        if !self.folder.dot_is_dir() {
            let state = LeaseState::lost(
                LostKind::Unavailable,
                format!("{} cannot be reached", self.project_dir.display()),
            );
            self.ctl.set_seen(branch, state.clone());
            return Err(state);
        }
        if let Some(why) = self.not_ours_here(false) {
            self.release_lost_all();
            let state = LeaseState::lost(LostKind::Unavailable, why);
            self.ctl.set_seen(branch, state.clone());
            return Err(state);
        }
        self.release_lost(branch);
        let mut floor = self.segment_floor(branch);
        match self.contender(branch).try_acquire(&mut floor) {
            Ok(lease) => {
                self.acquired(branch, lease);
                Ok(true)
            }
            Err(state) => {
                self.ctl.set_seen(branch, state.clone());
                Err(state)
            }
        }
    }

    /// A new lease of `branch` is in force: block until caught up (module docs).
    pub(crate) fn acquired(&mut self, branch: &str, lease: Box<dyn HeldLease>) {
        self.note_unexported_of(branch);
        // A database that cannot say counts as knowing nothing: wait.
        let known = crate::db::max_epoch(&self.conn).unwrap_or(0);
        let previous = lease.previous();
        // A branch the database does not know yet is one this write makes: its id is fresh
        // in our namespace, so nothing of it can be waiting in the folder (spec 4 §4.9.3).
        let fresh = crate::branch::index::get(&self.conn, branch)
            .ok()
            .flatten()
            .is_none();
        let missing = previous.record.is_none() && !previous.damaged && !fresh;
        // A branch lease's files name servers by their device hash.
        let own = crate::lease::names::own_id(&self.project_id, &self.server_id);
        let wait = previous.other_writer_since(&own, known)
            || (missing && self.folder_has_other_writes(known));
        // The sole-writer chain (#363) follows `main`'s epochs; another server's lease of any
        // branch is a doubt of its own (`Store::sweep_doubts`).
        if branch == MAIN {
            self.note_acquired(previous, lease.epoch(), wait);
        }
        let now = self.ctl.now();
        let window = self.dir_cache().window;
        let wait_until = wait.then(|| now + window);
        // One gate until Task 7: a pending wait is never shortened by another acquisition.
        self.ctl.gate = match self.ctl.gate {
            Gate::Pending {
                wait_until: Some(t),
            } if wait_until.is_none_or(|w| w < t) => Gate::Pending {
                wait_until: Some(t),
            },
            _ => Gate::Pending { wait_until },
        };
        self.ctl.contenders.remove(branch);
        self.ctl.check_error = None;
        self.ctl.set_seen(branch, lease.state());
        self.export.leases.insert(branch, lease);
        self.phase.io_gen += 1;
    }

    /// The restart shortcut at open (spec 4 §4.9.3 "Liveness"): our own records of another run
    /// are re-taken at a fresh epoch when their branch has rows unexported, else released.
    pub(crate) fn restart_leases(&mut self) {
        let pending = crate::export::unexported_branches(&self.conn);
        let who = Holder::new(self.server_id.clone()).in_project(&self.project_id);
        let authority = self.ctl.authority.clone();
        let mut activity = |b: &str| self.ctl.activity(b);
        let kept = authority.restart(
            &who,
            &mut |b| pending.as_ref().is_none_or(|p| p.contains(b)),
            &mut activity,
        );
        for (b, lease) in kept {
            self.acquired(&b, lease);
        }
    }

    /// An attempt at the lease of each branch with rows to export that this store does not
    /// hold (an export is a write; at open and at every poll): whether any was acquired.
    pub(crate) fn acquire_unexported(&mut self) -> bool {
        let unexported = crate::export::unexported_branches(&self.conn).unwrap_or_default();
        let mut acquired = false;
        for b in unexported {
            if !self.holds(&b) && !self.import.scopes.contains_key(&b) {
                acquired |= self.acquire(&b) == Ok(true);
            }
        }
        acquired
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

    /// What the fencing re-check of a poll found for `branch` (module docs, step 3).
    pub(super) fn recheck_result(&mut self, branch: &str, checked: Result<u64, LeaseLost>) {
        match checked {
            Ok(_) => self.ctl.check_error = None,
            Err(l) if l.transient => self.ctl.check_error = Some(l.reason),
            Err(_) => self.release_lost(branch),
        }
    }

    /// `branch`'s lease, no longer held (lost, self-fenced, idle-released), is dropped: not
    /// held until the next acquisition.
    pub(crate) fn release_lost(&mut self, branch: &str) {
        let Some(lease) = self.export.leases.get(branch) else {
            return;
        };
        if lease.quick_check().is_ok() {
            return;
        }
        let state = lease.state();
        self.ctl.set_seen(branch, state);
        self.export.leases.remove(branch);
        if !self.holding() {
            self.ctl.gate = Gate::Open;
            self.ctl.check_error = None;
        }
        self.phase.io_gen += 1;
    }

    /// [`Store::release_lost`] of every branch.
    pub(crate) fn release_lost_all(&mut self) {
        for b in self.export.leases.branches() {
            self.release_lost(&b);
        }
    }

    /// Lets go of every lease (a newer format, a twin): nothing is released; each reads `why`.
    pub(crate) fn let_go_all(&mut self, why: &LeaseState) {
        let gone = self.export.leases.take_all();
        let branches: Vec<String> = gone.keys().cloned().collect();
        drop(gone);
        self.ctl.set_seen_all(&branches, why);
        self.ctl.gate = Gate::Open;
        self.ctl.check_error = None;
        self.ctl.contenders.clear();
        self.phase.io_gen += 1;
    }

    /// `main`'s lease state (`status.lease` until the wire change, U2 stage 3 Task 12).
    pub fn lease_state(&self) -> LeaseState {
        self.lease_state_of(MAIN)
    }

    /// `branch`'s lease state: its lease's while one is here, else why there is none.
    pub fn lease_state_of(&self, branch: &str) -> LeaseState {
        match self.export.leases.get(branch) {
            Some(l) => l.state(),
            #[cfg(any(test, feature = "test-hooks"))]
            None if self.ctl.fixed.is_some() => {
                let (epoch, held) = self.ctl.fixed.unwrap_or_default();
                crate::lease::authority::FixedLease::new(epoch, held).state()
            }
            None => self.ctl.seen(branch),
        }
    }

    /// The local lease of `main` ([`crate::lease::authority::FolderLeaseAuthority`]'s), while
    /// one is in force.
    pub fn lease(&self) -> Option<&BranchLease> {
        self.lease_of(MAIN)
    }

    /// The local lease of `branch`, while one is in force.
    pub fn lease_of(&self, branch: &str) -> Option<&BranchLease> {
        self.export.leases.get(branch)?.as_any().downcast_ref()
    }

    /// Test hook: this store holds (or has lost) every branch's lease at `epoch`, replacing the
    /// real ones. Commits and export write only while `held`, at `epoch`; `tick` no longer
    /// acquires or re-checks, and the ordering rule does not apply.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn set_test_lease(&mut self, epoch: u64, held: bool) {
        self.ctl.fixed = Some((epoch, held));
        let mut branches: BTreeSet<String> = self.export.leases.branches().into_iter().collect();
        branches.extend(crate::db::branches(&self.conn).unwrap_or_default());
        branches.insert(MAIN.to_string());
        for b in &branches {
            let lease = crate::lease::authority::FixedLease::new(epoch, held);
            self.export.leases.insert(b, Box::new(lease));
            let state = self.lease_state_of(b);
            self.ctl.set_seen(b, state);
        }
        self.phase.io_gen += 1;
        self.ctl.gate = Gate::Open;
        self.ctl.contenders.clear();
    }

    /// Test hook: the test lease ([`Store::set_test_lease`]) is gone; the next write acquires
    /// real leases again.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn clear_test_lease_for_test(&mut self) {
        self.clear_test_lease();
    }

    /// Lets go of a test lease in force, if any (a takeover takes a real one).
    fn clear_test_lease(&mut self) {
        if self.ctl.fixed.take().is_some() {
            for b in self.export.leases.branches() {
                if self.export.leases.real(&b).is_none() {
                    self.export.leases.remove(&b);
                    self.ctl.seen.remove(&b);
                }
            }
            self.phase.io_gen += 1;
        }
    }

    /// Test hook: the branches whose lease this store holds now, in id order.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn held_branches_for_test(&self) -> Vec<String> {
        self.export.leases.held()
    }

    /// Test hook: one acquisition attempt of `branch`'s lease (as a write's), with the import
    /// pass a write would run after it when no wait is due; whether it is held after.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn acquire_for_test(&mut self, branch: &str) -> bool {
        let id = self.branch_or_raw(branch);
        if self.acquire(&id) == Ok(true) && self.ctl.gate_needs_no_wait() {
            let _ = self.import_pass();
        }
        self.holds(&id)
    }
}
