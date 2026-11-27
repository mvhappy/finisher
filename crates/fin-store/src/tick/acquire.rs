//! Acquiring a branch's lease (spec 4 §4.9.3 "Acquisition on demand"; U2 stage 3 Task 6):
//! one attempt ([`Store::acquire`], private to the lease control), what a new lease sets
//! ([`Store::acquired`]) and the entry points.
//!
//! Every acquisition arms its own branch's ordering-rule block (Task 7; none for a brand-new
//! branch of this device), and every one lifts it the same way once no wait is due
//! (`super::gate`). Outside the tick that is [`Store::acquire_lifting`], the only way in for a
//! write's set, a sweep, `set_collect`, a genesis backfill, an asked-for compaction and the
//! test hook (D2's inline pass, filtered to the branches it named), and
//! [`Store::acquire_for_run`] for a compaction run's start (which lets go of what it took,
//! [`Store::release_taken_by`], when it ends or cannot run). The open
//! ([`Store::acquire_at_open`]) and a poll ([`Store::acquire_unexported`]) run the full pass
//! themselves right after: an open's step 7, a poll's pass through its access
//! (`tick::phased`).

use std::collections::BTreeSet;

use fin_core::branch::{MAIN, order_key};

use super::leases::Pending;
use crate::lease::authority::{HeldLease, Holder, LeaseContender, LeaseScope, RecordHolder};
use crate::lease::{LeaseLost, LeaseState, LostKind};
use crate::{Store, StoreError};

/// One attempt at a branch's lease between [`Store::acquire_begin`] and [`Store::acquire_end`]:
/// its folder I/O ([`Attempt::run`]) needs no store.
pub(crate) struct Attempt {
    contender: Box<dyn LeaseContender>,
    /// The branch's own contender (put back after a refusal), not a relay's one-off.
    kept: bool,
    floor: Box<dyn FnMut() -> Result<u64, LeaseLost> + Send>,
}

impl Attempt {
    /// The attempt's folder I/O: the claim, the record (`LeaseContender::try_acquire`).
    pub(crate) fn run(&mut self) -> Result<Box<dyn HeldLease>, LeaseState> {
        self.contender.try_acquire(&mut *self.floor)
    }
}

/// What [`Store::acquire_begin`] found: held already, acquired in memory (a test lease), or an
/// attempt to run.
pub(crate) enum Begin {
    Held,
    #[cfg(any(test, feature = "test-hooks"))]
    Taken,
    Try(Attempt),
}

/// Per branch, in id order: acquired now (`true`), held already (`false`), or the refusal.
pub(crate) type Attempts = Vec<(String, Result<bool, LeaseState>)>;

/// `branches` in id order (spec 4 §4.9.1: `main`, then by (number, tag), the bare id first).
pub(crate) fn in_id_order<'a>(branches: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let set: BTreeSet<&String> = branches.into_iter().collect();
    let mut v: Vec<String> = set.into_iter().cloned().collect();
    v.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
    v
}

impl Store {
    /// Attempts at the lease of each of `branches` this server does not hold, in id order,
    /// outside any database lock; then the blocks of `branches` lifted where they may now
    /// ([`Store::lift`]: D2's inline pass, one for the set). `all` (a write's set, all or
    /// nothing): no pass when any was refused, as the write is refused and lets go of what it
    /// took.
    pub(crate) fn acquire_lifting(
        &mut self,
        branches: &[String],
        all: bool,
    ) -> Result<Attempts, StoreError> {
        self.lifting(branches, all, None)
    }

    /// [`Store::acquire_lifting`] for a write's round after its folder phase
    /// (`crate::write::phase`): `refused`, the set already met a refusal there (no pass then
    /// for a set); `phased`, the phase ran the targets' inline pass, so only a branch acquired
    /// now (one the phase could not take) is lifted here, under the store.
    pub(crate) fn acquire_lifting_after(
        &mut self,
        branches: &[String],
        all: bool,
        refused: bool,
        phased: bool,
    ) -> Result<Attempts, StoreError> {
        self.lifting_as(branches, all, None, (refused, phased))
    }

    /// [`Store::acquire_lifting`], each attempt holding its lease as a relay for `relay` when
    /// set (`super::relay`).
    pub(super) fn lifting(
        &mut self,
        branches: &[String],
        all: bool,
        relay: Option<&str>,
    ) -> Result<Attempts, StoreError> {
        self.lifting_as(branches, all, relay, (false, false))
    }

    fn lifting_as(
        &mut self,
        branches: &[String],
        all: bool,
        relay: Option<&str>,
        (refused_before, phased): (bool, bool),
    ) -> Result<Attempts, StoreError> {
        let out: Attempts = in_id_order(branches)
            .into_iter()
            .map(|b| {
                let r = self.acquire_as(&b, relay);
                (b, r)
            })
            .collect();
        let refused = refused_before || out.iter().any(|(_, r)| r.is_err());
        if all && refused {
            return Ok(out);
        }
        if phased {
            let now: Vec<String> = out
                .iter()
                .filter(|(_, r)| *r == Ok(true))
                .map(|(b, _)| b.clone())
                .collect();
            self.lift(&now)?;
        } else {
            self.lift(branches)?;
        }
        Ok(out)
    }

    /// An open's acquisitions (spec 4 §4.9.3): the restart shortcut's re-takes, the branches
    /// with rows to export, and `main` at a create (its creator takes it, as any new branch's
    /// does); then `main`'s holder observed. The open's import pass follows at once.
    pub(crate) fn acquire_at_open(&mut self, create: bool) {
        self.restart_leases();
        self.acquire_unexported();
        if create {
            let _ = self.acquire(MAIN);
        }
        self.observe_main();
    }

    pub(super) fn contender(&mut self, branch: &str) -> &mut dyn LeaseContender {
        let who = self.holder_of(branch);
        let super::leases::LeaseCtl {
            contenders,
            authority,
            ..
        } = &mut self.ctl;
        let scope = LeaseScope::Branch(branch.to_string());
        contenders
            .entry(branch.to_string())
            .or_insert_with(|| authority.contender(&scope, &who))
            .as_mut()
    }

    /// This server contending for `branch`, with the branch's activity.
    fn holder_of(&mut self, branch: &str) -> Holder {
        let activity = self.ctl.activity(branch);
        Holder::new(self.server_id.clone())
            .in_project(&self.project_id)
            .with_activity(&activity)
    }

    /// An acquisition's floor, asked right before its claim: the highest epoch in a segment
    /// name under `.finisher/segments/<branch>/` (0 if none; a listing cut short refuses the
    /// claim) and `branch`'s row in `lease_branches` (`super::floor`), read now under the store
    /// (a database that cannot say refuses the claim too). With every lease file gone the
    /// segments still carry the epochs exported, and the row every epoch this server acquired,
    /// across restarts, so none is repeated (spec 4 §4.9.3: `base` per branch).
    pub(super) fn acquisition_floor(
        &self,
        branch: &str,
    ) -> impl FnMut() -> Result<u64, LeaseLost> + Send + use<> {
        let folder = self.folder.clone();
        let branch = branch.to_string();
        let row = self.db_floor(&branch);
        move || {
            Ok(row
                .clone()?
                .max(folder.highest_branch_segment_epoch(&branch)?))
        }
    }

    /// While `main` is not held and nothing else says why: whom its record names as holder, read
    /// without contending (an open's look and a poll's, so status shows `LEASE_HELD` before any
    /// write attempts the lease; U2 stage 3 Task 8 makes it per branch). A poll looks at most
    /// once a beat: the record is read uncached, under the store lock.
    pub(crate) fn observe_main(&mut self) {
        if self.holds(MAIN) || self.ctl.is_fixed() {
            return;
        }
        let now = self.ctl.now();
        let every = self.ctl.params.heartbeat;
        if self
            .ctl
            .observed_at
            .is_some_and(|t| now.saturating_duration_since(t) < every)
        {
            return;
        }
        self.ctl.observed_at = Some(now);
        let own = crate::lease::names::own_id(&self.project_id, &self.server_id);
        let scope = LeaseScope::Branch(MAIN.to_string());
        self.ctl.looks.0 += 1;
        match self.ctl.authority.holder(&scope) {
            RecordHolder::Held { holder, epoch } if holder != own => {
                let state = LeaseState::HeldElsewhere {
                    holder,
                    epoch,
                    age_server_ms: None,
                };
                self.ctl.observed.insert(MAIN.to_string(), state);
            }
            // A record that cannot be read (torn, an I/O error) says nothing: what was noted
            // stays until a look that can tell.
            RecordHolder::Unknown => {}
            RecordHolder::Held { .. } | RecordHolder::Free => {
                self.ctl.observed.remove(MAIN);
                // The holder an attempt found has let go: its note no longer says why `main`
                // is not held (else it would read `LEASE_HELD` until the next attempt).
                if matches!(self.ctl.seen(MAIN), LeaseState::HeldElsewhere { .. }) {
                    let why = "released by the server that held it";
                    self.ctl
                        .set_seen(MAIN, LeaseState::lost(LostKind::Released, why));
                }
            }
        }
    }

    /// One acquisition attempt of `branch`'s lease, outside any database lock: whether it was
    /// acquired now (held already: `false`), else this attempt's answer (`HeldElsewhere`, …).
    /// Never creates `.finisher/`: a project folder that vanished must not come back empty.
    /// Its caller lifts the block it arms (module docs).
    pub(super) fn acquire(&mut self, branch: &str) -> Result<bool, LeaseState> {
        self.acquire_as(branch, None)
    }

    /// [`Store::acquire`], holding the lease as a relay for `relay` when set (`super::relay`).
    /// A branch a write's folder phase is acquiring (`crate::write::phase`) is not attempted
    /// under the store: it answers the branch's last state, and the phase's acquisition stands.
    fn acquire_as(&mut self, branch: &str, relay: Option<&str>) -> Result<bool, LeaseState> {
        if self.writes.flying(branch) {
            return Err(LeaseState::lost(
                LostKind::Unavailable,
                "a write is acquiring this branch's lease",
            ));
        }
        match self.acquire_begin(branch, relay)? {
            Begin::Held => Ok(false),
            #[cfg(any(test, feature = "test-hooks"))]
            Begin::Taken => Ok(true),
            Begin::Try(mut t) => {
                let tried = t.run();
                self.acquire_end(branch, t, tried)
            }
        }
    }

    /// The in-memory start of one attempt at `branch`'s lease (U2 stage 3 Task 10: the folder
    /// I/O, [`Attempt::run`], may then run without the store): held already, refused at once
    /// (the folder unreachable, a newer project file, a twin), else the attempt, holding the
    /// branch's contender until [`Store::acquire_end`] puts it back.
    pub(crate) fn acquire_begin(
        &mut self,
        branch: &str,
        relay: Option<&str>,
    ) -> Result<Begin, LeaseState> {
        if self.holds(branch) {
            return Ok(Begin::Held);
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
                    Ok(Begin::Taken)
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
        let floor = Box::new(self.acquisition_floor(branch));
        self.ctl.looks.1 += 1;
        let (contender, kept) = match relay {
            None => {
                self.contender(branch);
                let c = self.ctl.contenders.remove(branch);
                (c.expect("the branch's contender was just made"), true)
            }
            // A contender of its own for this attempt only, never kept: the branch's ordinary
            // one (and its evidence) is untouched, so no later attempt relays.
            Some(device) => {
                let who = self.holder_of(branch).relaying(device);
                let scope = LeaseScope::Branch(branch.to_string());
                (self.ctl.authority.contender(&scope, &who), false)
            }
        };
        Ok(Begin::Try(Attempt {
            contender,
            kept,
            floor,
        }))
    }

    /// The in-memory end of attempt `t` ([`Store::acquire_begin`]) with what its folder I/O
    /// found (`tried`): the lease put in force (acquired now), or the refusal noted and the
    /// contender, with its evidence, kept for the next attempt.
    pub(crate) fn acquire_end(
        &mut self,
        branch: &str,
        t: Attempt,
        tried: Result<Box<dyn HeldLease>, LeaseState>,
    ) -> Result<bool, LeaseState> {
        match tried {
            Ok(lease) => {
                self.acquired(branch, lease);
                Ok(true)
            }
            Err(state) => {
                if t.kept {
                    self.ctl
                        .contenders
                        .entry(branch.to_string())
                        .or_insert(t.contender);
                }
                self.ctl.set_seen(branch, state.clone());
                Err(state)
            }
        }
    }

    /// A new lease of `branch` is in force: block until caught up (`super::leases` docs).
    pub(super) fn acquired(&mut self, branch: &str, lease: Box<dyn HeldLease>) {
        self.note_unexported_of(branch);
        // Epochs are per branch (spec 4 §4.9.3): what this database knows of `branch`'s. A
        // database that cannot say counts as knowing nothing: wait.
        let known = crate::db::max_epoch_of(&self.conn, branch).unwrap_or(0);
        let previous = lease.previous();
        let missing = previous.record.is_none() && !previous.damaged && !self.fresh(branch);
        // A branch lease's files name servers by their device hash.
        let own = crate::lease::names::own_id(&self.project_id, &self.server_id);
        let wait = previous.other_writer_since(&own, known)
            || (missing && self.folder_has_other_writes(branch, known));
        // The sole-writer chain (#363) follows `main`'s epochs; another server's lease of any
        // branch is a doubt of its own (`Store::sweep_doubts`).
        if branch == MAIN {
            self.note_acquired(previous, lease.epoch(), wait);
        }
        let now = self.ctl.now();
        let window = self.dir_cache().window;
        // A wait an earlier lease of `branch` armed and did not see out still holds (D2).
        self.ctl.waits.retain(|_, t| *t > now);
        let kept = self.ctl.waits.get(branch).copied();
        let wait_until = wait.then(|| now + window).max(kept);
        if let Some(t) = wait_until {
            self.ctl.waits.insert(branch.to_string(), t);
        }
        // Its own block (Task 7), kept from its idle release while pending (D2). A brand-new
        // branch of this device has none: nothing can exist under a fresh id.
        if wait_until.is_none() && self.fresh(branch) {
            self.ctl.open_gate(branch);
        } else {
            let since = now;
            let known = crate::db::latest_rev(&self.conn, branch)
                .ok()
                .flatten()
                .is_some();
            let pending = Pending {
                since,
                wait_until,
                known,
            };
            self.ctl.arm(branch, pending);
        }
        self.ctl.contenders.remove(branch);
        self.ctl.retry_at.remove(branch);
        self.ctl.check_error = None;
        self.ctl.set_seen(branch, lease.state());
        let epoch = lease.epoch();
        self.export.leases.insert(branch, lease);
        self.phase.io_gen += 1;
        // Its floor across restarts: at once, or in the write's transaction (`super::floor`).
        self.note_floor(branch, epoch);
    }

    /// Whether `branch` is a new branch of this device: an id in its own namespace that the
    /// database does not know yet, so nothing of it can be waiting in the folder (spec 4
    /// §4.9.3 "New branches"). Another device's branch not imported yet is not.
    fn fresh(&self, branch: &str) -> bool {
        let ours = self
            .namespace()
            .is_some_and(|(_, tag)| order_key(branch).2 == Some(tag.as_str()));
        ours && crate::branch::index::get(&self.conn, branch)
            .ok()
            .flatten()
            .is_none()
    }

    /// [`Store::note_unexported_at_rest`] for `branch` alone (at its acquisition).
    fn note_unexported_of(&mut self, branch: &str) {
        let unexported =
            crate::export::unexported_branches(&self.conn).is_none_or(|p| p.contains(branch));
        self.ctl.activity(branch).set_unexported(unexported);
    }

    /// The restart shortcut at open (spec 4 §4.9.3 "Liveness"): our own records of another run
    /// are re-taken at a fresh epoch when their branch has rows unexported, else released.
    fn restart_leases(&mut self) {
        let pending = crate::export::unexported_branches(&self.conn);
        let who = Holder::new(self.server_id.clone()).in_project(&self.project_id);
        let authority = self.ctl.authority.clone();
        let mut floors = super::floor::DbFloors::new(&self.conn);
        let activities = &mut self.ctl;
        let mut activity = |b: &str| activities.activity(b);
        let kept = authority.restart(
            &who,
            &mut |b| pending.as_ref().is_none_or(|p| p.contains(b)),
            &mut activity,
            &mut floors,
        );
        // Every re-take's epoch, the ones released at once too (review round 1, B1).
        let taken = floors.taken;
        for (b, lease) in kept {
            self.acquired(&b, lease);
        }
        self.note_floors(taken);
    }

    /// An attempt at the lease of each branch with rows to export that this store does not
    /// hold (an export is a write; at open and at every poll): the branches acquired.
    pub(super) fn acquire_unexported(&mut self) -> Vec<String> {
        let unexported = crate::export::unexported_branches(&self.conn).unwrap_or_default();
        let mut acquired = Vec::new();
        for b in in_id_order(&unexported) {
            if !self.holds(&b)
                && !self.import.scopes.contains_key(&b)
                && self.acquire_backed_off(&b)
            {
                acquired.push(b);
            }
        }
        acquired
    }

    /// A compaction run's acquisitions at its start (a run is a write, spec 4 §4.9.3): the
    /// branches its steps work under (`steps`, in id order; never one its subtree makes
    /// read-only), each not held attempted, backed off after a refusal as a poll's attempts
    /// are; then `main` (the project's own files) only when `runs`, asked with what is held
    /// now, says a step can run. The branches acquired now, in that order; the caller records
    /// them, then runs [`Store::lift_after_run`].
    pub(crate) fn acquire_for_run(
        &mut self,
        steps: &[String],
        runs: impl FnOnce(&Store) -> bool,
    ) -> Vec<String> {
        let mut taken = Vec::new();
        for b in in_id_order(steps) {
            if b != MAIN && self.may_take(&b) && !self.holds(&b) && self.acquire_backed_off(&b) {
                taken.push(b);
            }
        }
        if !self.holds(MAIN) && runs(self) && self.acquire_backed_off(MAIN) {
            taken.push(MAIN.to_string());
        }
        taken
    }

    /// The pass that lifts the blocks a run's acquisitions (`taken`) armed where no wait is
    /// due ([`Store::lift`]).
    pub(crate) fn lift_after_run(&mut self, taken: &[String]) -> Result<(), StoreError> {
        self.lift(taken)
    }

    /// Whether a maintenance step may work under `branch`'s lease now: not read-only by its
    /// subtree (`crate::scope`), and held, or not backed off after a refused attempt (a branch
    /// held elsewhere is attempted again after a beat, never at every poll).
    pub(crate) fn may_take(&self, branch: &str) -> bool {
        if self.import.scopes.contains_key(branch) {
            return false;
        }
        let now = self.ctl.now();
        self.holds(branch) || self.ctl.retry_at.get(branch).is_none_or(|t| now >= *t)
    }

    /// Releases each of `taken` (leases one call acquired) that is still held, as before that
    /// call, each then reading `why`; one lost meanwhile is dropped. With `keep_busy`, a branch
    /// a session binds or with rows unexported is kept (it has a holder's work of its own now).
    pub(crate) fn release_taken_by(&mut self, taken: &[String], why: &str, keep_busy: bool) {
        for b in taken {
            let Some(l) = self.export.leases.get(b) else {
                continue;
            };
            if l.quick_check().is_err() {
                self.release_lost(b);
                continue;
            }
            let a = self.ctl.activity(b);
            if keep_busy && (a.bindings() > 0 || a.unexported()) {
                continue;
            }
            if let Some(l) = self.export.leases.remove(b) {
                l.release();
            }
            // Its block goes with it; a wait it armed is kept (`LeaseCtl::waits`, D2).
            self.ctl.open_gate(b);
            self.ctl
                .set_seen(b, LeaseState::lost(LostKind::Released, why));
            self.phase.io_gen += 1;
        }
    }

    /// A poll's attempt at `branch`, none while a refusal's back-off runs (a beat: the
    /// contender's cadence, as staleness needs rounds 5 s apart), so a branch held elsewhere
    /// costs no folder I/O under the store lock at every poll. Whether it was acquired.
    fn acquire_backed_off(&mut self, branch: &str) -> bool {
        let now = self.ctl.now();
        if self.ctl.retry_at.get(branch).is_some_and(|t| now < *t) {
            return false;
        }
        match self.acquire(branch) {
            Ok(got) => got,
            Err(_) => {
                let at = now + self.ctl.params.heartbeat;
                self.ctl.retry_at.insert(branch.to_string(), at);
                false
            }
        }
    }

    /// `branch`'s lease record was missing (deleted, or not synced yet): whether its own
    /// directory still shows another server's writes (a segment of `branch` by another writer,
    /// or one above the epochs we know of it; spec 4 §4.9.3: the wait is per branch). A
    /// directory that cannot be listed counts as yes.
    fn folder_has_other_writes(&mut self, branch: &str, known: u64) -> bool {
        let own = crate::devices::own_hashes(&self.conn, &self.project_id, &self.server_id)
            .unwrap_or_default();
        let dirs = [branch.to_string()];
        let listed =
            self.import
                .scanner
                .scan_branch_dirs(self.folder.as_ref(), self.dir_cache(), &dirs);
        self.import.scanner.settle_dirs();
        match listed {
            Ok(entries) => entries.iter().any(|e| {
                matches!(e, crate::scan::Entry::Segment { seg, .. }
                    if seg.header.branch == branch
                        && (!own.contains(&seg.header.writer_id) || seg.header.epoch > known))
            }),
            Err(_) => true,
        }
    }
}
