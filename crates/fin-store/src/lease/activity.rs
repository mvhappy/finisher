//! [`Activity`]: what the store tells a held lease about its branch, so the lease's table
//! releases it after its idle window (spec 4 §4.9.3 "Idle release"; U2 stage 3 Task 5).
//!
//! The window runs while the branch has no commit, no unexported row, no write in flight, no
//! bound session and no pending gate (the ordering rule's wait, D2). The store sets these on an
//! `Activity` it keeps per branch and hands it to every acquisition of the branch
//! ([`super::authority::Holder::with_activity`]; the restart shortcut asks for each branch's,
//! [`super::authority::FolderLeaseAuthority::restart_with`]), so no lease of the branch runs
//! without it; [`super::authority::HeldLease::set_activity`] replaces it on a held lease. The
//! lease's table only reads it, in memory, at every poll of its beat thread: the authority never
//! touches the database.
//!
//! The store's contract: a write marks itself in flight before its fence and stays marked
//! through its commit ([`super::authority::HeldLease::fence_write`] does both, so a store
//! cannot fence a write without marking it), and an export keeps the branch's rows marked
//! unexported ([`Activity::set_unexported`]) until its segment is written, so an idle release
//! (which runs its own fresh fence under the lease's I/O and looks at the activity again there)
//! never releases a lease a write or an export is still relying on.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The activity signal of one branch (module docs). Cheap to clone: clones share it, and are
/// equal (one signal); separately made ones never are.
#[derive(Clone, Default)]
pub struct Activity(Arc<Counters>);

impl PartialEq for Activity {
    fn eq(&self, other: &Activity) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Activity {}

#[derive(Default)]
struct Counters {
    /// Bumped by every event (a commit, a flag set or cleared, a guard taken or dropped).
    events: AtomicU64,
    in_flight: AtomicU64,
    bindings: AtomicU64,
    /// Maintenance holds ([`Activity::hold`]): no event, never busy.
    holds: AtomicU64,
    unexported: AtomicBool,
    gate_pending: AtomicBool,
    /// The events [`Activity::set_gate_pending`] bumped (no holder's work: [`Activity::uses`]).
    gate_flips: AtomicU64,
}

/// What a lease's table reads of an [`Activity`] at one poll ([`Activity::sample`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sample {
    /// Which activity (a lease handed another one starts its window again).
    which: usize,
    events: u64,
    /// Something keeps the lease now (a write in flight, a binding, unexported rows, a gate).
    pub busy: bool,
}

impl Activity {
    pub fn new() -> Activity {
        Activity::default()
    }

    fn bump(&self) {
        self.0.events.fetch_add(1, Ordering::SeqCst);
    }

    /// A commit landed on the branch: the window starts again.
    pub fn committed(&self) {
        self.bump();
    }

    /// Whether the branch has rows not yet exported (kept while it has).
    pub fn set_unexported(&self, unexported: bool) {
        if self.0.unexported.swap(unexported, Ordering::SeqCst) != unexported {
            self.bump();
        }
    }

    /// Whether the branch's ordering-rule gate is pending (kept while it is, D2).
    pub fn set_gate_pending(&self, pending: bool) {
        if self.0.gate_pending.swap(pending, Ordering::SeqCst) != pending {
            self.0.gate_flips.fetch_add(1, Ordering::SeqCst);
            self.bump();
        }
    }

    /// A write to the branch is in flight until the guard is dropped (taken before its fence).
    #[must_use = "the write counts as in flight only while the guard lives"]
    pub fn writing(&self) -> InFlight {
        self.0.in_flight.fetch_add(1, Ordering::SeqCst);
        self.bump();
        InFlight(self.clone())
    }

    /// A session is bound to the branch until the guard is dropped: the lease is kept while any
    /// binding lives (it is still lost by evidence or the self-fence).
    #[must_use = "the branch is bound only while the guard lives"]
    pub fn bind(&self) -> Binding {
        self.0.bindings.fetch_add(1, Ordering::SeqCst);
        self.bump();
        Binding(self.clone())
    }

    /// A maintenance step (a compaction run) relies on the lease until the guard is dropped: an
    /// idle release falling due meanwhile is put off to the next beat. A hold is no activity:
    /// taking or dropping it is no event and it never makes a sample busy, so the window runs on
    /// under it, and a run that does nothing (or only waits) keeps no lease past its window.
    #[must_use = "the lease is held for the step only while the guard lives"]
    pub fn hold(&self) -> Hold {
        self.0.holds.fetch_add(1, Ordering::SeqCst);
        Hold(self.clone())
    }

    /// The events of the holder's own work so far (a commit, a write, a binding, rows found
    /// unexported or exported), the gate's left out: equal at two times, nobody used the
    /// branch between them (a compaction run lets go only of such a lease).
    pub(crate) fn uses(&self) -> u64 {
        let flips = self.0.gate_flips.load(Ordering::SeqCst);
        self.0.events.load(Ordering::SeqCst).saturating_sub(flips)
    }

    /// Whether a maintenance hold lives ([`Activity::hold`]).
    pub(crate) fn held(&self) -> bool {
        self.0.holds.load(Ordering::SeqCst) > 0
    }

    /// Whether the branch has rows not yet exported ([`Activity::set_unexported`]).
    pub fn unexported(&self) -> bool {
        self.0.unexported.load(Ordering::SeqCst)
    }

    /// The bindings alive now.
    pub fn bindings(&self) -> u64 {
        self.0.bindings.load(Ordering::SeqCst)
    }

    pub(crate) fn sample(&self) -> Sample {
        let c = &self.0;
        // Read the events last: a flag changed after it bumps them, so a change racing this
        // read shows at the next sample.
        let busy = c.in_flight.load(Ordering::SeqCst) > 0
            || c.bindings.load(Ordering::SeqCst) > 0
            || c.unexported.load(Ordering::SeqCst)
            || c.gate_pending.load(Ordering::SeqCst);
        Sample {
            which: Arc::as_ptr(&self.0) as usize,
            events: c.events.load(Ordering::SeqCst),
            busy,
        }
    }
}

impl std::fmt::Debug for Activity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Activity")
            .field("sample", &self.sample())
            .finish()
    }
}

/// A write in flight ([`Activity::writing`]).
#[derive(Debug)]
pub struct InFlight(Activity);

/// A write's fence that passed, with the write marked in flight on the lease's activity since
/// before it ([`super::authority::HeldLease::fence_write`]): the store holds it through the
/// write's commit, so no idle release runs between the fence and the commit (the release's own
/// look at the activity, under the lease's I/O, finds the write).
#[derive(Debug)]
#[must_use = "the write counts as in flight only while the fence is held: hold it through the commit"]
pub struct WriteFence {
    epoch: u64,
    _in_flight: Option<InFlight>,
}

impl WriteFence {
    pub(crate) fn new(epoch: u64, in_flight: Option<InFlight>) -> WriteFence {
        WriteFence {
            epoch,
            _in_flight: in_flight,
        }
    }

    /// The epoch the fence passed at.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        (self.0).0.in_flight.fetch_sub(1, Ordering::SeqCst);
        self.0.bump();
    }
}

/// A bound session ([`Activity::bind`]).
#[derive(Debug)]
pub struct Binding(Activity);

impl Drop for Binding {
    fn drop(&mut self) {
        (self.0).0.bindings.fetch_sub(1, Ordering::SeqCst);
        self.0.bump();
    }
}

/// A maintenance hold ([`Activity::hold`]).
#[derive(Debug)]
pub struct Hold(Activity);

impl Drop for Hold {
    fn drop(&mut self) {
        (self.0).0.holds.fetch_sub(1, Ordering::SeqCst);
    }
}
