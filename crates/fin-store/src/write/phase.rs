//! A write's folder phase (U2 stage 3 Task 10, (a′); spec 4 §4.9.7 check 1, D1): what a write
//! does in the folder before its transaction, run without the store, so a write never waits for
//! another write's folder I/O, only for database transactions.
//!
//! [`Store::write_phase`] reaches the store through a [`StoreAccess`] handle, as the phased tick
//! does (`crate::tick::phased`), and takes it only for the in-memory steps between:
//!
//! 1. under the store: the targets resolved; each branch not held begins its attempt
//!    (`Store::acquire_begin`) and is marked in flight. With nothing to acquire, the same step
//!    also finds what follows (whether D2's pass is due, each held target's fence): a write to
//!    held branches takes the store once in its phase;
//! 2. without it: each attempt's claim and record (`Attempt::run`);
//! 3. under the store: each answer put in force or noted (`Store::acquire_end`), and what follows;
//! 4. D2's pass when the ordering rule's block needs no wait: planned under the store, read
//!    without it, applied under it ([`crate::tick::phased`]'s pass; one for the set);
//! 5. without the store: each held target's write marked in flight on its activity (no idle
//!    release until the write ends), then its fence, trusting a pass up to half
//!    `super::TRUSTS_CHECK` old, so the transaction's own fence (trusting `TRUSTS_CHECK`) finds
//!    it fresh and stays in memory: the [`WriteFence`]s the write holds to its commit.
//!
//! The write then runs in [`Store::write_in_phase`]: its in-memory checks find the branches held
//! and fenced, and answer a refusal the phase met without attempting again. Nothing the phase
//! did is trusted further: a lease lost after it is caught by the in-memory check inside the
//! transaction (`LEASE_LOST`). One phase acquires a branch at a time: a second waits for the
//! first's answer (outside the store), and an acquisition under the store (a tick's, a long
//! call's write) is not attempted meanwhile.
//!
//! Not in the phase (they stay under the store, as before): a device's first namespace claim
//! (once per device and project), and a branch a write finds only inside its operation (a new
//! branch's lease, recovery's set: the write's later rounds, `super::leases`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::lease::LeaseState;
use crate::lease::activity::{Activity, WriteFence};
use crate::lease::authority::LeaseFence;
use crate::tick::{Attempt, Begin, Gate, StoreAccess, in_id_order};
use crate::{Store, StoreError};

/// How long a phase waits for another phase's acquisition of its branches before it goes on
/// without acquiring them (the write's own checks then answer).
const FLIGHT_WAIT: Duration = Duration::from_secs(30);

/// How many times a phase runs D2's pass when another pass overtook it (the block still
/// needing no wait).
const PASSES: usize = 3;

/// The phases' state in the store.
#[derive(Default)]
pub(crate) struct Phases {
    flights: Arc<Flights>,
    /// What the phase of the write running now found ([`Store::write_in_phase`]): taken by its
    /// first real write.
    pub(super) prepared: Option<Prepared>,
    /// The refusals the phase met, for that write's first round (`super::leases`).
    pub(super) refused: BTreeMap<String, LeaseState>,
    /// The branches the phase fenced, for that write's first round: one not held any more was
    /// lost after the write's fence (`LEASE_LOST`), never acquired again.
    pub(super) fenced: BTreeSet<String>,
    /// How many times an acquisition armed the ordering rule's block so far (`Store::acquired`):
    /// a write that lets go of what it took restores the block only if every arming since its
    /// start was its own ([`GateAt`]).
    pub(crate) arms: u64,
    /// The arms of the write running now ([`Store::write`]), its phase's included.
    pub(super) own: u64,
    #[cfg(any(test, feature = "test-hooks"))]
    hooks: PhaseHooks,
}

impl Phases {
    /// Whether a write's phase is acquiring `branch` now.
    pub(crate) fn flying(&self, branch: &str) -> bool {
        self.flights.lock().contains(branch)
    }
}

/// What a write's folder phase found, handed to its transaction.
pub(super) struct Prepared {
    /// Each target it could not acquire, with the answer.
    refused: BTreeMap<String, LeaseState>,
    /// The branches it acquired: let go if the write is refused.
    pub(super) taken: Vec<String>,
    /// The ordering rule's block before its acquisitions.
    pub(super) at: GateAt,
    /// Several targets (all or nothing).
    all: bool,
    /// The branches it fenced.
    fenced: BTreeSet<String>,
}

/// The ordering rule's block as a write found it at its start, and the armings since: a
/// refused write restores `gate` only while every arming since `arms` is one of its own
/// (`own`); another acquisition's (another phase's, a tick's) keeps its block (review round 1).
#[derive(Debug, Clone, Copy)]
pub(crate) struct GateAt {
    gate: Gate,
    arms: u64,
    own: u64,
}

impl GateAt {
    /// The block now, with no arming of this write yet.
    fn now(s: &Store) -> GateAt {
        GateAt {
            gate: s.ctl.gate(),
            arms: s.writes.arms,
            own: 0,
        }
    }
}

impl Store {
    /// Restores the block to `at` after a write let go of what it took (`taken`): only when
    /// none of them is held any more (round 6's rule) and no other acquisition armed the block
    /// since `at` (its wait stays, D2).
    pub(super) fn restore_gate(&mut self, taken: &[String], at: GateAt) {
        let others = self.writes.arms - at.arms - at.own;
        if self.ctl.gate() != Gate::Open && others == 0 && !taken.iter().any(|b| self.holds(b)) {
            self.ctl.set_gate(at.gate);
        }
    }
}

/// What [`Store::write_phase`] prepared: pass it to [`Store::write_in_phase`]. Its fences keep
/// the write marked in flight on its branches until it is dropped.
pub struct WritePhase {
    prepared: Prepared,
    _fences: Vec<WriteFence>,
}

/// The branches being acquired by a phase, and their waiters.
#[derive(Default)]
struct Flights {
    set: Mutex<BTreeSet<String>>,
    cv: Condvar,
}

impl Flights {
    fn lock(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.set.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Waits (without the store) until none of `branches` is in flight, at most `FLIGHT_WAIT`.
    fn wait_for(&self, branches: &[String]) {
        let until = Instant::now() + FLIGHT_WAIT;
        let mut set = self.lock();
        while branches.iter().any(|b| set.contains(b)) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            set = self
                .cv
                .wait_timeout(set, left)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }
}

/// A phase's branches in flight; dropping it (also on a panic) ends the flight.
struct Flight {
    flights: Arc<Flights>,
    branches: Vec<String>,
}

impl Drop for Flight {
    fn drop(&mut self) {
        let mut set = self.flights.lock();
        for b in &self.branches {
            set.remove(b);
        }
        drop(set);
        self.flights.cv.notify_all();
    }
}

/// Where a test hook holds a write's folder phase ([`Store::on_next_write_phase_for_test`]):
/// each runs without the store.
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseStep {
    /// Before the attempts' folder I/O (a phase that acquires).
    Acquire,
    /// Inside D2's pass: after its plan, before its read (a phase that runs one).
    Pass,
    /// Before the full fences (a phase with a held target).
    Fence,
}

type Hook = Option<Box<dyn FnOnce() + Send>>;

#[cfg(any(test, feature = "test-hooks"))]
#[derive(Default)]
struct PhaseHooks {
    acquire: Hook,
    pass: Hook,
    fence: Hook,
}

/// Step 1's answer.
enum Begun {
    /// Another phase is acquiring some of these: wait for it, then begin again.
    Wait(Arc<Flights>, Vec<String>),
    Go(Box<Go>),
}

struct Go {
    want: Vec<String>,
    at: GateAt,
    attempts: Vec<(String, Attempt)>,
    /// Acquired in step 1 already (a test lease).
    taken: Vec<String>,
    refused: BTreeMap<String, LeaseState>,
    flight: Flight,
    hook: Hook,
    /// When there is nothing to acquire: what follows, found in the same step.
    after: Option<After>,
}

/// What follows the acquisitions, found under the store in their last step: whether D2's pass
/// is due, and each held target's fence (with its activity, to mark the write in flight).
struct After {
    pass: bool,
    fences: Vec<(String, Arc<dyn LeaseFence>, Option<Activity>)>,
    hook: Hook,
}

/// Steps 2–3's answer: the branches acquired, those refused, what follows, and how many times
/// these acquisitions armed the block ([`GateAt`]).
struct Acquired {
    taken: Vec<String>,
    refused: BTreeMap<String, LeaseState>,
    after: After,
    own: u64,
}

/// Steps 2–3: the attempts' folder I/O without the store, then their answers under it (and
/// what follows, [`After`]). `None` when the store went (each lease acquired is let go).
fn acquire<A: StoreAccess>(
    access: &mut A,
    hook: Hook,
    attempts: Vec<(String, Attempt)>,
    mut refused: BTreeMap<String, LeaseState>,
    want: &[String],
    all: bool,
) -> Option<Acquired> {
    if let Some(h) = hook {
        h();
    }
    let tried: Vec<_> = attempts
        .into_iter()
        .map(|(b, mut t)| {
            let r = t.run();
            (b, t, r)
        })
        .collect();
    let mut tried = Some(tried);
    let answered = access.with(|s| {
        let before = s.writes.arms;
        let mut taken = Vec::new();
        for (b, t, r) in tried.take().into_iter().flatten() {
            match s.acquire_end(&b, t, r) {
                Ok(true) => taken.push(b),
                Ok(false) => {}
                Err(state) => {
                    refused.insert(b, state);
                }
            }
        }
        let own = s.writes.arms - before;
        let after = s.phase_after(want, all && !refused.is_empty());
        Acquired {
            taken,
            refused,
            after,
            own,
        }
    });
    if answered.is_none() {
        for (_, _, r) in tried.into_iter().flatten() {
            if let Ok(lease) = r {
                lease.release();
            }
        }
    }
    answered
}

impl Store {
    /// [`After`] for `want`, under the store. `set_refused`: the write is refused whole (no pass).
    fn phase_after(&mut self, want: &[String], set_refused: bool) -> After {
        let fences = want
            .iter()
            .filter_map(|b| {
                let l = self.export.leases.real(b)?;
                Some((b.clone(), l.fence(), l.activity()))
            })
            .collect();
        let hook = if want.iter().any(|b| self.holds(b)) {
            self.phase_hook(PhaseHookAt::Fence)
        } else {
            None
        };
        After {
            pass: !set_refused && self.ctl.gate_needs_no_wait(),
            fences,
            hook,
        }
    }

    /// A write's folder phase for the branches `targets` names (module docs), through `access`:
    /// `None` when the store went (closed, taken by a long call), and any lease it acquired then
    /// is let go. Its answers (acquired, refused) are the write's: pass the result to
    /// [`Store::write_in_phase`]. An error is the error of D2's pass.
    pub fn write_phase<A: StoreAccess>(
        access: &mut A,
        targets: &[&str],
    ) -> Result<Option<WritePhase>, StoreError> {
        let mut waits = 0;
        let go = loop {
            let Some(begun) = access.with(|s| s.phase_begin(targets, waits >= 2)) else {
                return Ok(None);
            };
            match begun {
                Begun::Go(go) => break *go,
                Begun::Wait(flights, branches) => {
                    flights.wait_for(&branches);
                    waits += 1;
                }
            }
        };
        let Go {
            want,
            mut at,
            attempts,
            taken: mut taken_now,
            refused,
            flight,
            hook,
            after,
        } = go;
        let all = want.len() > 1;
        let (taken, refused, after) = match after {
            // Nothing to acquire: step 1 also said what follows (one engine step in all).
            Some(after) => {
                drop(flight);
                (std::mem::take(&mut taken_now), refused, after)
            }
            None => {
                let Some(mut a) = acquire(access, hook, attempts, refused, &want, all) else {
                    // The store went: `acquire` let go of the leases it had in hand.
                    return Ok(None);
                };
                drop(flight);
                at.own += a.own;
                taken_now.append(&mut a.taken);
                (taken_now, a.refused, a.after)
            }
        };
        let mut prepared = Prepared {
            refused,
            taken,
            at,
            all,
            fenced: BTreeSet::new(),
        };
        if all && !prepared.refused.is_empty() {
            // A refused set is refused whole by its write: no pass, no fence for it.
            return Ok(Some(WritePhase {
                prepared,
                _fences: Vec::new(),
            }));
        }
        if after.pass {
            d2_pass(access)?;
        }
        let fences = fence(after);
        prepared.fenced = fences.iter().map(|(b, _)| b.clone()).collect();
        Ok(Some(WritePhase {
            prepared,
            _fences: fences.into_iter().map(|(_, f)| f).collect(),
        }))
    }

    /// Runs `f` (the write, typically one [`Store::commit`] or history call) with what `phase`
    /// prepared: the first real write in it starts from the phase's acquisitions and refusals.
    /// A phase whose write did not run (or ran only as a plan) lets go of what a refused set
    /// acquired, as the write would have. The write stays marked in flight until `f` returns.
    pub fn write_in_phase<R>(&mut self, phase: WritePhase, f: impl FnOnce(&mut Store) -> R) -> R {
        let WritePhase { prepared, _fences } = phase;
        self.writes.prepared = Some(prepared);
        let out = f(self);
        if let Some(p) = self.writes.prepared.take()
            && p.all
            && !p.refused.is_empty()
        {
            self.release_taken(&p.taken, p.at);
        }
        self.writes.refused.clear();
        self.writes.fenced.clear();
        out
    }

    /// The phase's start for [`Store::write`]: the block and the acquisitions a phase already
    /// made (its refusals go to the first round), else the block now and none. The write's own
    /// armings are counted from there (`Phases::own`).
    pub(super) fn take_prepared(&mut self, dry_run: bool) -> (GateAt, Vec<String>) {
        let (at, taken) = match self.writes.prepared.take().filter(|_| !dry_run) {
            Some(p) => {
                self.writes.refused = p.refused;
                self.writes.fenced = p.fenced;
                (p.at, p.taken)
            }
            None => {
                self.writes.refused.clear();
                self.writes.fenced.clear();
                (GateAt::now(self), Vec::new())
            }
        };
        self.writes.own = at.own;
        (at, taken)
    }

    /// `at` with the armings the write running now made since ([`Store::take_prepared`]).
    pub(super) fn with_own(&self, at: GateAt) -> GateAt {
        GateAt {
            own: self.writes.own,
            ..at
        }
    }

    /// Step 1 (module docs), under the store. `force`: begin even while another phase acquires
    /// a target (after waiting for it twice): those are left to the write's own checks.
    fn phase_begin(&mut self, targets: &[&str], force: bool) -> Begun {
        let want = in_id_order(&self.resolve_targets(targets));
        let flights = self.writes.flights.clone();
        let mut flight = Flight {
            flights: flights.clone(),
            branches: Vec::new(),
        };
        let mut go = Go {
            want: want.clone(),
            at: GateAt::now(self),
            attempts: Vec::new(),
            taken: Vec::new(),
            refused: BTreeMap::new(),
            flight: Flight {
                flights: flights.clone(),
                branches: Vec::new(),
            },
            hook: None,
            after: None,
        };
        // A write that is refused before its leases needs no folder phase.
        if self.shared_refusal().is_some() || self.project_read_only().is_some() {
            go.after = Some(After {
                pass: false,
                fences: Vec::new(),
                hook: None,
            });
            return Begun::Go(Box::new(go));
        }
        let mut set = flights.lock();
        let flying: Vec<String> = want.iter().filter(|b| set.contains(*b)).cloned().collect();
        if !flying.is_empty() && !force {
            drop(set);
            return Begun::Wait(flights.clone(), flying);
        }
        for b in want.iter().filter(|b| !flying.contains(b)) {
            match self.acquire_begin(b, None) {
                Ok(Begin::Held) => {}
                Ok(Begin::Taken) => go.taken.push(b.clone()),
                Ok(Begin::Try(t)) => {
                    set.insert(b.clone());
                    flight.branches.push(b.clone());
                    go.attempts.push((b.clone(), t));
                }
                Err(state) => {
                    go.refused.insert(b.clone(), state);
                }
            }
        }
        drop(set);
        go.flight = flight;
        if go.attempts.is_empty() {
            let all = want.len() > 1;
            go.after = Some(self.phase_after(&want, all && !go.refused.is_empty()));
        } else {
            go.hook = self.phase_hook(PhaseHookAt::Acquire);
        }
        Begun::Go(Box::new(go))
    }

    #[cfg(any(test, feature = "test-hooks"))]
    fn phase_hook(&mut self, at: PhaseHookAt) -> Hook {
        let h = &mut self.writes.hooks;
        match at {
            PhaseHookAt::Acquire => h.acquire.take(),
            PhaseHookAt::Pass => h.pass.take(),
            PhaseHookAt::Fence => h.fence.take(),
        }
    }

    #[cfg(not(any(test, feature = "test-hooks")))]
    fn phase_hook(&mut self, _at: PhaseHookAt) -> Hook {
        None
    }

    /// Test hook: the next write's folder phase runs `f` at `step`, without the store.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn on_next_write_phase_for_test(
        &mut self,
        step: PhaseStep,
        f: impl FnOnce() + Send + 'static,
    ) {
        let h = &mut self.writes.hooks;
        let slot = match step {
            PhaseStep::Acquire => &mut h.acquire,
            PhaseStep::Pass => &mut h.pass,
            PhaseStep::Fence => &mut h.fence,
        };
        *slot = Some(Box::new(f));
    }
}

/// Which hook a step takes (the test hooks' steps, also without them).
#[derive(Clone, Copy)]
enum PhaseHookAt {
    Acquire,
    Pass,
    Fence,
}

/// Step 4: D2's pass while the ordering rule's block needs no wait (an acquisition armed it:
/// this phase's or one whose pass has not run yet), through `access`. A pass another one
/// overtook runs again while the block still needs it.
fn d2_pass<A: StoreAccess>(access: &mut A) -> Result<(), StoreError> {
    for _ in 0..PASSES {
        let Some(needed) = access.with(|s| {
            s.ctl
                .gate_needs_no_wait()
                .then(|| s.phase_hook(PhaseHookAt::Pass))
        }) else {
            return Ok(());
        };
        let Some(hook) = needed else {
            return Ok(());
        };
        let between = move || {
            if let Some(h) = hook {
                h();
            }
        };
        match crate::tick::pass_with(access, between)? {
            // Applied, or the store went.
            Some(Some(_)) | None => return Ok(()),
            Some(None) => {}
        }
    }
    Ok(())
}

/// Step 5, without the store: each held target's write marked in flight on its activity, then
/// its fence (a pass up to half the write's window old is trusted, so the write's own fence
/// under the store finds it fresh): the [`WriteFence`]s the write holds to its commit, as
/// `HeldLease::fence_write` makes them. A loss a fence finds is noted on the lease itself:
/// the write's checks read it in memory.
fn fence(after: After) -> Vec<(String, WriteFence)> {
    if let Some(h) = after.hook {
        h();
    }
    after
        .fences
        .into_iter()
        .filter_map(|(b, f, activity)| {
            let in_flight = activity.map(|a| a.writing());
            let epoch = f.check_recent(super::TRUSTS_CHECK / 2).ok()?;
            Some((b, WriteFence::new(epoch, in_flight)))
        })
        .collect()
}
