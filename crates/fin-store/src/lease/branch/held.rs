//! [`BranchLease`]: one branch's lease, held (module docs of [`super`]).
//!
//! It is an entry in its server's table for the project ([`super::super::scheduler`]), whose
//! beat keeps it alive: it is lost when the table's one self-fence deadline passes (the last
//! beat that passed every step + 2×TTL) or the beat finds a twin (`SERVER_ID_SHARED`), and
//! others judge it by that beat. Releasing or losing it removes its entry. Dropping it while
//! held lets it go: its fence refuses from then on, and its entry waits in the table until no
//! fence of it remains, when the beat thread writes its release ([`Dropped`]; never in `drop`
//! itself, which would release under an export still past its fence, #429).
//! Its fence ([`BranchLease::check`]) is its table's shared fence pass
//! (`super::super::scheduler::pass`), run now over this lease alone: one listing of `leases/`
//! and a read of its record; [`HeldLease::check_recent`] trusts a pass that covered it within
//! `max_age` (§3.5's 1 s), else runs one over the whole table, and [`BranchLease::quick_check`]
//! stays in memory (the deadline, and evidence a pass found). A pass that cannot read its record
//! held refuses the write only ([`LeaseLost::transient`]); one finding our own record torn has
//! the lease write it back ([`Mender`]: in the lease's own check's pass too, which holds its
//! `io`; the release step 5 writes waits for a mend under way). A lease no pass read held for 2×TTL is lost alone, and
//! when dropped is let go like a held one, so its release is still written (`scheduler::pass`).
//! The release's looks ([`Ours`]) stay the lease's own.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use super::super::authority::{FenceVerdict, HeldLease, LeaseFence};
use super::super::clock::{ServerClock, lock};
use super::super::names;
use super::super::record::BranchRecord;
use super::super::registry;
use super::super::scheduler::{Handle, LetGo, Mend, Released};
use super::super::{LeaseLost, LeaseState, Params, Previous};
use super::ours::{Look, Ours};

/// A held branch lease (module docs). Dropping it lets the lease go, released by the beat once
/// no fence of it remains; [`BranchLease::release`] marks it released at once.
pub struct BranchLease {
    inner: Arc<Inner>,
}

struct Inner {
    ours: Arc<Ours>,
    key: registry::Key,
    previous: Previous,
    /// Every look at and write of the record, so a check never reads half of the release.
    io: Arc<Mutex<()>>,
    status: Arc<Mutex<Status>>,
    /// Dropped or released: its fence refuses from now on.
    let_go: Arc<AtomicBool>,
    /// The table this lease is an entry of, which beats for it.
    sched: Arc<Handle>,
}

struct Status {
    lost: Option<String>,
}

impl BranchLease {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start(
        dot: &std::path::Path,
        branch: &str,
        mine: BranchRecord,
        previous: Previous,
        params: Params,
        clock: ServerClock,
        stamped: Instant,
        sched: Arc<Handle>,
    ) -> BranchLease {
        let (key, _) = registry::started(dot, Some(branch), &mine.server_id, mine.epoch);
        let epoch = mine.epoch;
        let lease = BranchLease {
            inner: Arc::new(Inner {
                ours: Arc::new(Ours {
                    dir: dot.join(names::LEASES_DIR),
                    branch: branch.to_string(),
                    mine,
                    params,
                    clock,
                }),
                key,
                previous,
                io: Arc::default(),
                status: Arc::new(Mutex::new(Status { lost: None })),
                let_go: Arc::default(),
                sched,
            }),
        };
        let inner = &lease.inner;
        let mender = Arc::new(Mender {
            ours: inner.ours.clone(),
            io: inner.io.clone(),
            status: inner.status.clone(),
            let_go: inner.let_go.clone(),
        });
        // A table fenced since this attempt joined it: the lease is lost from the start.
        if let Err(reason) = lease.inner.sched.register(branch, epoch, stamped, mender) {
            lease.inner.set_lost(reason);
        }
        lease
    }

    /// The table that beats for this lease (counters and test hooks).
    pub fn scheduler(&self) -> &Arc<Handle> {
        &self.inner.sched
    }

    pub fn epoch(&self) -> u64 {
        self.inner.ours.mine.epoch
    }

    /// The branch this lease covers.
    pub fn branch(&self) -> &str {
        &self.inner.ours.branch
    }

    /// What this acquisition replaced ([`Previous`]; its ids are device hashes).
    pub fn previous(&self) -> &Previous {
        &self.inner.previous
    }

    /// `Held` or `Lost`, without folder I/O.
    pub fn state(&self) -> LeaseState {
        match self.inner.deadline() {
            Ok(()) => LeaseState::Held {
                epoch: self.epoch(),
            },
            Err(l) => LeaseState::Lost { reason: l.reason },
        }
    }

    /// The fence (module docs): the epoch, if this lease is held right now.
    pub fn check(&self) -> Result<u64, LeaseLost> {
        self.inner.check(None)
    }

    /// The in-memory part of [`BranchLease::check`]: lost before, or past the self-fence
    /// deadline.
    pub fn quick_check(&self) -> Result<u64, LeaseLost> {
        self.inner.deadline().map(|()| self.epoch())
    }

    /// Lets the lease go and marks the record released, after the fence passed, so others
    /// take it at once: whether it was marked. A failed write puts our record back (best
    /// effort); the lease is gone either way (Task 5 moves the retry into the authority).
    pub fn release(self) -> bool {
        let inner = &self.inner;
        let _io = lock(&inner.io);
        if inner.check_locked(None).is_err() {
            return false;
        }
        inner.set_lost("released".to_string());
        inner.let_go.store(true, Ordering::SeqCst);
        inner.ours.mark_released()
    }
}

impl Drop for BranchLease {
    /// Lets the lease go (its fence refuses from now on). Held until now (neither released nor
    /// lost), or lost by the per-branch bound (owed a release), its entry stays in the table,
    /// beaten for, until the beat thread finds no fence of it left and writes its release
    /// ([`Dropped`]).
    fn drop(&mut self) {
        let inner = &self.inner;
        inner.let_go.store(true, Ordering::SeqCst);
        let (branch, epoch) = (&inner.ours.branch, inner.ours.mine.epoch);
        let held = lock(&inner.status).lost.is_none();
        registry::stopped(&inner.key, epoch);
        if held || inner.sched.owes(branch, epoch) {
            let dropped = Dropped {
                ours: inner.ours.clone(),
                io: inner.io.clone(),
                lease: Arc::downgrade(inner),
            };
            inner.sched.let_go(branch, epoch, Box::new(dropped));
        } else {
            inner.sched.unregister(branch, epoch);
        }
    }
}

/// A lease dropped while held, waiting in its table for its release (module docs).
struct Dropped {
    ours: Arc<Ours>,
    /// The lease's `io`: a pass's [`Mender`] may outlive the lease, mid-write, so the release
    /// waits for it (else the mend's held record lands over the release, with no entry left).
    io: Arc<Mutex<()>>,
    /// Gone once neither the lease nor any fence of it remains.
    lease: Weak<Inner>,
}

impl LetGo for Dropped {
    fn ready(&self) -> bool {
        self.lease.strong_count() == 0
    }

    /// The release, after the same looks as [`BranchLease::release`]: done once marked (or
    /// found released), or once the record is not ours any more; our own release torn is
    /// mended (#55, [`Ours::mend_released`]); tried again when a look cannot tell or the write
    /// fails. A young claim above ours found right after the release's write: the branch is
    /// another server's (its record, written meanwhile, lost to our release), so not counted
    /// released.
    fn release(&self) -> Released {
        let _io = lock(&self.io);
        match self.ours.verify().and_then(|()| self.ours.no_newer_claim()) {
            Ok(()) if self.ours.mark_released() => match self.ours.no_newer_claim() {
                Err(Look::Lost) => Released::NotOurs,
                Ok(()) | Err(_) => Released::Written,
            },
            Err(Look::Released) => Released::Written,
            Err(Look::Torn(seen)) if self.ours.mend_released(&seen) => Released::Written,
            Err(Look::Lost) => Released::NotOurs,
            Ok(()) | Err(Look::Torn(_) | Look::Unsure) => Released::Retry,
        }
    }
}

/// A held lease's repair of its own torn record, lent to its table's passes (§3.5's #55
/// exception, [`Ours::mend_held`]). It shares the lease's parts, not the lease, so a pass never
/// ends up holding (and dropping) the last of a lease or its table.
struct Mender {
    ours: Arc<Ours>,
    io: Arc<Mutex<()>>,
    status: Arc<Mutex<Status>>,
    let_go: Arc<AtomicBool>,
}

impl Mend for Mender {
    /// Only while the lease is held (not let go, not lost) and nothing of it looks at or writes
    /// the record: a check or the release holding `io` may be waiting for this very pass, so a
    /// lease busy elsewhere is left to a later pass. `own_io`: the pass's caller is the lease's
    /// own check, which holds `io` and waits for this pass, so the mend is its own.
    fn mend(&self, seen: &[u8], own_io: bool, before_write: &mut dyn FnMut()) -> bool {
        let _io = if own_io {
            None
        } else {
            match self.io.try_lock() {
                Ok(g) => Some(g),
                Err(_) => return false,
            }
        };
        if self.let_go.load(Ordering::SeqCst) || lock(&self.status).lost.is_some() {
            return false;
        }
        self.ours.mend_held(seen, before_write)
    }
}

impl std::fmt::Debug for BranchLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BranchLease")
            .field("branch", &self.inner.ours.branch)
            .field("epoch", &self.inner.ours.mine.epoch)
            .field("state", &self.state())
            .finish()
    }
}

impl Inner {
    /// Lost before, the table's one deadline passed (or it found a twin), or a fence pass found
    /// evidence against it.
    fn deadline(&self) -> Result<(), LeaseLost> {
        let (branch, epoch) = (&self.ours.branch, self.ours.mine.epoch);
        let table = self
            .sched
            .deadline()
            .and_then(|()| self.sched.evicted(branch, epoch).map_or(Ok(()), Err));
        let mut s = lock(&self.status);
        if let (None, Err(reason)) = (&s.lost, table) {
            s.lost = Some(reason);
            registry::stopped(&self.key, self.ours.mine.epoch);
            self.sched
                .unregister(&self.ours.branch, self.ours.mine.epoch);
        }
        match &s.lost {
            Some(reason) => Err(LeaseLost {
                transient: false,
                reason: reason.clone(),
            }),
            None => Ok(()),
        }
    }

    fn set_lost(&self, reason: String) -> LeaseLost {
        let mut s = lock(&self.status);
        if s.lost.is_none() {
            s.lost = Some(reason);
            registry::stopped(&self.key, self.ours.mine.epoch);
            self.sched
                .unregister(&self.ours.branch, self.ours.mine.epoch);
        }
        LeaseLost {
            transient: false,
            reason: s.lost.clone().unwrap_or_default(),
        }
    }

    fn check(&self, max_age: Option<Duration>) -> Result<u64, LeaseLost> {
        let _io = lock(&self.io);
        self.check_locked(max_age)
    }

    /// The fence: a pass that covered this lease up to `max_age` old (`None`: one run now).
    fn check_locked(&self, max_age: Option<Duration>) -> Result<u64, LeaseLost> {
        self.deadline()?;
        let (branch, epoch) = (&self.ours.branch, self.ours.mine.epoch);
        match self.sched.fence(branch, epoch, max_age) {
            FenceVerdict::Held => {}
            FenceVerdict::Lost(reason) => return Err(self.set_lost(reason)),
            FenceVerdict::Unsure(reason) => {
                return Err(LeaseLost {
                    reason,
                    transient: true,
                });
            }
        }
        self.deadline()?;
        Ok(epoch)
    }
}

impl HeldLease for BranchLease {
    fn epoch(&self) -> u64 {
        BranchLease::epoch(self)
    }

    fn check(&self) -> Result<u64, LeaseLost> {
        BranchLease::check(self)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        BranchLease::quick_check(self)
    }

    /// A shared fence pass that covered this lease up to `max_age` old is trusted; past that,
    /// one runs (over the whole table, so leases asking together share it).
    fn check_recent(&self, max_age: Duration) -> Result<u64, LeaseLost> {
        self.inner.check(Some(max_age))
    }

    fn state(&self) -> LeaseState {
        BranchLease::state(self)
    }

    fn previous(&self) -> &Previous {
        BranchLease::previous(self)
    }

    fn release(self: Box<Self>) -> bool {
        BranchLease::release(*self)
    }

    fn fence(&self) -> Arc<dyn LeaseFence> {
        Arc::new(BranchFence(self.inner.clone()))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A branch lease's fence, usable without its owner: refuses once the lease is let go.
struct BranchFence(Arc<Inner>);

impl BranchFence {
    fn let_go(&self) -> Result<(), LeaseLost> {
        if self.0.let_go.load(Ordering::SeqCst) {
            return Err(LeaseLost {
                transient: false,
                reason: "this server let the branch's lease go".to_string(),
            });
        }
        Ok(())
    }
}

impl LeaseFence for BranchFence {
    fn check(&self) -> Result<u64, LeaseLost> {
        self.let_go()?;
        let epoch = self.0.check(None)?;
        self.let_go().map(|()| epoch)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        self.let_go()?;
        self.0.deadline().map(|()| self.0.ours.mine.epoch)
    }

    fn is(&self, lease: &dyn HeldLease) -> bool {
        lease
            .as_any()
            .downcast_ref::<BranchLease>()
            .is_some_and(|l| Arc::ptr_eq(&self.0, &l.inner))
    }
}
