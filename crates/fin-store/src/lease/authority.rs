//! The lease seam (arch D55, #326; plan `docs/superpowers/plans/2026-11-23-arch-store-seam.md`
//! Task 6): who may write a project's folder, and the fence every write is checked against.
//!
//! - [`LeaseAuthority`] hands out a [`LeaseContender`] per scope and lets a caller
//!   [`observe`](LeaseAuthority::observe) whether a lease was ever taken, without contending.
//! - A [`LeaseContender`] keeps its evidence of staleness between attempts (as
//!   [`Contender`] does) and gives a [`HeldLease`] on success.
//! - A [`HeldLease`] is owned by one store: dropping it lets the lease go without releasing it
//!   (others wait out its staleness, as after a crash); [`HeldLease::release`] consumes it and
//!   marks it released. [`HeldLease::fence`] is the handle a tick's folder I/O takes without the
//!   store: it refuses once the owner is gone ([`LeaseFence`]).
//!
//! [`FolderLeaseAuthority`] is the only implementation that ships: lease v3 on the lease's own
//! files in `.finisher/` (the module docs of [`super`]), untouched by the seam. Its contender
//! wraps [`Contender`], its held lease is [`Lease`] and its fence [`FolderLeaseFence`]. The lease
//! files are the local authority's own: they do not go through `SegmentStore`.
//!
//! What stage 3 (#216, sub-project 4 §4.9.3) adds, recorded so it does not re-cut the trait:
//! [`LeaseScope::Branch`] (built, Task 2: [`super::branch`], on `.finisher/leases/`; the
//! authority needs the project id, [`FolderLeaseAuthority::for_project`], to name this server
//! by its device hash); the beat and its table per project (built, Task 3:
//! [`super::scheduler`]; the authority keeps the table it joined, and `beat.lock` with it, for
//! its life, [`FolderLeaseAuthority::with_beat_lock`]; the restart shortcut at open,
//! [`FolderLeaseAuthority::restart`]); the shared fence pass over a set of held leases (built,
//! Task 4: [`LeaseAuthority::fence_pass`], run and stored by the table, which a branch lease's
//! [`HeldLease::check_recent`] trusts for §3.5's 1 s); idle release as a [`HeldLease`] policy
//! inside the local authority.
//!
//! **Invariant stage 3 must keep (#57 review F3): one live writer per server id.** A claim
//! holds only its claimant's server id, and `claim::claim_next_with` adopts a claim whose
//! `create_new` reported a transient error when the name holds our id (the create landed; the
//! reply was lost), but only while the acquisition holds the server-data lock on local server
//! data (`ServerLock::shortcut`). That is sound only while no other live acquirer writes our
//! id: another process of this server data is kept out by that lock, and a twin server (a
//! cloned server data sharing the id) is refused `SERVER_ID_SHARED` once its first write
//! reads back the other's nonce. Until then, a twin that retries the same claim after a
//! transient error could adopt its twin's claim. The claim format is not extended with a
//! per-attempt nonce because older readers take the whole file as the owner's id (`owner`);
//! so `relayFor` (a holder acting for another server) must never claim under the other
//! server's id, and anything that lets two processes acquire under one id must add that
//! nonce first.

use std::any::Any;
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fin_core::CoreError;

use super::branch::{self, BranchContender, Keep};
use super::clock::lock;
pub use super::handle::FolderLeaseFence;
use super::refusal::refused;
use super::{
    BeatLock, Contender, Lease, LeaseLost, LeaseState, Params, Previous, ServerLock, names,
};

/// What a lease covers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LeaseScope {
    /// The whole project: one writer (`lease.json`; the store's until stage 3's switch).
    Project,
    /// One branch, by id (spec 4 §4.9.3: `leases/<branch>.json`).
    Branch(String),
}

/// Who contends: this server's id and the description recorded for others to read
/// (`describe_holder`).
///
/// Non-exhaustive: stage 3 adds `relayFor` (a holder acting for another server), so build one
/// with [`Holder::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Holder {
    pub server_id: String,
    pub description: String,
}

impl Holder {
    pub fn new(server_id: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            server_id: server_id.into(),
            description: description.into(),
        }
    }
}

/// What [`LeaseAuthority::observe`] saw. Nothing was written or claimed to see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Observed {
    /// A lease record exists for the scope (taken at least once).
    pub record_present: bool,
}

/// One held lease's verdict in a [`FencePass`] (spec 4 §3.5 "Heartbeat and fencing").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FenceVerdict {
    /// The record still names this lease and no young claim above its epoch exists.
    Held,
    /// Evidence that another server writes the branch: the lease is lost, alone.
    Lost(String),
    /// The pass could not tell for this lease (a failed or torn read, a listing error): no
    /// evidence, only a failed pass. A fence refuses its write (`transient`); the lease stands.
    Unsure(String),
}

/// One shared fence pass over a set of held leases ([`LeaseAuthority::fence_pass`]): one
/// listing and one read of each held record, a verdict per lease.
#[derive(Debug, Clone, Default)]
pub struct FencePass {
    pub verdicts: Vec<(LeaseScope, u64, FenceVerdict)>,
    /// The listing's server time, if known.
    pub server_ms: Option<i64>,
    /// The listing failed (status `LEASE_CHECK`): every verdict is [`FenceVerdict::Unsure`].
    pub check_error: Option<String>,
}

impl FencePass {
    /// The verdict on `(scope, epoch)`, if the pass covered it.
    pub fn verdict(&self, scope: &LeaseScope, epoch: u64) -> Option<&FenceVerdict> {
        self.verdicts
            .iter()
            .find(|(s, e, _)| s == scope && *e == epoch)
            .map(|(_, _, v)| v)
    }
}

/// Who may write a project's folder (module docs).
pub trait LeaseAuthority: Send + Sync + Debug {
    /// A contender for `scope` on behalf of `who`. Keep it across attempts while not holding:
    /// staleness needs observations over time.
    fn contender(&self, scope: &LeaseScope, who: &Holder) -> Box<dyn LeaseContender>;

    /// Whether a lease record exists for `scope`, without contending (no write, no claim):
    /// for a creator that waits for another creator's lease.
    fn observe(&self, scope: &LeaseScope) -> Observed;

    /// The shared fence pass (spec 4 §4.9.3 "The holder", step 2) over leases this server holds,
    /// by scope and epoch: one uncached listing and one uncached read of each record. A lease
    /// with evidence against it is lost on its own; the others are unaffected. Its held leases'
    /// fences trust the pass for §3.5's 1 s ([`HeldLease::check_recent`]).
    fn fence_pass(&self, held: &[(LeaseScope, u64)]) -> FencePass;
}

/// One server's attempts at a lease ([`Contender`]). `floor` gives the highest epoch the
/// project's data already uses (its segments); it is asked right before each claim, so data
/// written between attempts raises the next epoch. An error refuses that claim
/// (`LeaseState::Lost`; a takeover's `LEASE_TAKEOVER_REFUSED` `UNAVAILABLE`): a floor that may be
/// too low is never claimed above (plan Task 7, 7.2).
pub trait LeaseContender: Send {
    /// One attempt ([`Contender::try_acquire`]).
    fn try_acquire(
        &mut self,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, LeaseState>;

    /// `fin project takeover [--confirm]` ([`Contender::takeover`]).
    fn takeover(
        &mut self,
        confirm: bool,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, CoreError>;
}

/// A held lease, owned by one store (module docs).
pub trait HeldLease: Send + Sync + Debug {
    fn epoch(&self) -> u64;

    /// The full fence ([`Lease::check`]): may do I/O; never under a database lock.
    fn check(&self) -> Result<u64, LeaseLost>;

    /// The in-memory part of the fence ([`Lease::quick_check`]).
    fn quick_check(&self) -> Result<u64, LeaseLost>;

    /// [`Lease::check_recent`]: a full check up to `max_age` old is trusted (commits only).
    fn check_recent(&self, max_age: Duration) -> Result<u64, LeaseLost>;

    /// `Held` or `Lost`, without I/O ([`Lease::state`]).
    fn state(&self) -> LeaseState;

    /// What this acquisition replaced ([`Previous`]).
    fn previous(&self) -> &Previous;

    /// Lets the lease go and marks it released, so others take it at once
    /// ([`Lease::release`]): whether it was marked.
    ///
    /// A release whose write fails is not final: the authority keeps it and retries it, and the
    /// lease reads as held until the write lands (sub-project 4 spec §4.9.3, "Idle release"). The
    /// folder authority does not do that yet: it returns `false`, the lease is gone either way and
    /// others wait out its staleness (the store-side caller's contract today, `export::close`).
    /// Stage 3 (#216) moves the retry into the authority, which then owns it: the caller
    /// releases once and never re-sends.
    fn release(self: Box<Self>) -> bool;

    /// The fence for I/O run without the owner ([`LeaseFence`]).
    fn fence(&self) -> Arc<dyn LeaseFence>;

    /// The concrete lease, for what only one implementation has (the local [`Lease`]'s
    /// heartbeat counters and test hooks, `Store::lease`).
    fn as_any(&self) -> &dyn Any;
}

/// A held lease's fence, usable without its owner. Once the owner is dropped or released,
/// both checks refuse, also a check that was running when it went.
pub trait LeaseFence: Send + Sync {
    fn check(&self) -> Result<u64, LeaseLost>;
    fn quick_check(&self) -> Result<u64, LeaseLost>;
    /// Whether `lease` is the lease this fence was taken from.
    fn is(&self, lease: &dyn HeldLease) -> bool;
}

/// Lease v3 on the lease's own files in `dot` (`.finisher/`): the local authority.
#[derive(Debug, Clone)]
pub struct FolderLeaseAuthority {
    dot: PathBuf,
    params: Params,
    /// The server-data lock every acquisition takes ([`ServerLock`]).
    lock: Option<ServerLock>,
    /// The project's id: a branch's lease files name this server by its device hash in it.
    project_id: Option<String>,
    /// `beat.lock`, taken by every branch attempt ([`BeatLock`]).
    beat_lock: Option<BeatLock>,
    /// The process run branch leases are taken as (`None`: [`branch::process_run`]).
    run: Option<String>,
    /// The table this authority's branch attempts joined, kept while it lives (shared by
    /// clones).
    table: Keep,
}

impl FolderLeaseAuthority {
    pub fn new(dot: &Path, params: Params, lock: Option<ServerLock>) -> FolderLeaseAuthority {
        FolderLeaseAuthority {
            dot: dot.to_path_buf(),
            params,
            lock,
            project_id: None,
            beat_lock: None,
            run: None,
            table: Keep::default(),
        }
    }

    /// The same, with `beat.lock` for its branch leases (the beat's one writer per server data,
    /// and the restart shortcut where the lock allows it).
    pub fn with_beat_lock(mut self, lock: BeatLock) -> FolderLeaseAuthority {
        self.beat_lock = Some(lock);
        self
    }

    /// The same, taking branch leases as process run `run` (a test standing in for another
    /// process, or a harness): a server-id-shaped ULID.
    pub fn with_run(mut self, run: &str) -> FolderLeaseAuthority {
        self.run = Some(run.to_string());
        self
    }

    fn run(&self) -> &str {
        self.run.as_deref().unwrap_or_else(|| branch::process_run())
    }

    /// The restart shortcut at open, per branch (spec 4 §4.9.3; `branch::restart`): every
    /// record naming `who` under another run is attempted once; with the shortcut it is
    /// re-taken at a fresh epoch, then kept when `unexported(branch)` and released otherwise.
    /// The leases kept, by branch. Call it only with the identity's id the renewal left (the
    /// order [`BeatLock::after_renewal`] carries).
    pub fn restart(
        &self,
        who: &Holder,
        unexported: &mut dyn FnMut(&str) -> bool,
    ) -> Vec<(String, Box<dyn HeldLease>)> {
        let Some(project_id) = &self.project_id else {
            return Vec::new();
        };
        let r = branch::Restart {
            dot: &self.dot,
            project_id,
            server_id: &who.server_id,
            run: self.run(),
            params: &self.params,
            lock: self.beat_lock.as_ref(),
            keep: Some(self.table.clone()),
        };
        branch::restart(&r, unexported)
            .into_iter()
            .map(|(b, l)| (b, Box::new(l) as Box<dyn HeldLease>))
            .collect()
    }

    /// The same, for project `project_id`: needed by [`LeaseScope::Branch`] (without it a
    /// branch's contender refuses every attempt, writing nothing).
    pub fn for_project(mut self, project_id: &str) -> FolderLeaseAuthority {
        self.project_id = Some(project_id.to_string());
        self
    }
}

impl LeaseAuthority for FolderLeaseAuthority {
    fn contender(&self, scope: &LeaseScope, who: &Holder) -> Box<dyn LeaseContender> {
        if let LeaseScope::Branch(b) = scope {
            return match &self.project_id {
                Some(p) if names::is_branch_id(b) => {
                    let c =
                        BranchContender::new(&self.dot, p, b, &who.server_id, self.params.clone())
                            .with_run(self.run())
                            .keeping_table(self.table.clone());
                    Box::new(match &self.beat_lock {
                        Some(l) => c.with_beat_lock(l.clone()),
                        None => c,
                    })
                }
                Some(_) => Box::new(Refusing(format!("{b:?} is not a branch id"))),
                None => Box::new(Refusing(
                    "the lease authority has no project id to name this server by".to_string(),
                )),
            };
        }
        let c = Contender::new(
            &self.dot,
            &who.server_id,
            &who.description,
            self.params.clone(),
        );
        Box::new(match &self.lock {
            Some(l) => c.with_server_lock(l.clone()),
            None => c,
        })
    }

    fn observe(&self, scope: &LeaseScope) -> Observed {
        match scope {
            LeaseScope::Project => Observed {
                record_present: self.dot.join(super::record::FILE).exists(),
            },
            LeaseScope::Branch(b) => Observed {
                record_present: names::is_branch_id(b)
                    && self
                        .dot
                        .join(names::LEASES_DIR)
                        .join(names::branch_record(b))
                        .exists(),
            },
        }
    }

    /// The table this authority's branch leases are entries of runs the pass and stores it;
    /// a lease it does not hold is lost, the project lease is not covered (its own fence).
    fn fence_pass(&self, held: &[(LeaseScope, u64)]) -> FencePass {
        let table = lock(&self.table).clone();
        let branches: Vec<(String, u64)> = held
            .iter()
            .filter_map(|(s, e)| match s {
                LeaseScope::Branch(b) => Some((b.clone(), *e)),
                LeaseScope::Project => None,
            })
            .collect();
        let mut pass = match &table {
            Some(t) if !branches.is_empty() => t.pass(Some(&branches)),
            _ => FencePass::default(),
        };
        let not = |s: &LeaseScope| match s {
            LeaseScope::Project => FenceVerdict::Unsure(
                "the project lease is not in the shared pass (its own fence)".to_string(),
            ),
            LeaseScope::Branch(_) => {
                FenceVerdict::Lost("this server holds no lease of the branch here".to_string())
            }
        };
        for (s, e) in held {
            if pass.verdict(s, *e).is_none() {
                pass.verdicts.push((s.clone(), *e, not(s)));
            }
        }
        pass
    }
}

impl LeaseContender for BranchContender {
    fn try_acquire(
        &mut self,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, LeaseState> {
        self.try_acquire_with(floor)
            .map(|l| Box::new(l) as Box<dyn HeldLease>)
    }

    fn takeover(
        &mut self,
        confirm: bool,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, CoreError> {
        self.takeover_with(confirm, floor)
            .map(|l| Box::new(l) as Box<dyn HeldLease>)
    }
}

/// A contender that can never acquire (a scope the authority cannot serve): `Lost`, and a
/// takeover `UNAVAILABLE`, writing nothing.
struct Refusing(String);

impl LeaseContender for Refusing {
    fn try_acquire(
        &mut self,
        _floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, LeaseState> {
        Err(LeaseState::Lost {
            reason: self.0.clone(),
        })
    }

    fn takeover(
        &mut self,
        _confirm: bool,
        _floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, CoreError> {
        Err(refused("UNAVAILABLE", &self.0, None))
    }
}

impl LeaseContender for Contender {
    fn try_acquire(
        &mut self,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, LeaseState> {
        self.try_acquire_with(floor)
            .map(|l| Box::new(l) as Box<dyn HeldLease>)
    }

    fn takeover(
        &mut self,
        confirm: bool,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, CoreError> {
        self.takeover_with(confirm, floor)
            .map(|l| Box::new(l) as Box<dyn HeldLease>)
    }
}

impl HeldLease for Lease {
    fn epoch(&self) -> u64 {
        Lease::epoch(self)
    }

    fn check(&self) -> Result<u64, LeaseLost> {
        Lease::check(self)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        Lease::quick_check(self)
    }

    fn check_recent(&self, max_age: Duration) -> Result<u64, LeaseLost> {
        Lease::check_recent(self, max_age)
    }

    fn state(&self) -> LeaseState {
        Lease::state(self)
    }

    fn previous(&self) -> &Previous {
        Lease::previous(self)
    }

    fn release(self: Box<Self>) -> bool {
        Lease::release(*self)
    }

    fn fence(&self) -> Arc<dyn LeaseFence> {
        Arc::new(self.folder_fence())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Test hook: a lease at `epoch`, held or lost, with no I/O and no heartbeat
/// (`Store::set_test_lease`, and authority doubles in tests).
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Debug, Clone, Default)]
pub struct FixedLease {
    epoch: u64,
    held: bool,
    previous: Previous,
}

#[cfg(any(test, feature = "test-hooks"))]
impl FixedLease {
    pub fn new(epoch: u64, held: bool) -> FixedLease {
        FixedLease {
            epoch,
            held,
            previous: Previous::default(),
        }
    }

    fn lost() -> LeaseLost {
        LeaseLost {
            transient: false,
            reason: "the test lease is lost".to_string(),
        }
    }

    fn checked(epoch: u64, held: bool) -> Result<u64, LeaseLost> {
        if held { Ok(epoch) } else { Err(Self::lost()) }
    }
}

#[cfg(any(test, feature = "test-hooks"))]
impl HeldLease for FixedLease {
    fn epoch(&self) -> u64 {
        self.epoch
    }

    fn check(&self) -> Result<u64, LeaseLost> {
        Self::checked(self.epoch, self.held)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        self.check()
    }

    fn check_recent(&self, _max_age: Duration) -> Result<u64, LeaseLost> {
        self.check()
    }

    fn state(&self) -> LeaseState {
        match self.check() {
            Ok(epoch) => LeaseState::Held { epoch },
            Err(l) => LeaseState::Lost { reason: l.reason },
        }
    }

    fn previous(&self) -> &Previous {
        &self.previous
    }

    /// Nothing to mark: as dropping it.
    fn release(self: Box<Self>) -> bool {
        false
    }

    fn fence(&self) -> Arc<dyn LeaseFence> {
        Arc::new(FixedFence {
            epoch: self.epoch,
            held: self.held,
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A [`FixedLease`]'s fence: its values, copied (the fence of a test lease matches any test
/// lease with the same values).
#[cfg(any(test, feature = "test-hooks"))]
struct FixedFence {
    epoch: u64,
    held: bool,
}

#[cfg(any(test, feature = "test-hooks"))]
impl LeaseFence for FixedFence {
    fn check(&self) -> Result<u64, LeaseLost> {
        FixedLease::checked(self.epoch, self.held)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        self.check()
    }

    fn is(&self, lease: &dyn HeldLease) -> bool {
        lease
            .as_any()
            .downcast_ref::<FixedLease>()
            .is_some_and(|l| l.epoch == self.epoch && l.held == self.held)
    }
}

#[cfg(test)]
#[path = "authority_tests.rs"]
mod tests;
