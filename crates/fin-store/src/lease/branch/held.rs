//! [`BranchLease`]: one branch's lease, held (module docs of [`super`]).
//!
//! It is an entry in its server's table for the project ([`super::super::scheduler`]), whose
//! beat keeps it alive: it is lost when the table's one self-fence deadline passes (the last
//! beat that passed every step + 2×TTL) or the beat finds a twin (`SERVER_ID_SHARED`), and
//! others judge it by that beat. Releasing or losing it removes its entry. Dropping it while
//! held lets it go: its fence refuses from then on, and its entry waits in the table until no
//! fence of it remains, when the beat thread writes its release ([`Dropped`]; never in `drop`
//! itself, which would release under an export still past its fence, #429); unless its
//! activity says the branch has rows not yet exported: then it leaves the table unreleased and
//! goes stale (Task 5a: a store dropped with rows unexported keeps them its own).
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
//!
//! The store hands the lease its branch's [`Activity`] at its acquisition
//! (`authority::Holder::with_activity`; [`HeldLease::set_activity`] replaces it) and fences
//! its writes with [`HeldLease::fence_write`], which marks each in flight; a lease idle for its
//! window is released by its table's step 5 (`scheduler::idle`, through [`Parts`]), and then
//! reads as lost (`released`). A release whose write fails, idle or the holder's, is retried by
//! the table from the next beat on, and until it lands the record reads held: an idle one keeps
//! the lease held (its next fence runs a pass of its own); the holder's
//! ([`BranchLease::release`]) is handed to the table like a lease dropped while held.

use std::any::Any;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use super::super::activity::Activity;
use super::super::authority::{FenceVerdict, HeldLease, LeaseFence};
use super::super::clock::{ServerClock, lock};
use super::super::folder::Acquired;
use super::super::names;
use super::super::record::BranchRecord;
use super::super::registry;
use super::super::scheduler::{Handle, Idle, LetGo, Mend, Released};
use super::super::{LeaseLost, LeaseState, LostKind, Params, Previous};
use super::ours::Ours;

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
    /// What the lease lends its table: the mend of its torn record and its idle release.
    parts: Arc<Parts>,
    /// The table this lease is an entry of, which beats for it.
    sched: Arc<Handle>,
    /// `.finisher/` as acquired: the folder, not its path (#629, `super::super::folder`).
    dot: PathBuf,
    acquired: Option<Acquired>,
}

struct Status {
    lost: Option<LeaseLost>,
    /// The holder's release failed its write and is handed to the table ([`BranchLease::release`]):
    /// dropping the lease lets it go to be released from the next beat on.
    retry_release: bool,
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
        activity: Activity,
    ) -> BranchLease {
        let (key, acquired) = registry::started(dot, Some(branch), &mine.server_id, mine.epoch);
        let epoch = mine.epoch;
        let ours = Arc::new(Ours {
            dir: dot.join(names::LEASES_DIR),
            branch: branch.to_string(),
            mine,
            params,
            clock,
        });
        let io: Arc<Mutex<()>> = Arc::default();
        let status = Arc::new(Mutex::new(Status {
            lost: None,
            retry_release: false,
        }));
        let let_go: Arc<AtomicBool> = Arc::default();
        let parts = Arc::new(Parts {
            ours: ours.clone(),
            io: io.clone(),
            status: status.clone(),
            let_go: let_go.clone(),
            key: key.clone(),
            activity: Mutex::new(activity),
        });
        let lease = BranchLease {
            inner: Arc::new(Inner {
                ours,
                key,
                previous,
                io,
                status,
                let_go,
                parts: parts.clone(),
                sched,
                dot: dot.to_path_buf(),
                acquired,
            }),
        };
        // A table fenced since this attempt joined it: the lease is lost from the start.
        let registered = lease
            .inner
            .sched
            .register(branch, epoch, stamped, parts.clone(), parts);
        if let Err(lost) = registered {
            lease.inner.set_lost(lost);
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

    /// The beats its table wrote since it started (every lease of the table shares them).
    pub fn heartbeats(&self) -> u64 {
        self.inner.sched.beats()
    }

    /// The beats of its table that failed.
    pub fn failed_heartbeats(&self) -> u64 {
        self.inner.sched.failed_beats()
    }

    /// Test hook: the next `n` beats of its table fail before touching the folder (`u32::MAX`:
    /// all, so the lease self-fences and others find it stale; `0` restores them).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn fail_heartbeats(&self, n: u32) {
        self.inner.sched.fail_beats(n);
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
            Err(l) => l.into(),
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
    /// effort) and hands the release to the table, which retries it from the next beat on
    /// (the caller never re-sends); until it lands the record reads held, beaten for.
    ///
    /// The project folder renamed away while held (#629, as the project lease's): its path no
    /// longer reaches the folder acquired, where it is now (`super::super::folder::Acquired`) the
    /// release's own looks run there (the record still ours, no young claim above), within the
    /// table's self-fence deadline, and the release is written there, by path; a failure there
    /// is not retried. Never another folder's record put at the old path.
    pub fn release(self) -> bool {
        let inner = &self.inner;
        let _io = lock(&inner.io);
        let moved = inner.moved_to();
        let fenced = match &moved {
            Some(_) => inner.sched.deadline(),
            None => inner.check_locked(None).map(|_| ()),
        };
        if fenced.is_err() {
            return false;
        }
        inner.let_go.store(true, Ordering::SeqCst);
        // Its fences refuse (let go) whatever the write does; no trust is left either way.
        let (branch, epoch) = (&inner.ours.branch, inner.ours.mine.epoch);
        inner.sched.untrust(branch, epoch);
        let done = match &moved {
            Some(dir) => inner.ours.at(dir).release(&mut || {}),
            None => inner.ours.release(&mut || {}),
        };
        inner.sched.untrust(branch, epoch);
        match done {
            Released::Written => {
                inner.set_lost(LeaseLost::lost(LostKind::Released, "released"));
                true
            }
            Released::NotOurs => {
                inner.set_lost(LeaseLost::lost(
                    LostKind::Evidence,
                    "taken over by another server as it was released",
                ));
                false
            }
            Released::Retry if moved.is_some() => false,
            // Still held: `drop` hands it to the table.
            Released::Retry => {
                lock(&inner.status).retry_release = true;
                false
            }
        }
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
        let (held, retry) = {
            let s = lock(&inner.status);
            (s.lost.is_none(), s.retry_release)
        };
        registry::stopped(&inner.key, epoch);
        if held || inner.sched.owes(branch, epoch) {
            let dropped = Dropped {
                ours: inner.ours.clone(),
                io: inner.io.clone(),
                lease: Arc::downgrade(inner),
                unexported: lock(&inner.parts.activity).unexported(),
            };
            let after = if retry {
                inner.ours.params.heartbeat
            } else {
                Duration::ZERO
            };
            inner.sched.let_go(branch, epoch, Box::new(dropped), after);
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
    /// The branch had rows not yet exported when the lease was dropped: its record is left
    /// unreleased.
    unexported: bool,
}

impl LetGo for Dropped {
    fn ready(&self) -> bool {
        self.lease.strong_count() == 0
    }

    fn keep(&self) -> bool {
        self.unexported
    }

    /// The release ([`Ours::release`]: its looks, the write, the claims again after it; our
    /// own release torn is mended, #55), under the lease's I/O.
    fn release(&self, before_write: &mut dyn FnMut()) -> Released {
        let _io = lock(&self.io);
        self.ours.release(before_write)
    }
}

/// What a held lease lends its table: the repair of its own torn record for the passes (§3.5's
/// #55 exception, [`Ours::mend_held`]) and its idle release for step 5. It shares the lease's
/// parts, not the lease, so the table never ends up holding (and dropping) the last of a lease
/// or of itself.
struct Parts {
    ours: Arc<Ours>,
    io: Arc<Mutex<()>>,
    status: Arc<Mutex<Status>>,
    let_go: Arc<AtomicBool>,
    key: registry::Key,
    /// The branch's activity, handed at the acquisition (or by [`HeldLease::set_activity`]).
    activity: Mutex<Activity>,
}

impl Parts {
    fn held(&self) -> bool {
        !self.let_go.load(Ordering::SeqCst) && lock(&self.status).lost.is_none()
    }

    /// The lease is lost to `why` (a written idle release, or a takeover found right after).
    fn lose(&self, kind: LostKind, why: &str) {
        self.let_go.store(true, Ordering::SeqCst);
        let mut s = lock(&self.status);
        if s.lost.is_none() {
            s.lost = Some(LeaseLost::lost(kind, why));
            registry::stopped(&self.key, self.ours.mine.epoch);
        }
    }
}

impl Idle for Parts {
    fn activity(&self) -> Activity {
        lock(&self.activity).clone()
    }

    fn stopped(&self) {
        registry::stopped(&self.key, self.ours.mine.epoch);
    }

    /// Under `io`, so no check of the lease runs meanwhile and the store's writes (marked in
    /// flight before their fence) are seen by `go`. Written, or overtaken by a takeover, the
    /// lease is lost; a failed write leaves it held, its record put back (best effort). The
    /// trust `go`'s pass stored is withdrawn before the write and again after it (`untrust`), so
    /// a write that landed but counts as failed is found by the lease's next fence.
    fn release(
        &self,
        go: &mut dyn FnMut() -> bool,
        untrust: &mut dyn FnMut(),
        before_write: &mut dyn FnMut(),
    ) -> Option<Released> {
        let _io = lock(&self.io);
        if !self.held() || !go() || !self.held() {
            return None;
        }
        untrust();
        let done = self.ours.release(before_write);
        untrust();
        match done {
            Released::Written => {
                let idle = self.ours.params.idle_after.as_secs();
                self.lose(
                    LostKind::IdleReleased,
                    &format!("released: the branch was idle for {idle} s"),
                );
            }
            Released::NotOurs => {
                self.lose(
                    LostKind::Evidence,
                    "taken over by another server as it was released for being idle",
                );
            }
            Released::Retry => {}
        }
        Some(done)
    }
}

impl Mend for Parts {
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
    /// `leases/` of the folder acquired, when its path no longer reaches it and it is found
    /// elsewhere (#629).
    fn moved_to(&self) -> Option<PathBuf> {
        let a = self.acquired.as_ref().filter(|a| !a.is_at(&self.dot))?;
        a.locate(&self.dot).ok().map(|d| d.join(names::LEASES_DIR))
    }

    /// Lost before, the table's one deadline passed (or it found a twin), or a fence pass found
    /// evidence against it.
    fn deadline(&self) -> Result<(), LeaseLost> {
        let (branch, epoch) = (&self.ours.branch, self.ours.mine.epoch);
        let table = self
            .sched
            .deadline()
            .and_then(|()| self.sched.evicted(branch, epoch).map_or(Ok(()), Err));
        let mut s = lock(&self.status);
        if let (None, Err(lost)) = (&s.lost, table) {
            s.lost = Some(lost);
            registry::stopped(&self.key, self.ours.mine.epoch);
            self.sched
                .unregister(&self.ours.branch, self.ours.mine.epoch);
        }
        match &s.lost {
            Some(l) => Err(l.clone()),
            None => Ok(()),
        }
    }

    /// The lease is lost to `lost` (the first loss stays): why it is lost.
    fn set_lost(&self, lost: LeaseLost) -> LeaseLost {
        let mut s = lock(&self.status);
        if s.lost.is_none() {
            s.lost = Some(lost);
            registry::stopped(&self.key, self.ours.mine.epoch);
            self.sched
                .unregister(&self.ours.branch, self.ours.mine.epoch);
        }
        s.lost.clone().unwrap_or_default()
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
            // Evicted by the bound (its own kind) or by evidence.
            FenceVerdict::Lost(reason) => {
                let lost = self
                    .sched
                    .evicted(branch, epoch)
                    .unwrap_or_else(|| LeaseLost::lost(LostKind::Evidence, reason));
                return Err(self.set_lost(lost));
            }
            FenceVerdict::Unsure(reason) => return Err(LeaseLost::unsure(reason)),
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

    fn activity(&self) -> Option<Activity> {
        Some(lock(&self.inner.parts.activity).clone())
    }

    /// The table reads it at every poll (in memory, `scheduler::idle`); a new one starts the
    /// idle window again.
    fn set_activity(&self, activity: &Activity) {
        *lock(&self.inner.parts.activity) = activity.clone();
    }
}

/// A branch lease's fence, usable without its owner: refuses once the lease is let go.
struct BranchFence(Arc<Inner>);

impl BranchFence {
    fn let_go(&self) -> Result<(), LeaseLost> {
        if self.0.let_go.load(Ordering::SeqCst) {
            return Err(LeaseLost::lost(
                LostKind::LetGo,
                "this server let the branch's lease go",
            ));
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
