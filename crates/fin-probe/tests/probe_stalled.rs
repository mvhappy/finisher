//! A permit held past `PERMIT_HOLD` stops counting (#218, readiness audit NODE-10): its holder is
//! taken as stalled in I/O on a dead mount (the native read cannot be cancelled), so the next
//! parse gets a permit instead of waiting for it; at most `STALLED_PERMITS` such holders are let
//! go, past which a waiter waits as before. A stalled holder that returns frees its place. Its own
//! binary: the hold and the wait are lowered for the whole process.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use fin_probe::{
    PROBE_PERMITS, STALLED_PERMITS, hold_permit_for_test, probe, set_permit_hold_for_test,
    set_permit_wait_for_test,
};

#[test]
fn a_stalled_holder_lets_go_of_its_permit_up_to_the_stalled_cap() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    std::fs::write(&path, b"\0\0\0\x10ftypisom\0\0\0\0").unwrap();
    set_permit_hold_for_test(Duration::from_millis(150));
    set_permit_wait_for_test(Duration::from_millis(2_000));

    // Every permit held, as parses stalled on a dead mount would hold them.
    let mut stalled: Vec<_> = (0..PROBE_PERMITS)
        .map(|_| hold_permit_for_test().unwrap())
        .collect();
    // A probe asked now waits only until the holders pass the hold, not the whole wait.
    let (tx, rx) = mpsc::channel();
    let p = path.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        tx.send((probe(&p), start.elapsed())).unwrap();
    });
    let (answer, waited) = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the waiter never answered");
    let e = answer.expect_err("an ftyp box alone is no media file");
    assert_ne!(e.code, "MEDIA_BUSY", "{e:?}");
    assert!(
        waited >= Duration::from_millis(100),
        "it waited for the hold: {waited:?}"
    );
    assert!(
        waited < Duration::from_millis(1_500),
        "it did not wait the whole wait: {waited:?}"
    );

    // Up to the cap, stalled holders are let go; past it a waiter waits the whole wait.
    while stalled.len() < PROBE_PERMITS + STALLED_PERMITS {
        stalled.push(hold_permit_for_test().unwrap());
    }
    std::thread::sleep(Duration::from_millis(200));
    set_permit_wait_for_test(Duration::from_millis(300));
    let start = Instant::now();
    let e = probe(&path).expect_err("every place is taken");
    assert_eq!(e.code, "MEDIA_BUSY", "{e:?}");
    assert_eq!(e.details["stalled"], PROBE_PERMITS + STALLED_PERMITS);
    assert!(start.elapsed() >= Duration::from_millis(290));

    // A stalled holder that returns frees its place.
    stalled.pop();
    let e = probe(&path).expect_err("an ftyp box alone is no media file");
    assert_ne!(e.code, "MEDIA_BUSY", "{e:?}");
}
