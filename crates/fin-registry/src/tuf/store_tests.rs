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
            .expect_err("the lock is held elsewhere");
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

/// Review (codex): a committed generation without its targets read as "no targets", so a
/// registry's advisories read as none. A generation `current` names must be one `commit` writes.
#[test]
fn a_committed_generation_missing_a_file_it_was_written_with_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let store = TrustStore::new(dir.path(), &"b".repeat(64)).unwrap();
    let files: std::collections::BTreeMap<String, Vec<u8>> =
        ["timestamp.json", "snapshot.json", "targets.json"]
            .into_iter()
            .map(|n| (n.to_string(), b"{}".to_vec()))
            .collect();
    {
        let _lock = store.lock().unwrap();
        store.commit(&files).unwrap();
    }
    assert_eq!(store.current().unwrap().len(), 3);
    for name in ["targets.json", "snapshot.json"] {
        let p = store.dir().join("gen-1").join(name);
        let kept = std::fs::read(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        let e = store.current().expect_err("an incomplete generation");
        assert_eq!(e.code, "REGISTRY_INVALID");
        assert_eq!(e.details["reason"], "trustStore");
        std::fs::write(&p, kept).unwrap();
    }
    // A fast-forward recovery's generation (after an online-key rotation) has no timestamp and
    // snapshot; that is whole.
    for name in ["timestamp.json", "snapshot.json"] {
        std::fs::remove_file(store.dir().join("gen-1").join(name)).unwrap();
    }
    assert_eq!(store.current().unwrap().len(), 1);
    // A store that never committed a generation has none to read, which is not an error.
    let fresh = TrustStore::new(dir.path(), &"c".repeat(64)).unwrap();
    assert!(fresh.current().unwrap().is_empty());
}
