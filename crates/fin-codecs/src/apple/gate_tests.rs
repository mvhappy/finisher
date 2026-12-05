//! [`Kept`]'s own tests, hardware-independent: its keep policy and the serialised first ask.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;

use super::*;

/// The VM check is waited for a fixed 8 s (twice the gate encoder's own 4 s deadline), not the
/// encoder's scaled deadline: neither the QoS scale nor `FIN_TEST_HANG_SCALE` stretches it
/// (`tests/hang_scale.rs` checks that with a scale registered).
#[test]
fn the_check_is_bounded_by_a_fixed_deadline() {
    assert_eq!(check_config().hang_deadline(), Duration::from_secs(4));
    assert_eq!(vm_check_deadline(), Duration::from_secs(8));
    assert_eq!(vm_check_deadline(), check_config().hang_deadline() * 2);
}

/// Asks `gate` with a check that answers `answer`: the ask's answer and whether it checked.
fn ask(gate: &Kept, answer: Option<bool>) -> (bool, bool) {
    let mut checked = false;
    let yes = gate.ask(|| {
        checked = true;
        answer
    });
    (yes, checked)
}

#[test]
fn a_transient_failure_is_not_kept() {
    let gate = Kept::new();
    assert_eq!(ask(&gate, None), (false, true));
    assert_eq!(gate.kept(), None);
    assert_eq!(ask(&gate, Some(true)), (true, true));
}

#[test]
fn a_definite_answer_is_kept() {
    for yes in [true, false] {
        let gate = Kept::new();
        assert_eq!(ask(&gate, Some(yes)), (yes, true));
        assert_eq!(gate.kept(), Some(yes));
        assert_eq!(ask(&gate, Some(!yes)), (yes, false));
        assert_eq!(ask(&gate, None), (yes, false));
    }
}

#[test]
fn a_poisoned_lock_recovers() {
    let gate = Kept::new();
    let panicked = thread::scope(|s| {
        s.spawn(|| gate.ask(|| panic!("a check that panics")))
            .join()
            .is_err()
    });
    assert!(panicked);
    assert!(gate.first.is_poisoned());
    assert_eq!(gate.kept(), None);
    assert_eq!(ask(&gate, Some(false)), (false, true));
    assert_eq!(ask(&gate, Some(true)), (false, false));
}

/// Concurrent first askers make one check between them and all take its answer. The first
/// asker's check holds a latch the test owns; the test releases it only once every other asker
/// has found the gate's lock held (`Kept::waited`), so they are all waiting on that check, not
/// past it. Without the lock no asker ever waits, the bounded spin runs out, and the others each
/// check: the test fails either way, deterministically.
#[test]
fn concurrent_first_askers_make_one_check() {
    const ASKERS: usize = 4;
    let gate = Kept::new();
    let latch = Mutex::new(());
    let checks = AtomicUsize::new(0);
    let check = || {
        checks.fetch_add(1, Ordering::SeqCst);
        drop(latch.lock().unwrap_or_else(PoisonError::into_inner));
        Some(true)
    };
    let held = latch.lock().unwrap();
    let (answers, all_waited) = thread::scope(|s| {
        let first = s.spawn(|| gate.ask(check));
        let mut spins = 0u64;
        while checks.load(Ordering::SeqCst) == 0 && spins < 10_000_000 {
            thread::yield_now();
            spins += 1;
        }
        let others: Vec<_> = (1..ASKERS).map(|_| s.spawn(|| gate.ask(check))).collect();
        while gate.waited.load(Ordering::SeqCst) < ASKERS - 1 && spins < 10_000_000 {
            thread::yield_now();
            spins += 1;
        }
        let all_waited = gate.waited.load(Ordering::SeqCst) == ASKERS - 1;
        drop(held);
        let mut answers = vec![first.join().unwrap()];
        answers.extend(others.into_iter().map(|h| h.join().unwrap()));
        (answers, all_waited)
    });
    assert!(
        all_waited,
        "the other askers never waited on the first's check"
    );
    assert_eq!(checks.load(Ordering::SeqCst), 1);
    assert_eq!(answers, [true; ASKERS]);
}
