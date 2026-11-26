//! What a held branch lease lends its table (`super::held` module docs): [`Parts`], the mend
//! of its own torn record for the passes and its idle release for step 5, and [`Dropped`], a
//! lease let go, waiting in the table for its release.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use super::super::activity::Activity;
use super::super::clock::lock;
use super::super::registry;
use super::super::scheduler::{Idle, LetGo, Mend, Released};
use super::super::{LeaseLost, LostKind};
use super::held::{Inner, Status};
use super::ours::Ours;

/// A lease dropped while held, waiting in its table for its release (module docs).
pub(super) struct Dropped {
    pub(super) ours: Arc<Ours>,
    /// The lease's `io`: a pass's [`Mender`] may outlive the lease, mid-write, so the release
    /// waits for it (else the mend's held record lands over the release, with no entry left).
    pub(super) io: Arc<Mutex<()>>,
    /// Gone once neither the lease nor any fence of it remains.
    pub(super) lease: Weak<Inner>,
    /// The branch had rows not yet exported when the lease was dropped: its record is left
    /// unreleased.
    pub(super) unexported: bool,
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
        // The folder acquired not found: nothing is released (held until stale).
        match self.ours.site() {
            Some(site) => site.release(before_write),
            None => Released::NotOurs,
        }
    }
}

/// What a held lease lends its table: the repair of its own torn record for the passes (§3.5's
/// #55 exception, [`Ours::mend_held`]) and its idle release for step 5. It shares the lease's
/// parts, not the lease, so the table never ends up holding (and dropping) the last of a lease
/// or of itself.
pub(super) struct Parts {
    pub(super) ours: Arc<Ours>,
    pub(super) io: Arc<Mutex<()>>,
    pub(super) status: Arc<Mutex<Status>>,
    pub(super) let_go: Arc<AtomicBool>,
    pub(super) key: registry::Key,
    /// The branch's activity, handed at the acquisition (or by [`HeldLease::set_activity`]).
    pub(super) activity: Mutex<Activity>,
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
        let done = match self.ours.site() {
            Some(site) => site.release(before_write),
            None => Released::Retry,
        };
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
        self.ours
            .site_here()
            .is_some_and(|site| site.mend_held(seen, before_write))
    }

    fn here(&self) -> Option<bool> {
        match &self.ours.acquired {
            Some(a) => a.reaches(&self.ours.dot),
            None => Some(true),
        }
    }
}
