use std::time::{Duration, Instant};

use super::TrustStore;

/// Review (codex): the trust store's lock waited for ever, so a stalled holder held the host's
/// lifecycle lock with it. A wait is bounded and fails as `IO_ERROR {op: lock, reason: timedOut}`.
#[test]
fn a_held_store_lock_is_waited_for_only_so_long() {
    let dir = tempfile::tempdir().unwrap();
    let store = TrustStore::new(dir.path(), &"a".repeat(64)).unwrap();
    std::fs::create_dir_all(dir.path()).unwrap();
    let held = store.lock().unwrap();
    for shared in [false, true] {
        let started = Instant::now();
        let e = store
            .lock_within(Duration::from_millis(200), shared)
            .err()
            .expect("the lock is held elsewhere");
        assert!(started.elapsed() >= Duration::from_millis(200));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(e.code, "IO_ERROR");
        assert_eq!(e.details["op"], "lock");
        assert_eq!(e.details["reason"], "timedOut");
    }
    drop(held);
    assert!(store.lock_within(Duration::from_millis(200), false).is_ok());
}

#[test]
fn the_wait_is_named_and_bounded() {
    assert_eq!(super::STORE_LOCK_WAIT, Duration::from_secs(30));
}
