//! A branch's acquisition mechanics (spec §3.5 "Claims and epochs", "Staleness", carried over
//! per branch by §4.9.3): exclusive claims and their races, rival claims in progress, the
//! record's publish (hard link, or the empty name renamed over or written into), its read-back,
//! claim creates that fail or land with an error, staleness evidence, and a sync follower's
//! probes. Ported from the project lease's suites (`lease`, `lease_torn`, `lease_sync`) when
//! that lease went (U2 stage 3 Task 5a review).
//!
//! On a temp folder with a [`FakeClock`]: the monotonic clock moves only when a test advances
//! it, and server time (real mtimes) moves with it. Another server is simulated by writing its
//! files ([`put_record`], [`put_claim`]), stamped in the observer's server time.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use fin_store::lease::branch::{BranchContender, BranchLease};
use fin_store::lease::names::{self, Claims};
use fin_store::lease::record::{self, BranchRecord};
use fin_store::lease::{
    FakeClock, LeaseState, Params, ServerClock, busy_renames_for_test, claim,
    claim_lands_failing_for_test, crash_after_placeholder_for_test,
    crash_before_publishing_record_for_test, deny_claim_creates_for_test, no_hard_links_for_test,
    refuse_rename_for_test, renames_for_test,
};
use fin_store::storage_kind::StorageKind;
use tempfile::TempDir;

const PROJECT: &str = "01jprojectprojectprojectpr";
const ME: &str = "01jserveraserveraserveraaa";
const OTHER: &str = "01jserverbserverbserverbbb";
const THIRD: &str = "01jservercservercservercc";
const FOURTH: &str = "01jserverdserverdserverdd";
const FIFTH: &str = "01jservereservereserveree";
const RUN_A: &str = "01jrunarunarunarunarunaaaa";
const RUN_B: &str = "01jrunbrunbrunbrunbrunbbbb";

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn hash(server: &str) -> String {
    names::own_id(PROJECT, server)
}

fn folder() -> (TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dot = tmp.path().join(".finisher");
    fs::create_dir_all(dot.join(names::LEASES_DIR)).unwrap();
    (tmp, dot)
}

fn params(kind: StorageKind, clock: &Arc<FakeClock>) -> Params {
    Params {
        clock: clock.clone(),
        poll: Duration::from_millis(2),
        ..Params::for_kind(kind)
    }
}

fn local(c: &Arc<FakeClock>) -> Params {
    params(StorageKind::Local, c)
}

fn sync(c: &Arc<FakeClock>) -> Params {
    params(
        StorageKind::Sync(fin_store::conflict_names::Provider::Dropbox),
        c,
    )
}

fn contender(dot: &Path, server: &str, p: Params) -> BranchContender {
    let run = if server == ME { RUN_A } else { RUN_B };
    BranchContender::new(dot, PROJECT, "main", server, p).with_run(run)
}

fn server_now(dot: &Path, c: &Arc<FakeClock>) -> i64 {
    let mut clock = ServerClock::new(dot, "testprobe", c.clone());
    clock.probe().unwrap().sample.server_ms
}

fn leases(dot: &Path) -> PathBuf {
    dot.join(names::LEASES_DIR)
}

fn record_path(dot: &Path) -> PathBuf {
    leases(dot).join(names::branch_record("main"))
}

/// `main`'s record as server `server`'s acquisition at `epoch` would write it (no beat: it is
/// judged by this stamp).
fn put_record(dot: &Path, server: &str, epoch: u64, stamp: i64) {
    let r = BranchRecord::new(&hash(server), RUN_B, epoch, &hash(server), stamp);
    fin_store::fsio::write_in_place_or_create(&record_path(dot), &record::encode_branch(&r))
        .unwrap();
}

fn read_record(dot: &Path) -> BranchRecord {
    record::decode_branch(&fs::read(record_path(dot)).unwrap()).expect("a valid v4 record")
}

fn put_claim(dot: &Path, epoch: u64, server: &str) {
    fs::write(claim_path(dot, epoch), hash(server)).unwrap();
}

fn claim_path(dot: &Path, epoch: u64) -> PathBuf {
    leases(dot).join(names::branch_claim("main", epoch))
}

/// Sets `path`'s mtime `secs` from now (negative: in the past).
fn age(path: &Path, secs: i64) {
    let now = std::time::SystemTime::now();
    let t = if secs >= 0 {
        now + s(secs.unsigned_abs())
    } else {
        now - s(secs.unsigned_abs())
    };
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

fn claims(dot: &Path) -> Vec<u64> {
    let mut v: Vec<u64> = fs::read_dir(leases(dot))
        .unwrap()
        .filter_map(|e| Claims::Branch("main").parse(e.unwrap().file_name().to_str()?))
        .collect();
    v.sort_unstable();
    v
}

/// `.~fin-*.tmp` files directly in `leases/`.
fn temps(dot: &Path) -> usize {
    fs::read_dir(leases(dot))
        .unwrap()
        .filter(|e| fin_store::names::is_temp(e.as_ref().unwrap().file_name().to_str().unwrap()))
        .count()
}

fn held_elsewhere(r: Result<BranchLease, LeaseState>) -> (String, u64) {
    match r {
        Err(LeaseState::HeldElsewhere { holder, epoch, .. }) => (holder, epoch),
        Err(other) => panic!("expected HeldElsewhere, got {other:?}"),
        Ok(l) => panic!("expected HeldElsewhere, acquired epoch {}", l.epoch()),
    }
}

fn lost_reason(r: Result<BranchLease, LeaseState>) -> String {
    match r {
        Err(LeaseState::Lost { reason, .. }) => reason,
        Err(other) => panic!("expected Lost, got {other:?}"),
        Ok(l) => panic!("expected Lost, acquired epoch {}", l.epoch()),
    }
}

/// A holder whose last stamp is `secs_ago` old and that never beats (dead).
fn dead_holder(dot: &Path, c: &Arc<FakeClock>, epoch: u64, secs_ago: i64) {
    put_record(dot, OTHER, epoch, server_now(dot, c) - secs_ago * 1000);
}

/// Looks every 5 s until a lease already stale is confirmed so and taken: unchanged for 25 s
/// (`Params::min_unchanged`) and stale 5 s apart.
fn take_dead(k: &mut BranchContender, c: &Arc<FakeClock>) -> BranchLease {
    held_elsewhere(k.try_acquire());
    for _ in 0..8 {
        c.advance(s(5));
        match k.try_acquire() {
            Ok(l) => return l,
            r => drop(held_elsewhere(r)),
        }
    }
    panic!("never confirmed stale");
}

/// A lease fresh at the first look: stale 46 s on, confirmed 5 s later, then taken.
fn take_stale(k: &mut BranchContender, c: &Arc<FakeClock>) -> BranchLease {
    held_elsewhere(k.try_acquire());
    c.advance(s(46));
    held_elsewhere(k.try_acquire());
    c.advance(s(5));
    k.try_acquire().unwrap()
}

// --- claims --------------------------------------------------------------------------------

#[test]
fn a_claim_name_is_exclusive_and_epochs_are_unique() {
    let tmp = tempfile::tempdir().unwrap();
    for round in 0..200 {
        let dir = tmp.path().join(format!("r{round}"));
        fs::create_dir(&dir).unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let handles: Vec<_> = [hash(ME), hash(OTHER)]
            .into_iter()
            .map(|id| {
                let (dir, barrier) = (dir.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    claim::claim_next_in(&dir, Claims::Branch("main"), 0, &id)
                })
            })
            .collect();
        let got: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let won: Vec<_> = got.iter().filter_map(|r| r.as_ref().ok()).collect();
        assert_eq!(won.len(), 1, "round {round}: {got:?}");
        assert_eq!(won[0].epoch, 1);
        let lost = got.iter().find_map(|r| r.as_ref().err()).unwrap();
        assert_eq!(lost.kind(), std::io::ErrorKind::AlreadyExists);
    }
}

#[test]
fn two_contenders_racing_never_both_hold() {
    let c = FakeClock::new();
    let tmp = tempfile::tempdir().unwrap();
    let mut held = 0;
    for round in 0..100 {
        let dot = tmp.path().join(format!("r{round}")).join(".finisher");
        fs::create_dir_all(leases(&dot)).unwrap();
        // Half the rounds hide fresh claims from listings, as Windows does for up to 9.9 s.
        if round % 2 == 1 {
            claim::hide_young_claims(&leases(&dot), s(5));
        }
        let barrier = Arc::new(Barrier::new(2));
        let handles: Vec<_> = [ME, OTHER]
            .into_iter()
            .map(|id| {
                let (dot, barrier, c) = (dot.clone(), barrier.clone(), c.clone());
                std::thread::spawn(move || {
                    let mut x = contender(&dot, id, local(&c));
                    barrier.wait();
                    x.try_acquire().ok()
                })
            })
            .collect();
        let won: Vec<BranchLease> = handles
            .into_iter()
            .filter_map(|h| h.join().unwrap())
            .collect();
        let valid: Vec<&BranchLease> = won.iter().filter(|l| l.check().is_ok()).collect();
        assert!(valid.len() <= 1, "round {round}: {won:?}");
        if let [l] = valid.as_slice() {
            assert_eq!(read_record(&dot).epoch, l.epoch(), "round {round}");
            held += 1;
        }
    }
    assert!(held > 60, "a winner in most rounds: {held}");
}

#[test]
fn many_contenders_confirming_together_never_fence_the_winner() {
    let tmp = tempfile::tempdir().unwrap();
    for round in 0..20 {
        let dot = tmp.path().join(format!("r{round}")).join(".finisher");
        fs::create_dir_all(leases(&dot)).unwrap();
        if round % 2 == 1 {
            claim::hide_young_claims(&leases(&dot), s(5));
        }
        // A loser's clean-up that never happens (it crashed, or its delete is slow).
        claim::keep_backed_off_claims_for_test(&leases(&dot));
        let c = FakeClock::new();
        // A holder that died 100 s ago; the clock then moves only 26 s, so claims made during
        // the race are seen as young.
        put_claim(&dot, 1, OTHER);
        dead_holder(&dot, &c, 1, 100);
        let mut cs: Vec<BranchContender> = [ME, THIRD, FOURTH, FIFTH]
            .iter()
            .map(|id| contender(&dot, id, local(&c)))
            .collect();
        for x in &mut cs {
            held_elsewhere(x.try_acquire()); // the first stale round
        }
        c.advance(s(26));
        let barrier = Arc::new(Barrier::new(cs.len()));
        let handles: Vec<_> = cs
            .into_iter()
            .map(|mut x| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    x.try_acquire().ok()
                })
            })
            .collect();
        let won: Vec<BranchLease> = handles
            .into_iter()
            .filter_map(|h| h.join().unwrap())
            .collect();
        assert_eq!(won.len(), 1, "round {round}: one winner");
        assert_eq!(
            won[0].check(),
            Ok(2),
            "round {round}: not fenced by the losers"
        );
        let left = claims(&dot);
        assert!(
            left.contains(&2) && left.iter().all(|e| *e <= 2),
            "round {round}: the losers created nothing: {left:?}"
        );
    }
}

#[test]
fn a_missing_record_with_a_claim_is_held_until_the_claim_goes_stale() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    put_claim(&dot, 3, OTHER);
    let mut k = contender(&dot, ME, local(&c));
    let (holder, epoch) = held_elsewhere(k.try_acquire());
    assert_eq!((holder, epoch), (hash(OTHER), 3));
    assert!(!record_path(&dot).exists(), "never created behind a claim");
    c.advance(s(46));
    held_elsewhere(k.try_acquire());
    c.advance(s(5));
    assert_eq!(k.try_acquire().unwrap().epoch(), 4);
    assert_eq!(claims(&dot), [4]);
}

#[test]
fn old_claims_are_deleted_after_an_acquisition() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    put_claim(&dot, 1, OTHER);
    put_claim(&dot, 2, OTHER);
    dead_holder(&dot, &c, 2, 100);
    let l = take_dead(&mut contender(&dot, ME, local(&c)), &c);
    assert_eq!(l.epoch(), 3);
    assert_eq!(claims(&dot), [3]);
}

#[test]
fn a_rival_claim_in_progress_is_backed_off_from() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    put_claim(&dot, 1, OTHER);
    dead_holder(&dot, &c, 1, 100);
    let mut k = contender(&dot, ME, local(&c));
    held_elsewhere(k.try_acquire());
    // A third server claimed epoch 2 a moment ago (in our server time) and is about to write
    // the record: whatever our evidence says, we back off for it.
    put_claim(&dot, 2, THIRD);
    age(&claim_path(&dot, 2), 60);
    let mut rival = false;
    for _ in 0..8 {
        c.advance(s(5));
        let (_, epoch) = held_elsewhere(k.try_acquire());
        rival |= epoch == 2;
    }
    assert!(rival, "backed off for the claim in progress");
    assert_eq!(read_record(&dot).server_id, hash(OTHER), "nothing written");
    assert_eq!(claims(&dot), [1, 2], "no claim left behind");
}

#[test]
fn rival_claims_are_aged_only_by_a_timely_probe() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    // A released record (free), and a claim above it written 100 s ago: an acquirer that
    // crashed.
    let mut r = BranchRecord::new(&hash(OTHER), RUN_B, 1, &hash(OTHER), server_now(&dot, &c));
    r.released = true;
    fin_store::fsio::write_in_place_or_create(&record_path(&dot), &record::encode_branch(&r))
        .unwrap();
    put_claim(&dot, 5, THIRD);
    age(&claim_path(&dot, 5), -100);
    // A slow probe cannot tell its age: it is taken as young.
    c.set_step(s(3));
    held_elsewhere(contender(&dot, ME, local(&c)).try_acquire());
    c.set_step(Duration::ZERO);
    assert_eq!(
        contender(&dot, ME, local(&c))
            .try_acquire()
            .unwrap()
            .epoch(),
        6
    );
}

#[test]
fn an_old_claim_above_a_held_epoch_is_ignored_but_its_record_is_not() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let l = contender(&dot, ME, local(&c)).try_acquire().unwrap();
    let t = l.scheduler().clone();
    assert!(
        t.wait_attempts(1) >= 1,
        "the first beat: the table knows server time"
    );
    // An acquirer that crashed 100 s ago, right after claiming.
    put_claim(&dot, 2, THIRD);
    age(&claim_path(&dot, 2), -100);
    let n = t.beats();
    c.advance(s(5));
    assert!(t.wait_attempts(n + 1) > n);
    assert_eq!(t.beats(), n + 1, "the beat's pass held it");
    assert_eq!(l.check(), Ok(1));
    // Its late record write is still caught by the record compare.
    put_record(&dot, THIRD, 2, server_now(&dot, &c));
    assert!(l.check().is_err());
}

// --- claim creates that fail -----------------------------------------------------------------

#[test]
fn a_claim_name_pending_deletion_is_retried() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    deny_claim_creates_for_test(&leases(&dot), 3);
    let l = contender(&dot, ME, local(&c)).try_acquire().unwrap();
    assert_eq!(l.epoch(), 1);
    assert_eq!(claims(&dot), [1]);
    assert_eq!(l.check(), Ok(1));
}

#[test]
fn a_claim_denied_past_the_retries_is_tried_again_later() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    deny_claim_creates_for_test(&leases(&dot), 61);
    let reason = lost_reason(contender(&dot, ME, local(&c)).try_acquire());
    assert!(reason.contains("claim"), "{reason}");
    assert!(claims(&dot).is_empty());
    assert!(!record_path(&dot).exists());
    assert_eq!(
        contender(&dot, ME, local(&c))
            .try_acquire()
            .unwrap()
            .epoch(),
        1
    );
}

#[test]
fn retrying_a_denied_claim_never_takes_anothers_name() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    claim::hide_young_claims(&leases(&dot), s(60));
    put_claim(&dot, 1, OTHER);
    deny_claim_creates_for_test(&leases(&dot), 2);
    let (_, epoch) = held_elsewhere(contender(&dot, ME, local(&c)).try_acquire());
    assert_eq!(epoch, 1);
    assert_eq!(
        fs::read_to_string(claim_path(&dot, 1)).unwrap(),
        hash(OTHER)
    );
    assert!(!record_path(&dot).exists());
}

#[test]
fn a_taken_claim_on_the_first_attempt_is_backed_off_from() {
    for (server, says) in [(ME, "earlier acquisition"), (OTHER, "another server")] {
        let (_t, dot) = folder();
        let c = FakeClock::new();
        claim::hide_young_claims(&leases(&dot), s(60));
        put_claim(&dot, 1, server);
        let (holder, epoch) = held_elsewhere(contender(&dot, ME, local(&c)).try_acquire());
        assert_eq!(epoch, 1);
        assert!(holder.contains(says), "{holder}");
        assert!(!record_path(&dot).exists());
    }
}

/// A branch claim is never adopted (no server-data lock proves no other acquirer of our id):
/// one whose create landed but reported an error is backed off from, and holds acquisitions
/// off only until it goes stale.
#[test]
fn our_claim_that_landed_with_an_error_is_backed_off_from_until_stale() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    claim::keep_backed_off_claims_for_test(&leases(&dot));
    claim_lands_failing_for_test(&leases(&dot));
    let mut k = contender(&dot, ME, local(&c));
    let (holder, epoch) = held_elsewhere(k.try_acquire());
    assert!(holder.contains("earlier acquisition"), "{holder}");
    assert_eq!(epoch, 1);
    assert_eq!(claims(&dot), [1]);
    assert!(!record_path(&dot).exists());
    c.advance(s(46));
    let l = take_dead(&mut k, &c);
    assert_eq!(l.epoch(), 2);
    assert_eq!(l.check(), Ok(2));
}

// --- the record's publish and read-back ------------------------------------------------------

#[test]
fn without_hard_links_the_first_record_is_renamed_over_its_name() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    no_hard_links_for_test(&leases(&dot));
    let l = contender(&dot, ME, local(&c)).try_acquire().unwrap();
    assert_eq!(l.epoch(), 1);
    assert_eq!(read_record(&dot).server_id, hash(ME));
    assert_eq!(temps(&dot), 0, "the staged temp file is removed");
    assert_eq!(l.check(), Ok(1));
}

#[test]
fn a_busy_rename_is_retried_and_a_refused_one_falls_back_at_once() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    no_hard_links_for_test(&leases(&dot));
    busy_renames_for_test(&leases(&dot), 2);
    let l = contender(&dot, ME, local(&c)).try_acquire().unwrap();
    assert_eq!(renames_for_test(&leases(&dot)), 3);
    assert_eq!(read_record(&dot).server_id, hash(ME));
    assert_eq!(l.check(), Ok(1));

    let (_t2, dot) = folder();
    no_hard_links_for_test(&leases(&dot));
    refuse_rename_for_test(&leases(&dot));
    let l = contender(&dot, ME, local(&c)).try_acquire().unwrap();
    assert_eq!(renames_for_test(&leases(&dot)), 1);
    assert_eq!(read_record(&dot).server_id, hash(ME));
    assert_eq!(temps(&dot), 0);
    drop(l);
}

#[test]
fn a_refused_rename_over_an_empty_record_falls_back_to_writing_in_place() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    refuse_rename_for_test(&leases(&dot));
    fs::write(record_path(&dot), b"").unwrap();
    let l = take_stale(&mut contender(&dot, ME, local(&c)), &c);
    assert_eq!(read_record(&dot).server_id, hash(ME));
    assert_eq!(temps(&dot), 0);
    assert_eq!(l.check(), Ok(l.epoch()));
}

#[test]
fn a_crash_before_publishing_the_first_record_leaves_no_damaged_record() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    claim::keep_backed_off_claims_for_test(&leases(&dot));
    crash_before_publishing_record_for_test(&leases(&dot));
    let reason = lost_reason(contender(&dot, OTHER, local(&c)).try_acquire());
    assert!(reason.contains("main.json"), "{reason}");
    assert!(!record_path(&dot).exists());
    assert_eq!(claims(&dot), [1]);
    assert_eq!(temps(&dot), 1, "the crash left its temp file");
    let l = take_stale(&mut contender(&dot, ME, local(&c)), &c);
    assert_eq!(l.epoch(), 2);
    assert_eq!(read_record(&dot).server_id, hash(ME));
    assert_eq!(temps(&dot), 0, "swept once the lease is held");
}

#[test]
fn a_crash_after_naming_the_first_record_is_taken_over_once_stale() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    no_hard_links_for_test(&leases(&dot));
    claim::keep_backed_off_claims_for_test(&leases(&dot));
    crash_after_placeholder_for_test(&leases(&dot));
    let reason = lost_reason(contender(&dot, OTHER, local(&c)).try_acquire());
    assert!(reason.contains("main.json"), "{reason}");
    assert_eq!(fs::read(record_path(&dot)).unwrap(), b"", "an empty name");
    assert_eq!(claims(&dot), [1]);
    let l = take_stale(&mut contender(&dot, ME, local(&c)), &c);
    assert_eq!(l.epoch(), 2);
    assert_eq!(read_record(&dot).server_id, hash(ME));
    assert_eq!(temps(&dot), 0);
    assert_eq!(l.check(), Ok(2));
}

/// An empty record without any claim (its claim hidden, say, by Windows' readdir lag) is a
/// publish possibly in progress: held, aged by its own mtime, not free at once.
#[test]
fn an_empty_record_without_claims_is_aged_by_itself() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    fs::write(record_path(&dot), b"").unwrap();
    let l = take_stale(&mut contender(&dot, ME, local(&c)), &c);
    assert_eq!(l.epoch(), 1);
    assert_eq!(read_record(&dot).server_id, hash(ME));
}

#[test]
fn a_failed_read_back_leaves_no_claim() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let mut k = contender(&dot, ME, local(&c));
    k.after_write_for_test(|leases| {
        let other = hash(OTHER);
        let r = BranchRecord::new(&other, RUN_B, 9, &other, 0);
        let path = leases.join(names::branch_record("main"));
        fin_store::fsio::write_in_place(&path, &record::encode_branch(&r)).unwrap();
    });
    assert!(k.try_acquire().is_err());
    assert_eq!(claims(&dot), Vec::<u64>::new(), "our claim removed");
}

#[test]
fn a_torn_read_back_of_our_own_write_is_rewritten() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let mut k = contender(&dot, ME, local(&c));
    // Our write landed in part: a prefix of our record (provably ours, #55).
    k.after_write_for_test(|leases| {
        fs::File::options()
            .write(true)
            .open(leases.join(names::branch_record("main")))
            .unwrap()
            .set_len(200)
            .unwrap();
    });
    let l = k.try_acquire().unwrap();
    assert_eq!(l.epoch(), 1);
    assert_eq!(read_record(&dot).server_id, hash(ME));
    assert_eq!(l.check(), Ok(1));
}

/// An acquirer that stalls between its checks and its write (a later acquirer claims above it
/// meanwhile) backs off after its read-back, whichever way the record was written.
#[test]
fn a_stalled_acquirer_backs_off_from_a_claim_above_it() {
    for no_links in [false, true] {
        let (_t, dot) = folder();
        let c = FakeClock::new();
        if no_links {
            no_hard_links_for_test(&leases(&dot));
        }
        let mut k = contender(&dot, ME, local(&c));
        let third = hash(THIRD);
        k.after_write_for_test(move |leases| {
            fs::write(leases.join(names::branch_claim("main", 2)), &third).unwrap();
        });
        let (holder, epoch) = held_elsewhere(k.try_acquire());
        assert_eq!((holder, epoch), (hash(THIRD), 2), "{no_links}");
        assert_eq!(claims(&dot), [2], "{no_links}: ours removed");
    }
}

/// A torn read-back that is not ours (another server's record landed in part, its claim hidden
/// from our listing) is never written over: the acquisition backs off.
#[test]
fn a_torn_read_back_not_ours_is_not_rewritten_by_an_acquisition() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let theirs = {
        let other = hash(OTHER);
        let r = BranchRecord::new(&other, RUN_B, 2, &other, 0);
        let mut b = record::encode_branch(&r).to_vec();
        b[40] ^= 0x01;
        b
    };
    let (written, other) = (theirs.clone(), hash(OTHER));
    let mut k = contender(&dot, ME, local(&c));
    k.after_write_for_test(move |leases| {
        claim::hide_young_claims(leases, s(60));
        fs::write(leases.join(names::branch_claim("main", 2)), &other).unwrap();
        let path = leases.join(names::branch_record("main"));
        fin_store::fsio::write_in_place(&path, &written).unwrap();
    });
    assert!(k.try_acquire().is_err());
    assert_eq!(
        fs::read(record_path(&dot)).unwrap(),
        theirs,
        "never written over"
    );
}

// --- staleness evidence --------------------------------------------------------------------

#[test]
fn a_slow_probe_does_not_count() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    dead_holder(&dot, &c, 1, 100);
    let mut k = contender(&dot, ME, local(&c));
    // Every clock read takes 3 s: each probe's round trip exceeds TTL/4.
    c.set_step(s(3));
    for _ in 0..6 {
        c.advance(s(5));
        held_elsewhere(k.try_acquire());
    }
    c.set_step(Duration::ZERO);
    held_elsewhere(k.try_acquire());
    c.advance(s(5));
    assert_eq!(k.try_acquire().unwrap().epoch(), 2);
}

#[test]
fn stale_evidence_expires() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    put_record(&dot, OTHER, 1, server_now(&dot, &c));
    let mut k = contender(&dot, ME, local(&c));
    held_elsewhere(k.try_acquire());
    c.advance(s(46));
    held_elsewhere(k.try_acquire()); // the first stale round
    c.advance(s(100)); // no observation for more than 2 × 45 s
    held_elsewhere(k.try_acquire()); // starts over
    c.advance(s(5));
    held_elsewhere(k.try_acquire()); // 5 s apart, but watched for only 5 s
    c.advance(s(20));
    assert_eq!(k.try_acquire().unwrap().epoch(), 2);
}

/// On a sync folder every probe is an upload: a follower polling a holder whose record and beat
/// stay unchanged writes no probe until staleness could be confirmed.
#[test]
fn a_sync_follower_writes_no_probe_while_the_holder_could_be_live() {
    let (_t, dot) = folder();
    let o = FakeClock::new();
    put_record(&dot, OTHER, 1, server_now(&dot, &o));
    let mut k = contender(&dot, ME, sync(&o));
    let probe = dot.join(names::probe(&hash(ME)));
    let polls = sync(&o).min_unchanged.as_secs() / 10;
    for _ in 0..polls {
        o.advance(s(10));
        held_elsewhere(k.try_acquire());
    }
    assert!(!probe.exists(), "no upload per poll");
    // Unchanged long enough that staleness could be confirmed: it probes now.
    o.advance(s(20));
    assert!(k.try_acquire().is_err());
    assert!(probe.exists());
    o.advance(s(5));
    match k.try_acquire() {
        Err(LeaseState::Stale { epoch, .. }) => assert_eq!(epoch, 1),
        other => panic!("{:?}", other.map(|l| l.epoch())),
    }
    // A confirmed takeover probes whatever it saw (it stamps its record in server time).
    let mut third = contender(&dot, THIRD, sync(&o));
    assert_eq!(third.takeover(true).unwrap().epoch(), 2);
    assert!(dot.join(names::probe(&hash(THIRD))).exists());
}

/// Our record deleted under us on local storage: lost at once; our own claim left makes the
/// branch held to us too, and the reason names the epoch lost. A takeover is refused as for
/// any live-looking holder; once the claim is stale it is re-taken at a new epoch.
#[test]
fn a_deleted_record_on_local_storage_is_re_taken_once_its_claim_is_stale() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let l = contender(&dot, ME, local(&c)).try_acquire().unwrap();
    let t = l.scheduler().clone();
    fs::remove_file(record_path(&dot)).unwrap();
    assert!(l.check().is_err(), "evidence: lost at once");
    drop(l);
    drop(t);
    let mut k = contender(&dot, ME, local(&c));
    let reason = lost_reason(k.try_acquire());
    assert!(reason.contains("epoch 1"), "{reason}");
    let e = k.takeover(false).unwrap_err();
    assert_eq!(e.details["reason"], "HELD", "{e:?}");
    assert_eq!(e.details["epoch"], 1, "{e:?}");
    c.advance(s(46));
    assert!(k.try_acquire().is_err(), "the first stale round");
    c.advance(s(5));
    assert_eq!(k.try_acquire().unwrap().epoch(), 2);
}

#[test]
fn a_deleted_record_on_a_sync_folder_is_re_taken_only_by_a_confirmed_takeover() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let l = contender(&dot, ME, sync(&c)).try_acquire().unwrap();
    let t = l.scheduler().clone();
    fs::remove_file(record_path(&dot)).unwrap();
    assert!(l.check().is_err(), "evidence: lost at once");
    drop(l);
    drop(t);
    let mut k = contender(&dot, ME, sync(&c));
    assert!(k.try_acquire().is_err(), "never taken without confirmation");
    let e = k.takeover(false).unwrap_err();
    assert_eq!(e.details["reason"], "CONFIRM_REQUIRED", "{e:?}");
    assert_eq!(k.takeover(true).unwrap().epoch(), 2);
}
