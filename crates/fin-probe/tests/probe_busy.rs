//! A parse waits for one of the process's permits at most `PERMIT_WAIT`, then answers a
//! retryable `MEDIA_BUSY` (audit-p review S3): the callers run on libuv's small thread pool, and
//! a permit holder stalled in I/O must not hold every waiter's thread with it. Its own binary:
//! the wait is lowered for the whole process.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use fin_probe::{PROBE_PERMITS, hold_permit_for_test, probe, set_permit_wait_for_test};

#[test]
fn a_waiter_gives_up_with_media_busy_and_a_freed_permit_serves_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    // An `ftyp` box alone: sniffed as media, so its probe parses (and needs a permit).
    std::fs::write(&path, b"\0\0\0\x10ftypisom\0\0\0\0").unwrap();
    set_permit_wait_for_test(Duration::from_millis(200));
    let held: Vec<_> = (0..PROBE_PERMITS)
        .map(|_| hold_permit_for_test().unwrap())
        .collect();

    let (tx, rx) = mpsc::channel();
    let p = path.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        tx.send((probe(&p), start.elapsed())).unwrap();
    });
    let (answer, waited) = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the waiter never answered: it still waits for a permit");
    let e = answer.expect_err("no permit was free");
    assert_eq!(e.code, "MEDIA_BUSY", "{e:?}");
    assert_eq!(e.details["permits"], PROBE_PERMITS);
    assert_eq!(e.details["waitedMs"], 200);
    assert!(e.details["path"].as_str().unwrap().ends_with("a.mp4"));
    assert!(e.fix.as_deref().is_some_and(|f| f.contains("try again")));
    assert!(waited >= Duration::from_millis(190), "{waited:?}");

    // Once a permit is free, the same probe parses (and this tiny file is refused as media).
    drop(held);
    let e = probe(&path).expect_err("an ftyp box alone is no media file");
    assert_ne!(e.code, "MEDIA_BUSY", "{e:?}");
}
