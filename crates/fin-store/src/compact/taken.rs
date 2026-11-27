//! The leases compaction runs take (`CompactState::taken`, U2 stage 3 Task 6) and when they
//! go: when the run ends, or at once when it cannot run (kept only across a run refused while
//! catching up, D2). A run lets go only of a lease nobody used since it took it: no use of
//! its activity since ([`Activity::uses`]; a hold is none, nor the gate opening), none a
//! session binds, none with rows unexported. One used meanwhile is the user's now: it is
//! idle-released as any. While any lease a run took stays held, the ordering rule's block
//! stays pending (D2): only a run that let go of all it took puts the gate back as it was.
//!
//! [`Activity::uses`]: crate::lease::activity::Activity::uses

use super::CompactFail;
use crate::tick::Gate;
use crate::{Store, StoreError};

/// Why the leases a run took go.
const RUN_OVER: &str = "released: the compaction run that took it is over";

/// A run's acquisitions at its start ([`Store::acquire_for_run`]), each recorded with its
/// uses then, before the pass that lifts the gate they armed ([`Store::lift_after_run`]): one
/// failing lets go of them and restores the gate as at the run's start (`gate`).
pub(super) fn take(
    store: &mut Store,
    steps: &[String],
    runs: impl FnOnce(&Store) -> bool,
    gate: Gate,
) -> Result<(), StoreError> {
    let taken = store.acquire_for_run(steps, runs);
    for b in &taken {
        let uses = store.ctl.activity(b).uses();
        store.compact.taken.insert(b.clone(), uses);
    }
    let mut lifted = Ok(());
    if !taken.is_empty() {
        lifted = super::hit(store, CompactFail::RunImportPass);
    }
    let lifted = lifted.and_then(|()| store.lift_after_run(&taken));
    if lifted.is_err() {
        let_go(store, gate);
    }
    lifted
}

/// The leases runs took that nobody used since (module docs), taken out of `taken`; every
/// other one is left to its idle release, and `keep` too.
fn unused(store: &mut Store, keep: impl Fn(&str) -> bool) -> Vec<String> {
    std::mem::take(&mut store.compact.taken)
        .into_iter()
        .filter(|(b, uses)| !keep(b) && store.ctl.activity(b).uses() == *uses)
        .map(|(b, _)| b)
        .collect()
}

/// A run that cannot run lets go of the leases runs took that nobody used since, and of the
/// ordering rule's block they armed (`gate`, as at its start), as a refused write does; but
/// only once every lease runs took is gone. One kept (used since, busy) was acquired with no
/// pass after it: the block stays pending on it until one ran (D2; the gate's flag on it too,
/// so it is not idle-released meanwhile).
pub(super) fn let_go(store: &mut Store, gate: Gate) {
    if store.compact.taken.is_empty() {
        return;
    }
    let all: Vec<String> = store.compact.taken.keys().cloned().collect();
    let go = unused(store, |_| false);
    store.release_taken_by(&go, RUN_OVER, true);
    if store.ctl.gate() != Gate::Open && !all.iter().any(|b| store.holds(b)) {
        store.ctl.set_gate(gate);
    }
}

/// The end of a run that started (also after an error, with the store): the leases runs took
/// that nobody used since go (another server's writes to a branch need not wait out its idle
/// window), but `main` after a run that did some work (it is idle-released as any). A run that
/// did nothing leaves no lease behind.
pub(super) fn end(store: &mut Store, worked: bool) {
    let go = unused(store, |b| worked && b == crate::MAIN);
    store.release_taken_by(&go, RUN_OVER, true);
}
