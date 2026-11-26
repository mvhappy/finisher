//! [`Activity`]: what the store tells a held lease about its branch, so the lease's table
//! releases it after its idle window (spec 4 §4.9.3 "Idle release"; U2 stage 3 Task 5).
//!
//! The window runs while the branch has no commit, no unexported row, no write in flight, no
//! bound session and no pending gate (the ordering rule's wait, D2). The store sets these on an
//! `Activity` it keeps per branch and hands each lease of the branch
//! ([`super::authority::HeldLease::set_activity`]); the lease's table only reads them, in
//! memory, at every poll of its beat thread: the authority never touches the database.
//!
//! The store's contract: a write marks itself in flight ([`Activity::writing`]) before its
//! fence, and an export keeps the branch's rows marked unexported until they are written, so
//! an idle release (which runs its own fresh fence under the lease's I/O and looks at the
//! activity again there) never releases a lease a write or an export is still relying on.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The activity signal of one branch (module docs). Cheap to clone: clones share it.
#[derive(Clone, Default)]
pub struct Activity(Arc<Counters>);

#[derive(Default)]
struct Counters {
    /// Bumped by every event (a commit, a flag set or cleared, a guard taken or dropped).
    events: AtomicU64,
    in_flight: AtomicU64,
    bindings: AtomicU64,
    unexported: AtomicBool,
    gate_pending: AtomicBool,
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
