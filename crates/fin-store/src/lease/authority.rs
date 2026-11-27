//! The lease seam (arch D55, #326; plan `docs/superpowers/plans/2026-11-23-arch-store-seam.md`
//! Task 6): who may write a project's folder, and the fence every write is checked against.
//!
//! - [`LeaseAuthority`] hands out a [`LeaseContender`] per scope and lets a caller
//!   [`observe`](LeaseAuthority::observe) whether a lease was ever taken, without contending.
//! - A [`LeaseContender`] keeps its evidence of staleness between attempts and gives a
//!   [`HeldLease`] on success.
//! - A [`HeldLease`] is owned by one store: dropping it lets the lease go (a branch lease's
//!   table releases it once no fence of it remains, unless the branch has rows unexported);
//!   [`HeldLease::release`] consumes it and marks it released. [`HeldLease::fence`] is the
//!   handle a tick's folder I/O takes without the store: it refuses once the owner is gone
//!   ([`LeaseFence`]).
//!
//! [`FolderLeaseAuthority`] is the only implementation that ships: branch leases on the lease's
//! own files in `.finisher/leases/` ([`super::branch`]), untouched by the seam. The store takes
//! `main`'s branch lease ([`LeaseScope::Branch`], U2 stage 3 Task 5a). The project scope
//! (`lease.json`, the lease before stage 3) is only observed now ([`LeaseAuthority::observe`]:
//! a creator of an older build); a contender for it refuses. The lease files are the local
//! authority's own: they do not go through `SegmentStore`.
//!
//! What stage 3 (#216, sub-project 4 §4.9.3) adds, recorded so it does not re-cut the trait:
//! [`LeaseScope::Branch`] (built, Task 2: [`super::branch`], on `.finisher/leases/`; the
//! authority needs the project id, [`FolderLeaseAuthority::for_project`], to name this server
//! by its device hash); the beat and its table per project (built, Task 3:
//! [`super::scheduler`]; the authority keeps the table it joined, and `beat.lock` with it, for
//! its life, [`FolderLeaseAuthority::with_beat_lock`]; the restart shortcut at open,
//! [`FolderLeaseAuthority::restart`]); the shared fence pass over a set of held leases (built,
//! Task 4: [`LeaseAuthority::fence_pass`], run and stored by the table, which a branch lease's
//! [`HeldLease::check_recent`] trusts for §3.5's 1 s); idle release inside the local authority
//! (built, Task 5: the table's step 5 reads the store's [`Activity`], handed over by
//! [`HeldLease::set_activity`], in memory) and the release retry.
//!
//! **Invariant (#57 review F3): one live writer per server id.** A claim holds only its
//! claimant's device hash, and a branch claim found taken is never adopted, even one naming us
//! (a create that landed with a lost reply is backed off from and goes stale). The claim format
//! is not extended with a per-attempt nonce because older readers take the whole file as the
//! owner's id (`owner`); so `relayFor` (a holder acting for another device,
//! [`Holder::relaying`]) must never claim under the other device's id, and anything that adopts
//! a claim naming us must add that nonce first.

use std::any::Any;
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fin_core::CoreError;

use super::activity::{Activity, WriteFence};
use super::branch::{self, BranchContender, Keep};
use super::clock::lock;
#[cfg(any(test, feature = "test-hooks"))]
pub use super::fixed::FixedLease;
use super::refusal::refused;
use super::{BeatLock, LeaseLost, LeaseState, Params, Previous, names};

/// What a lease covers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LeaseScope {
    /// The whole project: one writer (`lease.json`). The store took it until U2 stage 3's
    /// switch (Task 5a: it takes `Branch("main")`); only observed now (a creator of an older
    /// build, `OLD_LAYOUT` folders): a contender for it refuses.
    Project,
    /// One branch, by id (spec 4 §4.9.3: `leases/<branch>.json`).
    Branch(String),
}

/// Who contends: this server's id (a branch lease's files name it by its device hash).
///
/// Non-exhaustive (fields join it without breaking callers): build one with [`Holder::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Holder {
    pub server_id: String,
    /// The branch's activity signal ([`Holder::with_activity`]).
    pub activity: Option<Activity>,
    /// The project contended for ([`Holder::in_project`]).
    pub project_id: Option<String>,
    /// The device this server holds the lease for as a relay ([`Holder::relaying`]).
    pub relay_for: Option<String>,
}

impl Holder {
    pub fn new(server_id: impl Into<String>) -> Self {
        Self {
            server_id: server_id.into(),
            activity: None,
            project_id: None,
            relay_for: None,
        }
    }

    /// The same, holding the lease as a relay for `device` (spec 4 §4.9.4 "The receiving
    /// server"): the branch's effective appender, a device hash not claimed in this folder's
    /// `devices/`. A branch lease's record names it (`relayFor`); its claims and its record's
    /// `serverId` and `holder` stay this server's own hash (module docs: a relay never claims
    /// under the other device's id). The lease fences writers in this folder as any other; it
    /// gives no authority to append (`REMOTE_OWNER` still refuses local writes). A `device`
    /// that is not a device hash makes the contender refuse every attempt, writing nothing.
    pub fn relaying(mut self, device: &str) -> Self {
        self.relay_for = Some(device.to_string());
        self
    }

    /// The same, in project `project_id`: a branch lease names this server by its device hash
    /// in it, so an authority built without the project's id
    /// ([`FolderLeaseAuthority::for_project`]) takes it from here (the store always sets it).
    pub fn in_project(mut self, project_id: &str) -> Self {
        self.project_id = Some(project_id.to_string());
        self
    }

    /// The same, handing a branch lease it takes `activity` at its acquisition (the store's
    /// per-branch signal, [`Activity`]), so its idle window reads the branch from the start.
    /// Without one a branch lease starts on a fresh activity (idle from its acquisition) until
    /// [`HeldLease::set_activity`]. A lease with no idle release ignores it.
    pub fn with_activity(mut self, activity: &Activity) -> Self {
        self.activity = Some(activity.clone());
        self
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

/// What a scope's record says of its holder ([`LeaseAuthority::holder`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordHolder {
    /// Held by `holder` (a device hash, as the record names it) at `epoch`.
    Held { holder: String, epoch: u64 },
    /// No record, or a released one: nobody holds it.
    Free,
    /// It cannot tell: the record could not be read (an I/O error), is torn, of a newer
    /// version, or an empty placeholder a publish left.
    Unknown,
}

/// Who may write a project's folder (module docs).
pub trait LeaseAuthority: Send + Sync + Debug {
    /// A contender for `scope` on behalf of `who`. Keep it across attempts while not holding:
    /// staleness needs observations over time.
    fn contender(&self, scope: &LeaseScope, who: &Holder) -> Box<dyn LeaseContender>;

    /// Whether a lease record exists for `scope`, without contending (no write, no claim):
    /// for a creator that waits for another creator's lease.
    fn observe(&self, scope: &LeaseScope) -> Observed;

    /// Who the scope's record names as holding it now, read without contending (no claim, no
    /// write; staleness not judged). The store shows a branch held elsewhere by it before any
    /// write to the branch attempts its lease (spec 4 §4.9.3: reads never acquire), and lets go
    /// of that note only when the record says nobody holds it ([`RecordHolder::Free`]), never
    /// when it cannot be read. By default: [`RecordHolder::Unknown`].
    fn holder(&self, _scope: &LeaseScope) -> RecordHolder {
        RecordHolder::Unknown
    }

    /// The shared fence pass (spec 4 §4.9.3 "The holder", step 2) over leases this server holds,
    /// by scope and epoch: one uncached listing and one uncached read of each record. A lease
    /// with evidence against it is lost on its own; the others are unaffected. Its held leases'
    /// fences trust the pass for §3.5's 1 s ([`HeldLease::check_recent`]).
    fn fence_pass(&self, held: &[(LeaseScope, u64)]) -> FencePass;

    /// The restart shortcut at open, per branch (spec 4 §4.9.3 "Liveness"): our own records of
    /// another run are re-taken at a fresh epoch, then kept when `unexported(branch)` and
    /// released otherwise, each handed `activity(branch)`; each claim is above
    /// `floor(branch)` too (the store's `lease_branches` row, Task 13b; an error claims
    /// nothing). The leases kept, by branch. An authority without the shortcut keeps none.
    fn restart(
        &self,
        _who: &Holder,
        _unexported: &mut dyn FnMut(&str) -> bool,
        _activity: &mut dyn FnMut(&str) -> Activity,
        _floor: &mut dyn FnMut(&str) -> Result<u64, LeaseLost>,
    ) -> Vec<(String, Box<dyn HeldLease>)> {
        Vec::new()
    }
}

/// One server's attempts at a lease. `floor` gives the highest epoch the
/// project's data already uses (its segments); it is asked right before each claim, so data
/// written between attempts raises the next epoch. An error refuses that claim
/// (`LeaseState::Lost`; a takeover's `LEASE_TAKEOVER_REFUSED` `UNAVAILABLE`): a floor that may be
/// too low is never claimed above (plan Task 7, 7.2).
pub trait LeaseContender: Send {
    /// One attempt.
    fn try_acquire(
        &mut self,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, LeaseState>;

    /// `fin project takeover [--confirm]`.
    fn takeover(
        &mut self,
        confirm: bool,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, CoreError>;
}

/// A held lease, owned by one store (module docs).
pub trait HeldLease: Send + Sync + Debug {
    fn epoch(&self) -> u64;

    /// The full fence: may do I/O; never under a database lock.
    fn check(&self) -> Result<u64, LeaseLost>;

    /// The in-memory part of the fence.
    fn quick_check(&self) -> Result<u64, LeaseLost>;

    /// A full check up to `max_age` old is trusted (commits only).
    fn check_recent(&self, max_age: Duration) -> Result<u64, LeaseLost>;

    /// `Held` or `Lost`, without I/O.
    fn state(&self) -> LeaseState;

    /// What this acquisition replaced ([`Previous`]).
    fn previous(&self) -> &Previous;

    /// Lets the lease go and marks it released, so others take it at once: whether it was
    /// marked.
    ///
    /// A release whose write fails is not final for a branch lease: its table keeps it and
    /// retries it from the next beat on, and the record reads held (beaten for) until the write
    /// lands (sub-project 4 spec §4.9.3 step 5); it returns `false` and the caller never re-sends.
    fn release(self: Box<Self>) -> bool;

    /// The fence for I/O run without the owner ([`LeaseFence`]).
    fn fence(&self) -> Arc<dyn LeaseFence>;

    /// The fence for a store write (spec 4 §4.9.3 "Idle release"; U2 stage 3 Tasks 5a and 6):
    /// the write is marked in flight on the lease's activity first ([`Activity::writing`]), then
    /// fenced ([`HeldLease::check_recent`] for `Some(max_age)`, a commit's 1 s; else
    /// [`HeldLease::check`]). The [`WriteFence`] keeps the write marked: hold it through the
    /// commit (an export through its segment's write), so no idle release runs between the fence
    /// and the commit. Refused, nothing stays marked. The one way a store fences a write to a
    /// branch: it cannot fence without marking the write.
    fn fence_write(&self, max_age: Option<Duration>) -> Result<WriteFence, LeaseLost> {
        let in_flight = self.activity().map(|a| a.writing());
        let epoch = match max_age {
            Some(m) => self.check_recent(m)?,
            None => self.check()?,
        };
        Ok(WriteFence::new(epoch, in_flight))
    }

    /// The device this lease is held for as a relay, as its record names it (`relayFor`, spec 4
    /// §4.9.4; [`Holder::relaying`]): set at its acquisition, never rewritten while it is held.
    /// `None` by default.
    fn relay_for(&self) -> Option<&str> {
        None
    }

    /// The activity signal the lease's idle release reads (`None`: a lease with no idle
    /// release, the test leases).
    fn activity(&self) -> Option<Activity> {
        None
    }

    /// Replaces the lease's activity signal ([`Activity`], which the store keeps per branch): a
    /// branch lease is released after its idle window (spec 4 §4.9.3 "Idle release"). The store
    /// hands its signal at acquisition ([`Holder::with_activity`]); this is for a lease taken
    /// without it, and it starts the idle window again. Not while a [`WriteFence`] of the lease
    /// is held (its write stays marked on the old signal only; the restarted window covers it,
    /// but the store's rule is one signal per branch). A lease with no idle release ignores it.
    fn set_activity(&self, _activity: &Activity) {}

    /// The concrete lease, for what only one implementation has (the local branch lease's
    /// table, its counters and test hooks, `Store::lease`).
    fn as_any(&self) -> &dyn Any;
}

/// A held lease's fence, usable without its owner. Once the owner is dropped or released,
/// both checks refuse, also a check that was running when it went.
pub trait LeaseFence: Send + Sync {
    fn check(&self) -> Result<u64, LeaseLost>;
    fn quick_check(&self) -> Result<u64, LeaseLost>;
    /// [`LeaseFence::check`], trusting a full check up to `max_age` old ([`HeldLease::check_recent`];
    /// a write's folder phase, `crate::write::phase`). By default a full check.
    fn check_recent(&self, _max_age: Duration) -> Result<u64, LeaseLost> {
        self.check()
    }
    /// Whether `lease` is the lease this fence was taken from.
    fn is(&self, lease: &dyn HeldLease) -> bool;
}

/// Branch leases on the lease's own files in `dot` (`.finisher/`): the local authority.
#[derive(Debug, Clone)]
pub struct FolderLeaseAuthority {
    dot: PathBuf,
    params: Params,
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
    pub fn new(dot: &Path, params: Params) -> FolderLeaseAuthority {
        FolderLeaseAuthority {
            dot: dot.to_path_buf(),
            params,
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

    fn run(&self) -> String {
        #[cfg(any(test, feature = "test-hooks"))]
        if self.run.is_none()
            && let Some(r) = super::registry::run_for_test(&self.dot)
        {
            return r;
        }
        self.run
            .clone()
            .unwrap_or_else(|| branch::process_run().to_string())
    }

    /// The restart shortcut at open, per branch (spec 4 §4.9.3; `branch::restart`): every
    /// record naming `who` under another run is attempted once; with the shortcut it is
    /// re-taken at a fresh epoch, then kept when `unexported(branch)` and released otherwise.
    /// The leases kept, by branch. Call it only with the identity's id the renewal left (the
    /// order [`BeatLock::after_renewal`] carries).
    /// Each lease re-taken starts on a fresh activity: the store hands its own with
    /// [`FolderLeaseAuthority::restart_with`].
    pub fn restart(
        &self,
        who: &Holder,
        unexported: &mut dyn FnMut(&str) -> bool,
    ) -> Vec<(String, Box<dyn HeldLease>)> {
        self.restart_with(who, unexported, &mut |_| Activity::new())
    }

    /// [`FolderLeaseAuthority::restart`], handing each branch's lease `activity(branch)` at its
    /// re-take (as [`Holder::with_activity`] does for an acquisition).
    pub fn restart_with(
        &self,
        who: &Holder,
        unexported: &mut dyn FnMut(&str) -> bool,
        activity: &mut dyn FnMut(&str) -> Activity,
    ) -> Vec<(String, Box<dyn HeldLease>)> {
        self.restart_above(who, unexported, activity, &mut |_| Ok(0))
    }

    /// [`FolderLeaseAuthority::restart_with`], each claim also above `floor(branch)`.
    pub fn restart_above(
        &self,
        who: &Holder,
        unexported: &mut dyn FnMut(&str) -> bool,
        activity: &mut dyn FnMut(&str) -> Activity,
        floor: &mut dyn FnMut(&str) -> Result<u64, LeaseLost>,
    ) -> Vec<(String, Box<dyn HeldLease>)> {
        let Some(project_id) = &self.project_id else {
            return Vec::new();
        };
        let r = branch::Restart {
            dot: &self.dot,
            project_id,
            server_id: &who.server_id,
            run: &self.run(),
            params: &self.params,
            lock: self.beat_lock.as_ref(),
            keep: Some(self.table.clone()),
        };
        branch::restart(&r, unexported, activity, floor)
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
    fn restart(
        &self,
        who: &Holder,
        unexported: &mut dyn FnMut(&str) -> bool,
        activity: &mut dyn FnMut(&str) -> Activity,
        floor: &mut dyn FnMut(&str) -> Result<u64, LeaseLost>,
    ) -> Vec<(String, Box<dyn HeldLease>)> {
        self.restart_above(who, unexported, activity, floor)
    }

    fn contender(&self, scope: &LeaseScope, who: &Holder) -> Box<dyn LeaseContender> {
        if let LeaseScope::Branch(b) = scope {
            if let Some(d) = who
                .relay_for
                .as_deref()
                .filter(|d| !names::is_device_hash(d))
            {
                return Box::new(Refusing(format!("relayFor {d:?} is not a device hash")));
            }
            return match self.project_id.as_ref().or(who.project_id.as_ref()) {
                Some(p) if names::is_branch_id(b) => {
                    let mut c =
                        BranchContender::new(&self.dot, p, b, &who.server_id, self.params.clone())
                            .with_run(&self.run())
                            .relaying(who.relay_for.as_deref())
                            .keeping_table(self.table.clone());
                    if let Some(a) = &who.activity {
                        c = c.with_activity(a);
                    }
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
        Box::new(Refusing(
            "the project lease (lease.json) is no longer taken: the store takes branch leases"
                .to_string(),
        ))
    }

    fn holder(&self, scope: &LeaseScope) -> RecordHolder {
        let LeaseScope::Branch(b) = scope else {
            return RecordHolder::Unknown;
        };
        if !names::is_branch_id(b) {
            return RecordHolder::Unknown;
        }
        let path = self
            .dot
            .join(names::LEASES_DIR)
            .join(names::branch_record(b));
        let read = || crate::fsio::read_uncached_once(&path);
        match super::record::read_as(&read, super::record::decode_branch) {
            Ok(super::record::Seen::Valid(r)) if !r.released => RecordHolder::Held {
                holder: r.holder,
                epoch: r.epoch,
            },
            Ok(super::record::Seen::Valid(_) | super::record::Seen::Missing) => RecordHolder::Free,
            Ok(super::record::Seen::Placeholder | super::record::Seen::Corrupt(_)) | Err(_) => {
                RecordHolder::Unknown
            }
        }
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
    /// a lease it does not hold is lost; the project lease is not covered (never held now).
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
                "the project lease is not in the shared pass (never held now)".to_string(),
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
        Err(LeaseState::lost(
            super::LostKind::Unavailable,
            self.0.clone(),
        ))
    }

    fn takeover(
        &mut self,
        _confirm: bool,
        _floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, CoreError> {
        Err(refused("UNAVAILABLE", &self.0, None))
    }
}

#[cfg(test)]
#[path = "authority_tests.rs"]
mod tests;
