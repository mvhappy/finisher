//! #55: a torn `lease.json` of the holder's own making, and (folded-in #56) the first record
//! published without hard links, crash-safe (spec §3.5 "Files", "Heartbeat and fencing");
//! (folded-in #57) our own claim that landed while reporting an error.
//!
//! Every test uses a [`FakeClock`], as `tests/lease.rs` does.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fin_store::lease::claim::{self, claim_name};
use fin_store::lease::record::{self, LeaseRecord};
use fin_store::lease::{
    Contender, FakeClock, Lease, LeaseState, Params, claim_lands_failing_for_test,
    crash_after_placeholder_for_test, no_hard_links_for_test, tear_record_writes_for_test,
};
use fin_store::storage_kind::StorageKind;
use tempfile::TempDir;

const A: &str = "servera";
const B: &str = "serverb";
const C: &str = "serverc";

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn folder() -> (TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(".finisher");
    fs::create_dir(&dir).unwrap();
    (tmp, dir)
}

fn local(clock: &Arc<FakeClock>) -> Params {
    Params {
        clock: clock.clone(),
        poll: Duration::from_millis(2),
        ..Params::for_kind(StorageKind::Local)
    }
}

fn acquire(dir: &Path, id: &str, p: Params) -> Lease {
    Lease::acquire(dir, id, &format!("holder {id}"), p).unwrap()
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

fn read_record(dir: &Path) -> Option<LeaseRecord> {
    record::decode(&fs::read(dir.join("lease.json")).unwrap())
}

fn temps(dir: &Path) -> usize {
    fs::read_dir(dir)
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            fin_store::names::is_temp(name.to_str().unwrap())
        })
        .count()
}

fn claims(dir: &Path) -> Vec<u64> {
    claim::list(dir).unwrap().iter().map(|c| c.epoch).collect()
}

/// A heartbeat write that fails and leaves our record torn: the next beat, finding no claim
/// above our epoch, writes our record over it, and the lease is kept (it used to fence itself
/// at the deadline, the folder then needing `takeover --confirm`).
#[test]
fn a_torn_own_record_is_rewritten_by_the_next_beat() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = acquire(&dir, A, local(&c));
    tear_record_writes_for_test(&dir, 1, true);
    c.advance(s(5));
    eventually("the torn beat", || a.failed_heartbeats() == 1);
    assert_eq!(read_record(&dir), None, "the failed write left it torn");
    assert_eq!(a.heartbeats(), 0);
    c.advance(s(1));
    eventually("the mending beat", || a.heartbeats() == 1);
    let r = read_record(&dir).expect("rewritten whole");
    assert_eq!((r.server_id.as_str(), r.epoch, r.heartbeat), (A, 1, 1));
    assert_eq!(a.check(), Ok(1));
    // Well past the self-fence deadline of the torn write: still held, still beating.
    for i in 2..=6 {
        c.advance(s(5));
        eventually("a heartbeat", || a.heartbeats() >= i);
    }
    assert_eq!(a.state(), LeaseState::Held { epoch: 1 });
}

/// A write that reports success but reads back torn is rewritten at once, in the same beat.
#[test]
fn a_torn_read_back_of_a_beat_is_rewritten_at_once() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = acquire(&dir, A, local(&c));
    tear_record_writes_for_test(&dir, 1, false);
    c.advance(s(5));
    eventually("a heartbeat", || a.heartbeats() == 1);
    assert_eq!(a.failed_heartbeats(), 0);
    assert_eq!(read_record(&dir).unwrap().heartbeat, 1);
    assert_eq!(a.check(), Ok(1));
}

/// With a claim above our epoch, someone else may be writing `lease.json`: our torn record is
/// left alone, and the holder fences itself at the deadline as before.
#[test]
fn a_torn_own_record_is_not_rewritten_beside_a_higher_claim() {
    for torn_fails in [true, false] {
        let (_t, dir) = folder();
        let c = FakeClock::new();
        let a = acquire(&dir, A, local(&c));
        // Twice: the beat's write and, when it reports success, its rewrite of the read-back.
        tear_record_writes_for_test(&dir, 2, torn_fails);
        fs::write(dir.join(claim_name(2)), C).unwrap();
        // An old claim (an acquirer that crashed long ago) does not lose the lease, but it
        // still forbids writing over a record we cannot read.
        fs::File::options()
            .write(true)
            .open(dir.join(claim_name(2)))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - s(100))
            .unwrap();
        c.advance(s(5));
        eventually("the torn beat", || a.failed_heartbeats() == 1);
        let torn = fs::read(dir.join("lease.json")).unwrap();
        assert_eq!(record::decode(&torn), None, "{torn_fails}");
        for _ in 0..3 {
            c.advance(s(1));
            let failed = a.failed_heartbeats();
            eventually("a failed beat", || a.failed_heartbeats() > failed);
        }
        assert_eq!(a.heartbeats(), 0, "{torn_fails}");
        assert_eq!(
            fs::read(dir.join("lease.json")).unwrap(),
            torn,
            "never written over"
        );
        c.advance(s(15));
        match a.state() {
            LeaseState::Lost { reason } => assert!(reason.contains("self-fenced"), "{reason}"),
            other => panic!("{torn_fails}: {other:?}"),
        }
        assert_eq!(fs::read(dir.join("lease.json")).unwrap(), torn);
    }
}

/// Damage the holder did not cause (no write of ours failed) is still never written over.
#[test]
fn a_record_damaged_by_someone_else_is_not_rewritten() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = acquire(&dir, A, local(&c));
    let path = dir.join("lease.json");
    let mut bytes = fs::read(&path).unwrap();
    bytes[20] ^= 0x20;
    fin_store::fsio::write_in_place(&path, &bytes).unwrap();
    c.advance(s(5));
    eventually("a failed beat", || a.failed_heartbeats() >= 1);
    c.advance(s(15));
    assert!(matches!(a.state(), LeaseState::Lost { .. }));
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

/// Without hard links the first record is named by `create_new` (empty) and the staged record
/// renamed over it: a crash between leaves an empty `lease.json`, never a short record. That
/// is held by the crashed acquirer's claim and taken over automatically once stale, without
/// `takeover --confirm`.
#[test]
fn a_crash_after_naming_the_first_record_is_taken_over_once_stale() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    no_hard_links_for_test(&dir);
    claim::keep_backed_off_claims_for_test(&dir);
    crash_after_placeholder_for_test(&dir);
    match Lease::acquire(&dir, A, "holder a", local(&c)) {
        Err(LeaseState::Lost { reason }) => assert!(reason.contains("lease.json"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        fs::read(dir.join("lease.json")).unwrap(),
        b"",
        "an empty name"
    );
    assert_eq!(claims(&dir), [1]);
    let mut b = Contender::new(&dir, B, "holder b", local(&c));
    match b.try_acquire() {
        Err(LeaseState::HeldElsewhere { holder, epoch, .. }) => {
            assert_eq!((holder.as_str(), epoch), (A, 1));
        }
        other => panic!("{other:?}"),
    }
    c.advance(s(46));
    assert!(matches!(
        b.try_acquire(),
        Err(LeaseState::HeldElsewhere { .. })
    ));
    c.advance(s(5));
    let l = b.try_acquire().unwrap();
    assert_eq!(l.epoch(), 2);
    assert_eq!(read_record(&dir).unwrap().server_id, B);
    assert_eq!(temps(&dir), 0);
    assert_eq!(l.check(), Ok(2));
}

/// An empty `lease.json` without any claim (its claim hidden, say, by Windows' readdir lag) is
/// a publish possibly in progress: held, aged by its own mtime, not free at once.
#[test]
fn an_empty_record_without_claims_is_aged_by_itself() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    fs::write(dir.join("lease.json"), b"").unwrap();
    let mut b = Contender::new(&dir, B, "holder b", local(&c));
    assert!(matches!(
        b.try_acquire(),
        Err(LeaseState::HeldElsewhere { .. })
    ));
    c.advance(s(46));
    assert!(matches!(
        b.try_acquire(),
        Err(LeaseState::HeldElsewhere { .. })
    ));
    c.advance(s(5));
    let l = b.try_acquire().unwrap();
    assert_eq!(l.epoch(), 1);
    assert_eq!(read_record(&dir).unwrap().server_id, B);
}

/// The fallback publish itself still works and leaves nothing behind.
#[test]
fn without_hard_links_the_first_record_is_renamed_over_its_name() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    no_hard_links_for_test(&dir);
    let a = acquire(&dir, A, local(&c));
    assert_eq!(a.epoch(), 1);
    assert_eq!(read_record(&dir).unwrap().server_id, A);
    assert_eq!(temps(&dir), 0);
    c.advance(s(5));
    eventually("a heartbeat", || a.heartbeats() == 1);
    assert_eq!(a.check(), Ok(1));
}

/// A claim whose `create_new` landed but reported a transient error (a lost reply): the retry
/// finds the name taken by our own server id and keeps it, instead of backing off and leaving
/// an orphan claim of ours that would hold every acquisition off for 45 s.
#[test]
fn our_claim_that_landed_with_an_error_is_kept() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    claim_lands_failing_for_test(&dir);
    let a = acquire(&dir, A, local(&c));
    assert_eq!(a.epoch(), 1);
    assert_eq!(claims(&dir), [1]);
    assert_eq!(read_record(&dir).unwrap().server_id, A);
    assert_eq!(a.check(), Ok(1));
}
