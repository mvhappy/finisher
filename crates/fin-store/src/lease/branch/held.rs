//! [`BranchLease`]: one branch's lease, held (module docs of [`super`]).
//!
//! It is an entry in its server's table for the project ([`super::super::scheduler`]), whose
//! beat keeps it alive: it is lost when the table's one self-fence deadline passes (the last
//! beat that passed every step + 2×TTL) or the beat finds a twin (`SERVER_ID_SHARED`), and
//! others judge it by that beat. Dropping it (or releasing it, or losing it) removes its entry.
//! Its fence ([`BranchLease::check`]) is the
//! project lease's looks over the branch's own files (`super::super::fence`): the record must
//! still name this server's device hash, run and epoch, and no claim of the branch above the
//! epoch may be younger than stale-after. A look that cannot tell refuses the write only
//! ([`LeaseLost::transient`]). Task 4's shared fence pass replaces this per-lease check.

use std::any::Any;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::super::authority::{HeldLease, LeaseFence};
use super::super::claim;
use super::super::clock::{ServerClock, lock};
use super::super::names::{self, Claims};
use super::super::record::{self, BranchRecord, Seen};
use super::super::registry;
use super::super::scheduler::Handle;
use super::super::{LeaseLost, LeaseState, Params, Previous};
use crate::fsio;

/// A held branch lease (module docs). Dropping it lets the lease go without releasing it
/// (others wait out its staleness); [`BranchLease::release`] marks it released.
pub struct BranchLease {
    inner: Arc<Inner>,
}

struct Inner {
    /// `.finisher/leases/`.
    dir: PathBuf,
    branch: String,
    key: registry::Key,
    mine: BranchRecord,
    previous: Previous,
    params: Params,
    clock: ServerClock,
    /// Every look at and write of the record, so a check never reads half of the release.
    io: Mutex<()>,
    status: Mutex<Status>,
    /// Dropped or released: its fence refuses from now on.
    let_go: AtomicBool,
    /// The table this lease is an entry of, which beats for it.
    sched: Arc<Handle>,
}

struct Status {
    lost: Option<String>,
}

/// Why a look refused (as `super::super::fence::Fence`).
enum Look {
    Lost(String),
    Unsure(String),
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
        // A table fenced since this attempt joined it: the lease is lost from the start.
        let lost = sched.register(branch, mine.epoch, stamped).err();
        let lease = BranchLease {
            inner: Arc::new(Inner {
                dir: dot.join(names::LEASES_DIR),
                branch: branch.to_string(),
                key,
                mine,
                previous,
                params,
                clock,
                io: Mutex::new(()),
                status: Mutex::new(Status { lost: None }),
                let_go: AtomicBool::new(false),
                sched,
            }),
        };
        if let Some(reason) = lost {
            lease.inner.set_lost(reason);
        }
        lease
    }

    /// The table that beats for this lease (counters and test hooks).
    pub fn scheduler(&self) -> &Arc<Handle> {
        &self.inner.sched
    }

    pub fn epoch(&self) -> u64 {
        self.inner.mine.epoch
    }

    /// The branch this lease covers.
    pub fn branch(&self) -> &str {
        &self.inner.branch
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
        self.inner.check()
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
        if inner.check_locked().is_err() {
            return false;
        }
        inner.set_lost("released".to_string());
        inner.let_go.store(true, Ordering::SeqCst);
        let path = inner.path();
        if crate::reserved::no_links(&inner.dir).is_err() {
            return false;
        }
        let mut released = inner.mine.clone();
        released.released = true;
        let bytes = record::encode_branch(&released);
        if fsio::write_in_place(&path, &bytes).is_err() {
            let _ = fsio::write_in_place(&path, &record::encode_branch(&inner.mine));
            return false;
        }
        matches!(record::read_branch_settled(&path), Ok(Seen::Valid(r)) if r == released)
    }
}

impl Drop for BranchLease {
    fn drop(&mut self) {
        self.inner.let_go.store(true, Ordering::SeqCst);
        registry::stopped(&self.inner.key, self.inner.mine.epoch);
        self.inner
            .sched
            .unregister(&self.inner.branch, self.inner.mine.epoch);
    }
}

impl std::fmt::Debug for BranchLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BranchLease")
            .field("branch", &self.inner.branch)
            .field("epoch", &self.inner.mine.epoch)
            .field("state", &self.state())
            .finish()
    }
}

impl Inner {
    fn path(&self) -> PathBuf {
        self.dir.join(names::branch_record(&self.branch))
    }

    /// Lost before, or the table's one deadline passed (or it found a twin).
    fn deadline(&self) -> Result<(), LeaseLost> {
        let table = self.sched.deadline();
        let mut s = lock(&self.status);
        if let (None, Err(reason)) = (&s.lost, table) {
            s.lost = Some(reason);
            registry::stopped(&self.key, self.mine.epoch);
            self.sched.unregister(&self.branch, self.mine.epoch);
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
            registry::stopped(&self.key, self.mine.epoch);
            self.sched.unregister(&self.branch, self.mine.epoch);
        }
        LeaseLost {
            transient: false,
            reason: s.lost.clone().unwrap_or_default(),
        }
    }

    fn check(&self) -> Result<u64, LeaseLost> {
        let _io = lock(&self.io);
        self.check_locked()
    }

    fn check_locked(&self) -> Result<u64, LeaseLost> {
        self.deadline()?;
        match self.verify().and_then(|()| self.no_newer_claim()) {
            Ok(()) => {}
            Err(Look::Lost(reason)) => return Err(self.set_lost(reason)),
            Err(Look::Unsure(reason)) => {
                return Err(LeaseLost {
                    reason,
                    transient: true,
                });
            }
        }
        self.deadline()?;
        Ok(self.mine.epoch)
    }

    /// The record still names this lease: our device hash, run and epoch, not released.
    fn verify(&self) -> Result<(), Look> {
        let what = format!("{}'s lease record", self.branch);
        match record::read_branch_settled(&self.path()) {
            Err(e) => Err(Look::Unsure(format!("{what} is unreadable: {e}"))),
            Ok(Seen::Missing) => Err(Look::Lost(format!("{what} is missing"))),
            Ok(Seen::Placeholder) => Err(Look::Unsure(format!("{what} reads empty"))),
            Ok(Seen::Corrupt(_)) => Err(Look::Unsure(format!(
                "{what} fails its checksum (damaged, torn, or being rewritten by another server)"
            ))),
            Ok(Seen::Valid(r)) if r == self.mine => Ok(()),
            Ok(Seen::Valid(r)) => Err(Look::Lost(format!(
                "{what} now names {} (run {}) at epoch {}{}; this lease was epoch {}",
                r.server_id,
                r.run,
                r.epoch,
                if r.released { ", released" } else { "" },
                self.mine.epoch
            ))),
        }
    }

    /// No claim of the branch above our epoch younger than stale-after (an unknown age counts
    /// as young), as the project lease's (`super::super::fence`).
    fn no_newer_claim(&self) -> Result<(), Look> {
        let claims = Claims::Branch(&self.branch);
        let found = claim::list_in(&self.dir, claims)
            .map_err(|e| Look::Unsure(format!("cannot list {}: {e}", self.dir.display())))?;
        let server_now = self.clock.now_server_ms(self.params.clock.now());
        let stale_ms = i64::try_from(self.params.stale_after.as_millis()).unwrap_or(i64::MAX);
        let young = |c: &claim::ClaimFile| match (server_now, c.server_ms) {
            (Some(now), Some(m)) => now - m <= stale_ms,
            _ => true,
        };
        match found
            .iter()
            .rev()
            .find(|c| c.epoch > self.mine.epoch && young(c))
        {
            Some(c) => Err(Look::Lost(format!(
                "a newer claim {} exists; this lease was epoch {}",
                claims.name(c.epoch),
                self.mine.epoch
            ))),
            None => Ok(()),
        }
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

    /// A full check every time until Task 4's shared fence pass gives a recent one to trust.
    fn check_recent(&self, _max_age: Duration) -> Result<u64, LeaseLost> {
        BranchLease::check(self)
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
        let epoch = self.0.check()?;
        self.let_go().map(|()| epoch)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        self.let_go()?;
        self.0.deadline().map(|()| self.0.mine.epoch)
    }

    fn is(&self, lease: &dyn HeldLease) -> bool {
        lease
            .as_any()
            .downcast_ref::<BranchLease>()
            .is_some_and(|l| Arc::ptr_eq(&self.0, &l.inner))
    }
}
