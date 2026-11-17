//! SYNC-8: on a sync folder, where the lease is only advisory, every write is a provider
//! upload (and a download on every other device). The holder beats once a minute, with the
//! rest of the timing scaled to keep its invariants, and a follower writes its probe file only
//! once an acquisition could proceed.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fin_store::lease::record;
use fin_store::lease::{Contender, FakeClock, Lease, LeaseState, Params};
use fin_store::storage_kind::StorageKind;
use tempfile::TempDir;

const A: &str = "servera";
const B: &str = "serverb";

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn folder() -> (TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(".finisher");
    fs::create_dir(&dir).unwrap();
    (tmp, dir)
}

fn sync_kind() -> StorageKind {
    StorageKind::Sync(fin_store::conflict_names::Provider::Dropbox)
}

fn sync(clock: &Arc<FakeClock>) -> Params {
    Params {
        clock: clock.clone(),
        poll: Duration::from_millis(2),
        ..Params::for_kind(sync_kind())
    }
}

fn beats(dir: &Path) -> u64 {
    record::decode(&fs::read(dir.join("lease.json")).unwrap())
        .unwrap()
        .heartbeat
}

/// Advances `clock` by `secs` in 1 s steps, giving the heartbeat thread time to run.
fn advance(clock: &FakeClock, secs: u64) {
    for _ in 0..secs {
        clock.advance(s(1));
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    let until = Instant::now() + s(3);
    while Instant::now() < until {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn sync_timing_beats_once_a_minute_and_keeps_the_invariants() {
    let p = Params::for_kind(sync_kind());
    assert_eq!(p.heartbeat, s(60));
    assert_eq!(p.self_fence, p.ttl * 2);
    assert!(
        p.self_fence >= p.heartbeat * 2,
        "a failed beat is retried before fencing"
    );
    assert!(
        p.stale_after > p.self_fence,
        "stale only once the holder fenced itself"
    );
    assert_eq!(p.min_unchanged, p.self_fence + p.heartbeat);
    assert_eq!(
        p.max_rtt,
        Duration::from_millis(2500),
        "a probe round trip, not TTL/4"
    );
    assert!(!p.auto_takeover);
    // Local and network storage keep the spec's 5 s heartbeat.
    for kind in [StorageKind::Local, StorageKind::Network] {
        let p = Params::for_kind(kind);
        assert_eq!((p.ttl, p.heartbeat, p.stale_after), (s(10), s(5), s(45)));
    }
}

#[test]
fn a_sync_holder_rewrites_lease_json_once_a_minute() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = Lease::acquire(&dir, A, "holder a", sync(&c)).unwrap();
    let first = beats(&dir);
    advance(&c, 50);
    assert_eq!(beats(&dir), first, "no beat within the minute");
    advance(&c, 11);
    eventually("the minute's beat", || beats(&dir) == first + 1);
    advance(&c, 30);
    assert_eq!(beats(&dir), first + 1);
    assert!(a.check().is_ok());
}

#[test]
fn a_sync_follower_writes_no_probe_while_the_holder_could_be_live() {
    let (_t, dir) = folder();
    let (h, o) = (FakeClock::new(), FakeClock::new());
    let _a = Lease::acquire(&dir, A, "holder a", sync(&h)).unwrap();
    let mut b = Contender::new(&dir, B, "holder b", sync(&o));
    let probe = dir.join(format!("lease.probe-{B}"));
    // Polls every 10 s for the time a live holder's record could look unchanged.
    for _ in 0..29 {
        assert!(matches!(
            b.try_acquire(),
            Err(LeaseState::HeldElsewhere { .. })
        ));
        o.advance(s(10));
    }
    assert!(!probe.exists(), "no upload per poll");
    // Unchanged long enough that staleness could be confirmed: it probes now.
    o.advance(s(20));
    assert!(b.try_acquire().is_err());
    assert!(probe.exists());
    o.advance(s(5));
    match b.try_acquire() {
        Err(LeaseState::Stale { epoch, .. }) => assert_eq!(epoch, 1),
        other => panic!("{:?}", other.map(|l| l.epoch())),
    }
    // A confirmed takeover probes whatever it saw (it stamps its record in server time).
    let mut c = Contender::new(&dir, "serverc", "holder c", sync(&o));
    assert_eq!(c.takeover(true).unwrap().epoch(), 2);
}
