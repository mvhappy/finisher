//! The store's lease control ([`LeaseCtl`]): a lease per branch, acquired on demand (spec 4
//! §4.9.3 "Acquisition on demand"; U2 stage 3 Task 6), its fencing re-check and what follows a
//! loss, a takeover and the test lease (`super` module docs, steps 3 and 4, and "The ordering
//! rule").
//!
//! A branch's lease is acquired by the first write to it (`crate::write`), by the restart
//! shortcut at open (rows an earlier run left unexported), by a poll for a branch with rows
//! still to export, by a compaction run that starts, a sweep, a project-file write and a
//! takeover (`super::acquire`). Reads never acquire. Each
//! branch keeps its own contender (staleness needs observations over time), its last answer
//! and its activity signal. The ordering rule's gate is per branch (Task 7): an acquisition
//! makes its own branch's pending ([`Gate`]), and only that branch's commits and exports wait.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use fin_core::CoreError;
use fin_core::branch::MAIN;

use crate::lease::activity::Activity;
use crate::lease::authority::{LeaseAuthority, LeaseContender};
use crate::lease::branch::BranchLease;
use crate::lease::{LeaseLost, LeaseState, LostKind, Params};
use crate::{Store, StoreError};

/// A branch's ordering-rule block (`super` module docs, "The ordering rule"): its commits and
/// exports wait until a clean import pass that started at or after `since` (its acquisition)
/// and, when the directory-cache wait applies, at or after `wait_until`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pending {
    pub(crate) since: Instant,
    pub(crate) wait_until: Option<Instant>,
    /// The database knew the branch at its acquisition: a pass that takes it out (orphans or
    /// deletes it) lifts the block, which then guards nothing (`Store::after_pass`).
    pub(crate) known: bool,
}

impl Pending {
    /// Whether a pass that started at `started` may lift it.
    pub(crate) fn lifted_by(&self, started: Instant) -> bool {
        started >= self.since && self.wait_until.is_none_or(|t| started >= t)
    }

    /// Whether its directory-cache wait is over at `now` (or never applied).
    pub(crate) fn waited(&self, now: Instant) -> bool {
        self.wait_until.is_none_or(|t| now >= t)
    }
}

/// The ordering rule's gates, by branch (U2 stage 3 Task 7): a branch with no entry is open.
/// Only a held branch has one; it goes with its lease (a release, a loss, a let-go). A value is
/// a snapshot ([`LeaseCtl::gate`]) that a refused write or run restores its branches from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Gate(BTreeMap<String, Pending>);

impl Gate {
    /// No branch is blocked.
    #[expect(
        non_upper_case_globals,
        reason = "reads as the gate's state, as before"
    )]
    pub(crate) const Open: Gate = Gate(BTreeMap::new());

    /// `branch`'s block, if it has one.
    pub(crate) fn of(&self, branch: &str) -> Option<Pending> {
        self.0.get(branch).copied()
    }

    /// The blocked branches, in map order.
    pub(crate) fn branches(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }
}

/// The leases as the store drives them. The leases in force (the fences) are
/// `ExportState::leases`.
pub(crate) struct LeaseCtl {
    pub(crate) params: Params,
    /// Per branch, kept between attempts while not holding: staleness needs observations over
    /// time.
    pub(super) contenders: BTreeMap<String, Box<dyn LeaseContender>>,
    /// Per branch: the last attempt's answer, or why its lease went, while not holding.
    seen: BTreeMap<String, LeaseState>,
    /// Per branch not held: another server its record names, as the last observation found
    /// ([`Store::observe_main`]; no attempt made).
    pub(super) observed: BTreeMap<String, LeaseState>,
    /// When `main`'s holder was last observed (a poll looks at most once a beat).
    pub(super) observed_at: Option<Instant>,
    /// Per branch a poll's attempt was refused for: no attempt by a poll before then.
    pub(super) retry_at: BTreeMap<String, Instant>,
    /// Per held branch: its block, changed only through [`LeaseCtl::arm`],
    /// [`LeaseCtl::open_gate`] and their kin, which keep each branch's `Activity` gate flag
    /// with it (D2: a lease is not idle-released while its block is pending).
    gate: Gate,
    /// Per branch: the end of the directory-cache wait its last acquisition armed, kept after
    /// the lease goes (a refused write's release, an idle release): a pending wait survives
    /// release and re-acquisition in the process (D2), so a re-take of our own record inside
    /// it (no foreign writer named any more) still waits for the folder.
    pub(super) waits: BTreeMap<String, Instant>,
    /// The last fencing check that failed only because the folder could not be listed.
    pub(crate) check_error: Option<String>,
    pub(super) last_poll: Option<Instant>,
    /// A test lease is in force (`Store::set_test_lease`): every branch is held at this epoch
    /// (or lost), with no acquisition and no re-check.
    pub(super) fixed: Option<(u64, bool)>,
    /// Where leases come from (`folder::Backends::authority`; the folder's own by default).
    pub(super) authority: Arc<dyn LeaseAuthority>,
    /// Per branch: its activity, handed to every lease of it at its acquisition (spec 4
    /// §4.9.3 "Idle release"; one signal per branch for the store's life).
    activities: BTreeMap<String, Activity>,
    /// Folder looks so far: holder observations, contender attempts (a test hook reads them).
    pub(super) looks: (u64, u64),
    /// Per branch: an acquisition's epoch not yet raised in `lease_branches` (`super::floor`).
    pub(crate) unraised: BTreeMap<String, u64>,
    /// A write's acquisitions run: their raises wait for its transaction (`super::floor`).
    pub(super) defer_floor: bool,
    /// Test hook: every raise of the floor fails (`Store::fail_floor_raises_for_test`).
    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) fail_raises: bool,
}

impl LeaseCtl {
    pub(crate) fn new(params: Params, authority: Arc<dyn LeaseAuthority>) -> LeaseCtl {
        LeaseCtl {
            params,
            contenders: BTreeMap::new(),
            seen: BTreeMap::new(),
            observed: BTreeMap::new(),
            observed_at: None,
            retry_at: BTreeMap::new(),
            gate: Gate::Open,
            waits: BTreeMap::new(),
            check_error: None,
            last_poll: None,
            fixed: None,
            authority,
            activities: BTreeMap::new(),
            looks: (0, 0),
            unraised: BTreeMap::new(),
            defer_floor: false,
            #[cfg(any(test, feature = "test-hooks"))]
            fail_raises: false,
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
        match (self.seen.get(branch), self.observed.get(branch)) {
            (Some(s), Some(o)) if quiet(s) => o.clone(),
            (Some(s), _) => s.clone(),
            (None, Some(o)) => o.clone(),
            (None, None) => {
                LeaseState::lost(LostKind::NotTaken, "not taken: the next write takes it")
            }
        }
    }

    /// The branches with a note of why they are not held (an attempt's answer, a loss, a look
    /// at the holder), sorted by id.
    pub(crate) fn noted_branches(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .seen
            .keys()
            .chain(self.observed.keys())
            .cloned()
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// Notes why `branch` is not held.
    pub(crate) fn set_seen(&mut self, branch: &str, state: LeaseState) {
        self.observed.remove(branch);
        self.seen.insert(branch.to_string(), state);
    }

    /// Notes `state` (a newer format, a twin) for the branches let go (`let_go`), and for
    /// `main` and every other branch this store has met that has no reason of its own: another
    /// server holding one (`HeldElsewhere`, `Stale`) or a loss by evidence is kept.
    pub(crate) fn set_seen_all(&mut self, let_go: &[String], state: &LeaseState) {
        for b in let_go {
            self.seen.insert(b.clone(), state.clone());
        }
        self.seen
            .entry(MAIN.to_string())
            .or_insert_with(|| state.clone());
        for s in self.seen.values_mut() {
            if quiet(s) || matches!(s, LeaseState::Held { .. }) {
                *s = state.clone();
            }
        }
    }

    /// Forgets every branch's note whose reason is one of `reasons` (a newer format that is
    /// not any more): the branch reads as not taken again.
    pub(crate) fn forget_seen(&mut self, reasons: &[&str]) {
        self.seen.retain(|_, s| {
            !matches!(s, LeaseState::Lost { reason, .. } if reasons.contains(&reason.as_str()))
        });
    }

    /// Whether a test lease is in force.
    pub(crate) fn is_fixed(&self) -> bool {
        self.fixed.is_some()
    }

    /// The ordering rule's gates now (a snapshot).
    pub(crate) fn gate(&self) -> Gate {
        self.gate.clone()
    }

    /// `branch`'s block, if it has one.
    pub(crate) fn gate_of(&self, branch: &str) -> Option<Pending> {
        self.gate.of(branch)
    }

    /// Whether `branch` is blocked by the ordering rule.
    pub(crate) fn gated(&self, branch: &str) -> bool {
        self.gate.0.contains_key(branch)
    }

    /// `branch`'s acquisition blocks it (`pending`); its lease is kept from its idle release
    /// until the block lifts.
    pub(crate) fn arm(&mut self, branch: &str, pending: Pending) {
        self.activity(branch).set_gate_pending(true);
        self.gate.0.insert(branch.to_string(), pending);
    }

    /// `branch`'s block lifts (or goes with its lease).
    pub(crate) fn open_gate(&mut self, branch: &str) {
        if self.gate.0.remove(branch).is_some()
            && let Some(a) = self.activities.get(branch)
        {
            a.set_gate_pending(false);
        }
    }

    /// Every block lifts (every lease let go, a test lease).
    pub(crate) fn open_all(&mut self) {
        for b in self.gate.branches() {
            self.open_gate(&b);
        }
    }

    /// Each of `branches` is blocked as in `gate` (a snapshot from before a refused write or
    /// run that took them) where `holds` (only a held branch has a block); open elsewhere.
    pub(crate) fn restore_gates(
        &mut self,
        branches: &[String],
        gate: &Gate,
        holds: impl Fn(&str) -> bool,
    ) {
        for b in branches {
            match gate.of(b).filter(|_| holds(b)) {
                Some(p) => self.arm(b, p),
                None => self.open_gate(b),
            }
        }
    }
}

/// A state that gives no reason of its own: never taken, or let go by this server.
fn quiet(s: &LeaseState) -> bool {
    matches!(
        s,
        LeaseState::Lost {
            kind: LostKind::NotTaken | LostKind::Released | LostKind::IdleReleased,
            ..
        }
    )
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
            let mut floor = self.acquisition_floor(&branch);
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
        // Its block goes with it; a wait it armed is kept for its next acquisition (D2).
        self.ctl.open_gate(branch);
        if !self.holding() {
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
        self.ctl.open_all();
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
                let lease = crate::lease::authority::FixedLease::new(epoch, held);
                crate::lease::authority::HeldLease::state(&lease)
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
        self.ctl.open_all();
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

    /// Test hook: the lease's folder looks so far: `main`'s holder observed, acquisition
    /// attempts (each reads the folder).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn lease_looks_for_test(&self) -> (u64, u64) {
        self.ctl.looks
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
        let _ = self.acquire_lifting(std::slice::from_ref(&id), false);
        self.holds(&id)
    }
}
