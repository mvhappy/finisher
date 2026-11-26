//! U2 stage 3 Task 2: the per-branch contender (spec 4 §4.9.3 "Liveness: one beat per server",
//! "Acquisition on demand"; §4.9.6 "contender unit tests per branch": free, held, stale by beat,
//! dead run, released, missing beat). On a temp folder with a [`FakeClock`]: the monotonic
//! clock moves only when a test advances it, and server time (real mtimes) moves with it.
//!
//! Another server is simulated by writing its files: its record `leases/<b>.json` and its beat
//! `leases/<hash>.beat`, stamped in the observer's server time ([`server_now`]).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use fin_store::lease::authority::{FolderLeaseAuthority, Holder, LeaseAuthority, LeaseScope};
use fin_store::lease::beat::{self, Beat};
use fin_store::lease::branch::{BranchContender, BranchLease};
use fin_store::lease::names;
use fin_store::lease::record::{self, BranchRecord};
use fin_store::lease::{FakeClock, LeaseState, Params, ServerClock};
use fin_store::storage_kind::StorageKind;
use tempfile::TempDir;

const PROJECT: &str = "01jprojectprojectprojectpr";
const ME: &str = "01jserveraserveraserveraaa";
const OTHER: &str = "01jserverbserverbserverbbb";
const RUN_A: &str = "01jrunarunarunarunarunaaaa";
const RUN_B: &str = "01jrunbrunbrunbrunbrunbbbb";
const RUN_B2: &str = "01jrunbtworunbtworunbtwobb";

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

fn contender(dot: &Path, branch: &str, server: &str, run: &str, p: Params) -> BranchContender {
    BranchContender::new(dot, PROJECT, branch, server, p).with_run(run)
}

/// Server time now, as the observer with clock `c` sees it (a probe of a scratch id).
fn server_now(dot: &Path, c: &Arc<FakeClock>) -> i64 {
    let mut clock = ServerClock::new(dot, "testprobe", c.clone());
    clock.probe().unwrap().sample.server_ms
}

fn leases(dot: &Path) -> PathBuf {
    dot.join(names::LEASES_DIR)
}

/// Writes `b`'s record as server `server`'s acquisition at `epoch` would.
fn put_record(dot: &Path, b: &str, server: &str, run: &str, epoch: u64, stamp: i64) {
    let r = BranchRecord::new(&hash(server), run, epoch, &hash(server), stamp);
    put_raw_record(dot, b, &r);
}

fn put_raw_record(dot: &Path, b: &str, r: &BranchRecord) {
    let path = leases(dot).join(names::branch_record(b));
    fin_store::fsio::write_in_place_or_create(&path, &record::encode_branch(r)).unwrap();
}

/// Writes server `server`'s beat (run `run`, counter `n`), stamped `stamp`.
fn put_beat(dot: &Path, server: &str, run: &str, n: u64, stamp: i64) {
    let path = leases(dot).join(names::beat(&hash(server)));
    let b = Beat::new(&hash(server), run, n, stamp);
    fin_store::fsio::write_in_place_or_create(&path, &beat::encode(&b)).unwrap();
}

fn read_record(dot: &Path, b: &str) -> BranchRecord {
    let bytes = fs::read(leases(dot).join(names::branch_record(b))).unwrap();
    record::decode_branch(&bytes).expect("a valid v4 record")
}

fn put_claim(dot: &Path, b: &str, epoch: u64, server: &str) {
    fs::write(
        leases(dot).join(names::branch_claim(b, epoch)),
        hash(server),
    )
    .unwrap();
}

fn claims(dot: &Path, b: &str) -> Vec<u64> {
    let mut v: Vec<u64> = fs::read_dir(leases(dot))
        .unwrap()
        .filter_map(|e| names::Claims::Branch(b).parse(e.unwrap().file_name().to_str()?))
        .collect();
    v.sort_unstable();
    v
}

fn held_elsewhere(r: Result<BranchLease, LeaseState>) -> (String, u64) {
    match r {
        Err(LeaseState::HeldElsewhere { holder, epoch, .. }) => (holder, epoch),
        Err(other) => panic!("expected HeldElsewhere, got {other:?}"),
        Ok(l) => panic!("expected HeldElsewhere, acquired epoch {}", l.epoch()),
    }
}

fn stale(r: Result<BranchLease, LeaseState>) -> (String, u64) {
    match r {
        Err(LeaseState::Stale { holder, epoch }) => (holder, epoch),
        Err(other) => panic!("expected Stale, got {other:?}"),
        Ok(l) => panic!("expected Stale, acquired epoch {}", l.epoch()),
    }
}

// --- free ----------------------------------------------------------------------------------

#[test]
fn free_branch_is_acquired_at_1_with_a_v4_record_of_device_hashes() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 1);
    assert_eq!(l.check(), Ok(1));
    let r = read_record(&dot, "main");
    assert_eq!(
        (
            r.server_id.as_str(),
            r.holder.as_str(),
            r.run.as_str(),
            r.epoch
        ),
        (hash(ME).as_str(), hash(ME).as_str(), RUN_A, 1)
    );
    assert!(!r.released);
    assert_eq!(claims(&dot, "main"), [1]);
    assert!(!dot.join(names::RECORD).exists(), "no project lease.json");
    // Privacy (§4.9.2): no raw server id in any byte of `leases/` or a probe this wrote.
    for dir in [leases(&dot), dot.clone()] {
        for e in fs::read_dir(&dir).unwrap() {
            let e = e.unwrap();
            assert!(!e.file_name().to_string_lossy().contains(ME), "{e:?}");
            if e.file_type().unwrap().is_file() {
                let bytes = fs::read(e.path()).unwrap();
                assert!(
                    !String::from_utf8_lossy(&bytes).contains(ME),
                    "{:?}",
                    e.file_name()
                );
            }
        }
    }
}

#[test]
fn free_base_is_the_highest_of_record_claims_segments_and_this_process() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    // A released record at 4: base 4.
    let mut r = BranchRecord::new(&hash(OTHER), RUN_B, 4, &hash(OTHER), server_now(&dot, &c));
    r.released = true;
    put_raw_record(&dot, "main", &r);
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 5);
    drop(l);
    // A claim of the branch at 7 beside no record (an old one, so not in progress): base 7.
    let (_t, dot) = folder();
    put_claim(&dot, "br1", 7, OTHER);
    let mut k = contender(&dot, "br1", ME, RUN_A, local(&c));
    held_elsewhere(k.try_acquire()); // a claim beside no record holds, until it is stale
    c.advance(s(46));
    held_elsewhere(k.try_acquire());
    c.advance(s(5));
    assert_eq!(k.try_acquire().unwrap().epoch(), 8);
    // The branch's segments at 9: base 9; another branch's segment at 20 does not count.
    let (_t, dot) = folder();
    let seg = |b: &str, e: u32| {
        let d = dot.join("segments").join(b);
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join(format!(
                "{e:08}-000000000001-000000000001-0123456789ab.fseg"
            )),
            b"x",
        )
        .unwrap();
    };
    seg("br2", 9);
    seg("main", 20);
    let l = contender(&dot, "br2", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 10);
    // The floor the caller gives is used instead of the folder's own read.
    let (_t, dot) = folder();
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire_with(&mut || Ok(12))
        .unwrap();
    assert_eq!(l.epoch(), 13);
    // The last epoch this process held for the branch: every lease file gone, still above it.
    drop(l);
    fs::remove_dir_all(leases(&dot)).unwrap();
    fs::create_dir(leases(&dot)).unwrap();
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 14);
}

// --- held ----------------------------------------------------------------------------------

#[test]
fn a_record_whose_beat_names_its_run_and_is_fresh_is_held_elsewhere() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    put_record(&dot, "main", OTHER, RUN_B, 3, now);
    put_beat(&dot, OTHER, RUN_B, 1, now);
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    assert_eq!(held_elsewhere(k.try_acquire()), (hash(OTHER), 3));
    // A beat that keeps moving keeps it held, however long.
    for n in 2..20 {
        c.advance(s(5));
        put_beat(&dot, OTHER, RUN_B, n, server_now(&dot, &c));
        held_elsewhere(k.try_acquire());
    }
    let e = k.takeover(false).unwrap_err();
    assert_eq!(e.details["reason"], "HELD");
}

#[test]
fn our_own_live_lease_reads_held() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    let (holder, epoch) =
        held_elsewhere(contender(&dot, "main", ME, RUN_A, local(&c)).try_acquire());
    assert_eq!((holder, epoch), (hash(ME), 1));
    // Once it is let go, this process re-takes its own record at once, at a fresh epoch.
    drop(l);
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 2);
}

// --- stale by beat -------------------------------------------------------------------------

#[test]
fn a_beat_unchanged_and_stale_over_two_rounds_is_taken_on_local_storage() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    put_record(&dot, "main", OTHER, RUN_B, 3, now);
    put_beat(&dot, OTHER, RUN_B, 7, now);
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    held_elsewhere(k.try_acquire());
    c.advance(s(46));
    held_elsewhere(k.try_acquire()); // the first stale round
    c.advance(Duration::from_millis(4_900));
    held_elsewhere(k.try_acquire()); // 4.9 s later: not yet
    c.advance(Duration::from_millis(100));
    let l = k.try_acquire().unwrap();
    assert_eq!(l.epoch(), 4);
    assert_eq!(read_record(&dot, "main").server_id, hash(ME));
    assert_eq!(claims(&dot, "main"), [4]);
    assert_eq!(l.previous().record, Some(hash(OTHER)));
}

#[test]
fn a_moving_beat_resets_staleness() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    // The holder's stamps read far behind: its beat looks 60 s old, but it moves.
    let now = server_now(&dot, &c);
    put_record(&dot, "main", OTHER, RUN_B, 3, now - 60_000);
    put_beat(&dot, OTHER, RUN_B, 1, now - 60_000);
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    held_elsewhere(k.try_acquire()); // stale, first round
    c.advance(s(5));
    put_beat(&dot, OTHER, RUN_B, 2, now - 60_000 + 5_000);
    held_elsewhere(k.try_acquire()); // the beat changed: start again
    c.advance(s(20));
    held_elsewhere(k.try_acquire()); // stale and 5 s apart, but unchanged for only 20 s
    c.advance(s(5));
    assert_eq!(k.try_acquire().unwrap().epoch(), 4);
}

#[test]
fn a_stale_beat_on_a_sync_folder_needs_confirm() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    put_record(&dot, "main", OTHER, RUN_B, 3, now);
    put_beat(&dot, OTHER, RUN_B, 7, now);
    let mut k = contender(&dot, "main", ME, RUN_A, sync(&c));
    held_elsewhere(k.try_acquire());
    c.advance(s(310));
    held_elsewhere(k.try_acquire());
    c.advance(s(5));
    assert_eq!(stale(k.try_acquire()), (hash(OTHER), 3));
    let e = k.takeover(false).unwrap_err();
    assert_eq!(e.code, "LEASE_TAKEOVER_REFUSED");
    assert_eq!(e.details["reason"], "CONFIRM_REQUIRED");
    assert_eq!(k.takeover(true).unwrap().epoch(), 4);
}

// --- dead run ------------------------------------------------------------------------------

#[test]
fn a_fresh_beat_of_another_run_holds_for_25_s_then_the_branch_is_taken() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    put_record(&dot, "main", OTHER, RUN_B, 3, now);
    // OTHER restarted: its beat is live, under a new run.
    put_beat(&dot, OTHER, RUN_B2, 1, now);
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    held_elsewhere(k.try_acquire());
    for n in 2..6 {
        c.advance(s(5));
        put_beat(&dot, OTHER, RUN_B2, n, server_now(&dot, &c));
        held_elsewhere(k.try_acquire()); // 5..20 s: still its first chance
    }
    c.advance(Duration::from_millis(4_900));
    put_beat(&dot, OTHER, RUN_B2, 6, server_now(&dot, &c));
    held_elsewhere(k.try_acquire()); // 24.9 s
    c.advance(Duration::from_millis(100));
    put_beat(&dot, OTHER, RUN_B2, 7, server_now(&dot, &c));
    let l = k.try_acquire().unwrap(); // 25 s
    assert_eq!(l.epoch(), 4);
}

#[test]
fn a_dead_run_on_a_sync_folder_still_needs_confirm() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    put_record(&dot, "main", OTHER, RUN_B, 3, now);
    put_beat(&dot, OTHER, RUN_B2, 1, now);
    let mut k = contender(&dot, "main", ME, RUN_A, sync(&c));
    held_elsewhere(k.try_acquire());
    // On a sync folder: self-fence + beat is 240 + 60 s.
    c.advance(s(300));
    put_beat(&dot, OTHER, RUN_B2, 2, server_now(&dot, &c));
    assert_eq!(stale(k.try_acquire()), (hash(OTHER), 3));
    assert_eq!(
        k.takeover(false).unwrap_err().details["reason"],
        "CONFIRM_REQUIRED"
    );
    assert_eq!(k.takeover(true).unwrap().epoch(), 4);
}

// --- missing beat --------------------------------------------------------------------------

#[test]
fn a_missing_beat_is_judged_by_the_record_stamp() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    put_record(&dot, "main", OTHER, RUN_B, 3, server_now(&dot, &c));
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    held_elsewhere(k.try_acquire()); // stamped just now
    c.advance(s(40));
    held_elsewhere(k.try_acquire()); // 40 s: fresh
    c.advance(s(6));
    held_elsewhere(k.try_acquire()); // 46 s: the first stale round
    c.advance(s(5));
    assert_eq!(k.try_acquire().unwrap().epoch(), 4);
}

// --- a beat that is not one valid beat ----------------------------------------------------

/// Writes bytes into server `server`'s beat file as they are.
fn put_beat_bytes(dot: &Path, server: &str, bytes: &[u8]) {
    let path = leases(dot).join(names::beat(&hash(server)));
    fin_store::fsio::write_in_place_or_create(&path, bytes).unwrap();
}

/// Server `server`'s beat with one byte flipped: what a crash mid in-place rewrite leaves.
fn put_torn_beat(dot: &Path, server: &str, n: u64, stamp: i64) {
    let mut bytes = beat::encode(&Beat::new(&hash(server), RUN_B, n, stamp));
    bytes[20] ^= 0x01;
    put_beat_bytes(dot, server, &bytes);
}

/// The reason of a refused takeover.
fn refusal(k: &mut BranchContender, confirm: bool) -> String {
    let e = k.takeover(confirm).unwrap_err();
    assert_eq!(e.code, "LEASE_TAKEOVER_REFUSED", "{e:?}");
    e.details["reason"].as_str().unwrap().to_string()
}

#[test]
fn a_torn_beat_left_unchanged_is_judged_by_the_record_stamp_and_taken() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    put_record(&dot, "main", OTHER, RUN_B, 3, now);
    put_torn_beat(&dot, OTHER, 7, now);
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    held_elsewhere(k.try_acquire()); // stamped just now
    c.advance(s(40));
    held_elsewhere(k.try_acquire()); // 40 s: fresh
    c.advance(s(6));
    held_elsewhere(k.try_acquire()); // 46 s: the first stale round
    c.advance(s(5));
    let l = k.try_acquire().unwrap();
    assert_eq!(l.epoch(), 4);
    assert_eq!(read_record(&dot, "main").server_id, hash(ME));
}

#[test]
fn a_beat_of_another_server_in_the_holder_s_beat_file_does_not_hold_it_for_good() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    put_record(&dot, "main", OTHER, RUN_B, 3, now);
    // A valid beat, but of a third server: it says nothing about OTHER.
    let third = names::own_id(PROJECT, "01jservercservercservercccc");
    put_beat_bytes(
        &dot,
        OTHER,
        &beat::encode(&Beat::new(&third, RUN_B2, 9, now)),
    );
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    held_elsewhere(k.try_acquire());
    c.advance(s(46));
    held_elsewhere(k.try_acquire()); // the first stale round
    c.advance(s(5));
    assert_eq!(k.try_acquire().unwrap().epoch(), 4);
}

#[test]
fn a_torn_beat_whose_bytes_keep_changing_is_not_taken_early() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    // The record's stamp is long stale; the beat is being rewritten (torn at every look).
    put_record(&dot, "main", OTHER, RUN_B, 3, now - 60_000);
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    for n in 1..14 {
        put_torn_beat(&dot, OTHER, n, server_now(&dot, &c));
        held_elsewhere(k.try_acquire());
        assert_eq!(refusal(&mut k, false), "STALE_UNCONFIRMED");
        c.advance(s(5));
    }
    // It stops changing: taken 25 s after the first look at these bytes.
    held_elsewhere(k.try_acquire()); // 5 s
    c.advance(s(15));
    held_elsewhere(k.try_acquire()); // 20 s
    c.advance(s(5));
    assert_eq!(k.try_acquire().unwrap().epoch(), 4); // 25 s
}

#[test]
fn a_torn_beat_on_a_sync_folder_goes_stale_and_needs_confirm() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    put_record(&dot, "main", OTHER, RUN_B, 3, now);
    put_torn_beat(&dot, OTHER, 7, now);
    let mut k = contender(&dot, "main", ME, RUN_A, sync(&c));
    held_elsewhere(k.try_acquire());
    c.advance(s(310));
    held_elsewhere(k.try_acquire());
    c.advance(s(5));
    assert_eq!(stale(k.try_acquire()), (hash(OTHER), 3));
    assert_eq!(refusal(&mut k, false), "CONFIRM_REQUIRED");
    assert_eq!(k.takeover(true).unwrap().epoch(), 4);
}

#[test]
fn a_record_whose_server_id_is_not_a_device_hash_is_damaged_and_taken_with_confirm() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let mut r = BranchRecord::new(&hash(OTHER), RUN_B, 3, &hash(OTHER), server_now(&dot, &c));
    r.server_id = OTHER.to_string(); // a raw id where the device hash belongs
    let bytes = record::frame(&serde_json::to_vec(&r).unwrap()).unwrap();
    fs::write(leases(&dot).join(names::branch_record("main")), bytes).unwrap();
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    let (holder, _) = held_elsewhere(k.try_acquire());
    assert!(holder.contains("damaged"), "{holder}");
    assert_eq!(refusal(&mut k, false), "HELD");
    let l = k.takeover(true).unwrap();
    assert_eq!(read_record(&dot, "main").server_id, hash(ME));
    assert_eq!(read_record(&dot, "main").epoch, l.epoch());
}

#[test]
fn a_beat_that_cannot_be_read_keeps_the_evidence_and_says_how_far_it_got() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    put_record(&dot, "main", OTHER, RUN_B, 3, server_now(&dot, &c));
    let beat_path = leases(&dot).join(names::beat(&hash(OTHER)));
    // A directory where the beat belongs: every read fails, so no round counts on it.
    fs::create_dir(&beat_path).unwrap();
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    assert_eq!(refusal(&mut k, false), "HELD");
    fs::remove_dir(&beat_path).unwrap();
    c.advance(s(46));
    held_elsewhere(k.try_acquire()); // no beat: the first stale round, by the stamp
    fs::create_dir(&beat_path).unwrap();
    assert_eq!(refusal(&mut k, false), "STALE_UNCONFIRMED");
}

// --- released ------------------------------------------------------------------------------

#[test]
fn a_released_record_is_free_on_local_storage() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    let mut r = BranchRecord::new(&hash(OTHER), RUN_B, 3, &hash(OTHER), now);
    r.released = true;
    put_raw_record(&dot, "main", &r);
    put_beat(&dot, OTHER, RUN_B, 9, now); // its server still beats: released is released
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 4);
}

#[test]
fn a_released_record_on_a_sync_folder_is_re_taken_freely_only_by_its_releaser() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let now = server_now(&dot, &c);
    let mut r = BranchRecord::new(&hash(OTHER), RUN_B, 3, &hash(OTHER), now);
    r.released = true;
    put_raw_record(&dot, "main", &r);
    let mut k = contender(&dot, "main", ME, RUN_A, sync(&c));
    let (holder, epoch) = stale(k.try_acquire());
    assert_eq!(epoch, 3);
    assert!(holder.starts_with(&hash(OTHER)), "{holder}");
    assert_eq!(
        k.takeover(false).unwrap_err().details["reason"],
        "CONFIRM_REQUIRED"
    );
    // Its releaser (another run of it: a later process) takes it back without confirming.
    let l = contender(&dot, "main", OTHER, RUN_B2, sync(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 4);
}

#[test]
fn a_held_branch_lease_releases_and_is_then_free() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert!(l.release());
    assert!(read_record(&dot, "main").released);
    let l = contender(&dot, "main", OTHER, RUN_B, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 2);
}

// --- branches never compete ----------------------------------------------------------------

#[test]
fn claims_of_two_branches_never_compete() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let barrier = Arc::new(Barrier::new(2));
    let take = |b: &'static str, server: &'static str, run: &'static str| {
        let (dot, c, barrier) = (dot.clone(), c.clone(), barrier.clone());
        std::thread::spawn(move || {
            let mut k = contender(&dot, b, server, run, local(&c));
            barrier.wait();
            k.try_acquire()
                .map(|l| l.epoch())
                .map_err(|s| format!("{s:?}"))
        })
    };
    let a = take("main", ME, RUN_A);
    let b = take("br1", OTHER, RUN_B);
    assert_eq!(a.join().unwrap(), Ok(1));
    assert_eq!(b.join().unwrap(), Ok(1));
    assert_eq!(claims(&dot, "main"), [1]);
    assert_eq!(claims(&dot, "br1"), [1]);
    // A young claim of br1 above everything does not hold main back.
    put_claim(&dot, "br1", 9, OTHER);
    let (_t2, dot2) = folder();
    put_claim(&dot2, "br1", 9, OTHER);
    let l = contender(&dot2, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 1);
}

#[test]
fn an_acquisition_leaves_another_branch_s_staging_temp_and_sweeps_old_ones() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let temp = |name: &str| leases(&dot).join(format!(".~fin-{name}.tmp"));
    // Another branch's publish staging right now, and one a crash left 10 minutes ago.
    let (young, old) = (
        temp("01ARZ3NDEKTSV4RRFFQ69G5FAV"),
        temp("01BX5ZZKBKACTAV9WEVGEMMVRZ"),
    );
    fs::write(&young, b"in flight").unwrap();
    fs::File::create(&old)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - s(600))
        .unwrap();
    contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert!(young.exists(), "another branch's temp in flight is kept");
    assert!(!old.exists(), "a temp older than stale-after is swept");
}

#[test]
fn one_branch_damaged_record_leaves_the_others_unaffected() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    fs::write(leases(&dot).join(names::branch_record("br1")), [b'x'; 512]).unwrap();
    let mut k = contender(&dot, "br1", ME, RUN_A, local(&c));
    let (holder, _) = held_elsewhere(k.try_acquire());
    assert!(holder.contains("damaged"), "{holder}");
    // Never automatically, however long.
    c.advance(s(120));
    held_elsewhere(k.try_acquire());
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.epoch(), 1);
    // A confirmed takeover replaces the damaged record.
    assert_eq!(k.takeover(true).unwrap().epoch(), 1);
    assert_eq!(read_record(&dot, "br1").epoch, 1);
}

// --- the held lease's fence ----------------------------------------------------------------

#[test]
fn a_held_branch_lease_is_lost_to_another_record_or_a_young_claim_above() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    assert_eq!(l.check(), Ok(1));
    put_claim(&dot, "main", 2, OTHER);
    let lost = l.check().unwrap_err();
    assert!(!lost.transient, "{lost:?}");
    assert!(l.quick_check().is_err(), "lost stays lost");
    let l = {
        let (_t, dot) = folder();
        let l = contender(&dot, "br1", ME, RUN_A, local(&c))
            .try_acquire()
            .unwrap();
        put_record(&dot, "br1", OTHER, RUN_B, 2, server_now(&dot, &c));
        assert!(l.check().is_err());
        l
    };
    assert!(matches!(l.state(), LeaseState::Lost { .. }));
    // A clock that jumps past acquisition + 2×TTL before any later beat passed: self-fenced
    // (a beat that finishes past the deadline revives nothing; `tests/lease_beat.rs`).
    let (_t, dot) = folder();
    let l = contender(&dot, "main", ME, RUN_A, local(&c))
        .try_acquire()
        .unwrap();
    c.advance(s(21));
    assert!(l.quick_check().is_err());
}

#[cfg(unix)]
#[test]
fn an_unlistable_segment_directory_refuses_the_fallback_floor() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let seg = dot.join("segments").join("main");
    fs::create_dir_all(&seg).unwrap();
    fs::set_permissions(&seg, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&seg).is_ok() {
        // Permissions do not bind this user (root): nothing to show.
        fs::set_permissions(&seg, fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let mut k = contender(&dot, "main", ME, RUN_A, local(&c));
    let r = k.try_acquire();
    let lost =
        matches!(&r, Err(LeaseState::Lost { reason, .. }) if reason.contains("segments/main"));
    let taken = k.takeover(false).map(|l| l.epoch());
    fs::set_permissions(&seg, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(lost, "{:?}", r.map(|l| l.epoch()));
    assert_eq!(taken.unwrap_err().details["reason"], "UNAVAILABLE");
    assert!(claims(&dot, "main").is_empty(), "nothing claimed");
}

// --- through the authority -----------------------------------------------------------------

#[test]
fn the_folder_authority_dispatches_on_scope_and_the_project_is_only_observed() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = FolderLeaseAuthority::new(&dot, local(&c)).for_project(PROJECT);
    let who = Holder::new(ME);
    assert!(
        !auth
            .observe(&LeaseScope::Branch("main".into()))
            .record_present
    );
    let held = auth
        .contender(&LeaseScope::Branch("main".into()), &who)
        .try_acquire(&mut || Ok(0))
        .unwrap();
    assert_eq!(held.epoch(), 1);
    assert!(
        auth.observe(&LeaseScope::Branch("main".into()))
            .record_present
    );
    assert!(
        !auth
            .observe(&LeaseScope::Branch("br1".into()))
            .record_present
    );
    assert!(!auth.observe(&LeaseScope::Project).record_present);
    assert!(!dot.join(names::RECORD).exists());
    // The project lease (lease.json) is no longer taken: refused, nothing written.
    let p = auth
        .contender(&LeaseScope::Project, &who)
        .try_acquire(&mut || Ok(0));
    assert!(matches!(p, Err(LeaseState::Lost { .. })), "{p:?}");
    assert!(!dot.join(names::RECORD).exists());
    // An older build's lease.json is still observed (a creator waiting for it).
    fs::write(dot.join(names::RECORD), b"").unwrap();
    assert!(auth.observe(&LeaseScope::Project).record_present);
    assert_eq!(read_record(&dot, "main").server_id, hash(ME));
    // A branch scope without the project id cannot name this server: refused, nothing written.
    let (_t, dot) = folder();
    let bare = FolderLeaseAuthority::new(&dot, local(&c));
    let refused = bare
        .contender(&LeaseScope::Branch("main".into()), &who)
        .try_acquire(&mut || Ok(0));
    assert!(
        matches!(refused, Err(LeaseState::Lost { .. })),
        "{refused:?}"
    );
    assert_eq!(fs::read_dir(leases(&dot)).unwrap().count(), 0);
}
