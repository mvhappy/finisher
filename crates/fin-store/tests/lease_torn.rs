//! #55: a torn `lease.json` of the holder's own making, and (folded-in #56) the first record
//! published without hard links, crash-safe (spec §3.5 "Files", "Heartbeat and fencing");
//! (folded-in #57) our own claim that landed while reporting an error.
//!
//! Every test uses a [`FakeClock`], as `tests/lease.rs` does.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fin_store::lease::ServerLock;
use fin_store::lease::claim::{self, claim_name};
use fin_store::lease::record::{self, LeaseRecord};
use fin_store::lease::{
    Contender, FakeClock, Lease, LeaseState, Params, busy_renames_for_test,
    claim_lands_failing_for_test, crash_after_placeholder_for_test, deny_claim_creates_for_test,
    no_hard_links_for_test, refuse_rename_for_test, renames_for_test, tear_record_writes_for_test,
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
            LeaseState::Lost { reason, .. } => assert!(reason.contains("self-fenced"), "{reason}"),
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
        Err(LeaseState::Lost { reason, .. }) => assert!(reason.contains("lease.json"), "{reason}"),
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
    let (t, dir) = folder();
    let c = FakeClock::new();
    claim_lands_failing_for_test(&dir);
    let a = Contender::new(&dir, A, "holder a", local(&c))
        .with_server_lock(server_lock(&t))
        .try_acquire()
        .unwrap();
    assert_eq!(a.epoch(), 1);
    assert_eq!(claims(&dir), [1]);
    assert_eq!(read_record(&dir).unwrap().server_id, A);
    assert_eq!(a.check(), Ok(1));
}

fn server_lock(t: &TempDir) -> ServerLock {
    ServerLock {
        path: t.path().join("lease.lock"),
        shortcut: true,
    }
}

/// Forward fix (a): without the server-data lock (none configured, or it could not be
/// taken), nothing proves no other acquisition under our id runs, so a landed claim of ours
/// found on the retry is not adopted: the acquisition backs off, as before #57.
#[test]
fn our_landed_claim_is_not_adopted_without_the_server_lock() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    claim_lands_failing_for_test(&dir);
    let (holder, epoch) = held_elsewhere(Lease::acquire(&dir, A, "holder a", local(&c)));
    assert_eq!(epoch, 1);
    assert!(holder.contains("this server"), "{holder}");
    assert!(!dir.join("lease.json").exists());
}

/// Forward fix (a), the lock it relies on: what serialises acquisitions under one id is the
/// server-data lock (the lease registry tracks only running and stopped leases, not
/// acquisitions in progress): while another acquisition (here: another process, the test)
/// holds it, an acquisition backs off before it claims anything. (This back-off predates the
/// fix; the test pins it.)
#[test]
fn an_acquisition_in_progress_holds_others_of_this_server_off() {
    let (t, dir) = folder();
    let c = FakeClock::new();
    let lock = server_lock(&t);
    let held = fs::File::create(&lock.path).unwrap();
    held.try_lock().unwrap();
    let (holder, _) = held_elsewhere(
        Contender::new(&dir, A, "holder a", local(&c))
            .with_server_lock(lock.clone())
            .try_acquire(),
    );
    assert!(holder.contains("another process"), "{holder}");
    assert_eq!(claims(&dir), Vec::<u64>::new(), "nothing claimed");
    drop(held);
    let a = Contender::new(&dir, A, "holder a", local(&c))
        .with_server_lock(lock)
        .try_acquire()
        .unwrap();
    assert_eq!(a.epoch(), 1);
}

/// A lock on server data on network or sync storage proves nothing (`shortcut` off): our
/// landed claim is not adopted there either, though the lock was taken.
#[test]
fn our_landed_claim_is_not_adopted_when_the_lock_proves_nothing() {
    let (t, dir) = folder();
    let c = FakeClock::new();
    claim_lands_failing_for_test(&dir);
    let lock = ServerLock {
        shortcut: false,
        ..server_lock(&t)
    };
    let (holder, epoch) = held_elsewhere(
        Contender::new(&dir, A, "holder a", local(&c))
            .with_server_lock(lock)
            .try_acquire(),
    );
    assert_eq!(epoch, 1);
    assert!(holder.contains("this server"), "{holder}");
    assert!(!dir.join("lease.json").exists());
}

/// Forward fix (c): a rename failing while the file is busy (Windows' sharing violation, while
/// another process holds `lease.json` open) is transient and tried again: two failures, then
/// it goes through. A refusal (Unix `EACCES`, a share that will not rename over a file) falls
/// back to writing in place at once, without retries.
#[test]
fn a_busy_rename_is_retried_and_a_refused_one_falls_back_at_once() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    no_hard_links_for_test(&dir);
    busy_renames_for_test(&dir, 2);
    let a = acquire(&dir, A, local(&c));
    assert_eq!(renames_for_test(&dir), 3);
    assert_eq!(read_record(&dir).unwrap().server_id, A);
    assert_eq!(a.check(), Ok(1));

    let (_t2, dir) = folder();
    no_hard_links_for_test(&dir);
    refuse_rename_for_test(&dir);
    let a = acquire(&dir, A, local(&c));
    assert_eq!(renames_for_test(&dir), 1);
    assert_eq!(read_record(&dir).unwrap().server_id, A);
    assert_eq!(temps(&dir), 0);
    drop(a);
}

fn held_elsewhere(r: Result<Lease, LeaseState>) -> (String, u64) {
    match r {
        Err(LeaseState::HeldElsewhere { holder, epoch, .. }) => (holder, epoch),
        Err(other) => panic!("expected HeldElsewhere, got {other:?}"),
        Ok(l) => panic!("expected HeldElsewhere, acquired epoch {}", l.epoch()),
    }
}

/// Review F1: after a write of ours failed, a torn record that is **not** ours (another
/// server's record cut short, its claim hidden from our listing as Windows hides a new one for
/// up to 9.9 s) is never written over, though no claim above ours is visible.
#[test]
fn a_torn_record_not_ours_is_not_rewritten() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = acquire(&dir, A, local(&c));
    tear_record_writes_for_test(&dir, 1, true);
    c.advance(s(5));
    eventually("the torn beat", || a.failed_heartbeats() == 1);
    // B's record at epoch 2 lands torn over ours; its claim is not visible.
    let mut theirs = record::encode(&LeaseRecord::new(B, 2, 0, "holder b", 0)).to_vec();
    theirs[40] ^= 0x01;
    fin_store::fsio::write_in_place(&dir.join("lease.json"), &theirs).unwrap();
    for _ in 0..3 {
        c.advance(s(1));
        let failed = a.failed_heartbeats();
        eventually("a failed beat", || a.failed_heartbeats() > failed);
    }
    assert_eq!(
        fs::read(dir.join("lease.json")).unwrap(),
        theirs,
        "never written over"
    );
    assert_eq!(a.heartbeats(), 0);
    c.advance(s(15));
    assert!(matches!(a.state(), LeaseState::Lost { .. }));
    assert_eq!(fs::read(dir.join("lease.json")).unwrap(), theirs);
}

/// An empty `lease.json` read by a beat (a short read, or a file emptied under us) is never
/// written over, even after a write of ours failed.
#[test]
fn an_empty_record_is_not_rewritten_by_a_beat() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = acquire(&dir, A, local(&c));
    tear_record_writes_for_test(&dir, 1, true);
    c.advance(s(5));
    eventually("the torn beat", || a.failed_heartbeats() == 1);
    fs::File::options()
        .write(true)
        .open(dir.join("lease.json"))
        .unwrap()
        .set_len(0)
        .unwrap();
    for _ in 0..3 {
        c.advance(s(1));
        let failed = a.failed_heartbeats();
        eventually("a failed beat", || a.failed_heartbeats() > failed);
    }
    assert_eq!(fs::read(dir.join("lease.json")).unwrap(), b"");
    assert_eq!(a.heartbeats(), 0);
}

/// Review F3: a claim name found taken on the **first** attempt is never adopted, even when
/// it names us (an earlier acquisition's, hidden from the listing as Windows hides a new one).
#[test]
fn a_taken_claim_on_the_first_attempt_is_backed_off_from() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    claim::hide_young_claims(&dir, s(60));
    fs::write(dir.join(claim_name(1)), A).unwrap();
    let (holder, epoch) = held_elsewhere(Lease::acquire(&dir, A, "holder a", local(&c)));
    assert_eq!(epoch, 1);
    assert!(holder.contains("earlier acquisition"), "{holder}");
    assert!(!dir.join("lease.json").exists());
}

/// Review F3: after a transient error, a claim found taken by **another** server is backed
/// off from (only our own id is the earlier attempt's landed create).
#[test]
fn a_taken_claim_of_another_server_after_a_transient_error_is_backed_off_from() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    claim::hide_young_claims(&dir, s(60));
    deny_claim_creates_for_test(&dir, 1);
    fs::write(dir.join(claim_name(1)), B).unwrap();
    let (holder, epoch) = held_elsewhere(Lease::acquire(&dir, A, "holder a", local(&c)));
    assert_eq!(epoch, 1);
    assert!(holder.contains("another server"), "{holder}");
    assert!(!dir.join("lease.json").exists());
}

/// Review F4: a share that refuses the rename over the empty name gets the record written into
/// it, both when the first record is published and when an empty one is taken over.
#[test]
fn a_refused_rename_falls_back_to_writing_in_place() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    no_hard_links_for_test(&dir);
    refuse_rename_for_test(&dir);
    let a = acquire(&dir, A, local(&c));
    assert_eq!(read_record(&dir).unwrap().server_id, A);
    assert_eq!(temps(&dir), 0);
    assert_eq!(a.check(), Ok(1));

    let (_t2, dir) = folder();
    let c = FakeClock::new();
    refuse_rename_for_test(&dir);
    fs::write(dir.join("lease.json"), b"").unwrap();
    let mut b = Contender::new(&dir, B, "holder b", local(&c));
    held_elsewhere(b.try_acquire());
    c.advance(s(46));
    held_elsewhere(b.try_acquire());
    c.advance(s(5));
    let l = b.try_acquire().unwrap();
    assert_eq!(read_record(&dir).unwrap().server_id, B);
    assert_eq!(temps(&dir), 0);
    assert_eq!(l.check(), Ok(l.epoch()));
}

/// Review F6: an acquirer that stalls between its checks and its write (here: a later
/// acquirer claims above it meanwhile) backs off after its read-back without trusting its
/// record, whichever way the record was written.
#[test]
fn a_stalled_acquirer_backs_off_from_a_claim_above_it() {
    for no_links in [false, true] {
        let (_t, dir) = folder();
        let c = FakeClock::new();
        if no_links {
            no_hard_links_for_test(&dir);
        }
        let mut a = Contender::new(&dir, A, "holder a", local(&c));
        a.after_write_for_test(|dir| {
            fs::write(dir.join(claim_name(2)), C).unwrap();
        });
        let (holder, epoch) = held_elsewhere(a.try_acquire());
        assert_eq!((holder.as_str(), epoch), (C, 2), "{no_links}");
        assert_eq!(claims(&dir), [2], "{no_links}: ours removed");
    }
}

/// Review of F1, for an acquisition: a torn read-back that is **not** ours (another server's
/// record landed in part, its claim hidden from our listing) is never written over; we back off.
#[test]
fn a_torn_read_back_not_ours_is_not_rewritten_by_an_acquisition() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let theirs = {
        let mut b = record::encode(&LeaseRecord::new(C, 2, 0, "holder c", 0)).to_vec();
        b[40] ^= 0x01;
        b
    };
    let written = theirs.clone();
    let mut a = Contender::new(&dir, A, "holder a", local(&c));
    a.after_write_for_test(move |dir| {
        claim::hide_young_claims(dir, s(60));
        fs::write(dir.join(claim_name(2)), C).unwrap();
        fin_store::fsio::write_in_place(&dir.join("lease.json"), &written).unwrap();
    });
    held_elsewhere(a.try_acquire());
    assert_eq!(
        fs::read(dir.join("lease.json")).unwrap(),
        theirs,
        "never written over"
    );
}
