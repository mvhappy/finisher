//! Compaction runs and per-branch leases (U2 stage 3 Task 6, the review's third round; spec 4
//! §4.9.3 "Idle release", "a compaction run is a write"):
//!
//! - an idle server takes no lease for a step it cannot run, and a run that does nothing is
//!   no activity: another server's work keeps its leases (K1);
//! - a phase-2 step that waits on a sync folder lets `main` and its branch idle-release (K1);
//! - a foreign branch a run took is released when the run ends (O-a);
//! - a run never takes a branch its subtree makes read-only (O-b);
//! - an unreadable record of `main` keeps the note that another server holds it (O-c);
//! - a lease whose ordering-rule gate is pending is not idle-released (D2, O-d);
//! - round 4: a waiting phase 2 is not retried on a timer once its leases are released (B1);
//!   a run whose lifting pass fails lets go of what it took (O3); a branch the run took and a
//!   user wrote after a `CATCHING_UP` hold is kept when the run ends (O2);
//! - round 5: a kept orphan pack is not looked at again with leases once they are released,
//!   and a parked step is retried with leases once per [`COMPACT_PARKED_RETRY`], so a folder
//!   whose delete failed still converges;
//! - round 6: a phase 2 waiting for a missing pack stays parked while a user writes its
//!   branch; an asked-for run unparks a parked phase 2 and a parked orphan.

use crate::integration_support;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
#[cfg(unix)] // Only the tests that deny a delete with chmod wait for a parked retry.
use fin_store::COMPACT_PARKED_RETRY;
use fin_store::lease::{LeaseState, MonoClock, names, record};
use fin_store::{BranchCreate, CompactFail, MAIN, ReadOnlyReason, Store, TickOptions};
use integration_support::{Env, asset, commit, edit_project_file, env, tables};

const OFF: TickOptions = TickOptions {
    backup: true,
    compaction: false,
};

fn leases(e: &Env) -> PathBuf {
    e.dir.join(".finisher").join(names::LEASES_DIR)
}

fn held(s: &Store, branch: &str) -> Option<u64> {
    match s.lease_state_of(branch) {
        LeaseState::Held { epoch } => Some(epoch),
        _ => None,
    }
}

fn reason(err: &CoreError) -> &str {
    err.details["reason"].as_str().unwrap_or_default()
}

fn try_once(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> Result<CommittedTx, CoreError> {
    let base = s.head(branch);
    s.commit(Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: base,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    })
    .map_err(CoreError::from)
}

/// A commit to `branch`; one refused `CATCHING_UP` is retried once its wait is over.
fn try_on(
    e: &Env,
    s: &mut Store,
    id: &str,
    branch: &str,
    ops: Vec<Op>,
) -> Result<CommittedTx, CoreError> {
    match try_once(s, id, branch, ops.clone()) {
        Err(err) if reason(&err) == "CATCHING_UP" => {
            e.advance(11);
            poll_with(e, s, OFF);
            try_once(s, id, branch, ops)
        }
        r => r,
    }
}

fn branch(s: &mut Store, tx_id: &str, name: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: tx_id.into(),
        author: "test".into(),
        name: Some(name.into()),
        from: MAIN.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

/// A project created by `a` and released at once: its next open holds no lease.
fn released_project(e: &Env) {
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    a.close().unwrap();
}

fn side_count(e: &Env, side: &str) -> usize {
    fs::read_dir(e.dir.join(".finisher/segments").join(side))
        .map(|d| d.count())
        .unwrap_or(0)
}

fn manifests(e: &Env) -> usize {
    fs::read_dir(e.dir.join(".finisher/compaction"))
        .map(|d| d.count())
        .unwrap_or(0)
}

fn poll_with(e: &Env, s: &mut Store, opts: TickOptions) -> fin_store::TickReport {
    s.poll_now_for_test();
    s.tick_with(e.clock.now(), opts).unwrap()
}

/// `a` writes a new branch past compaction's trigger, each write exported (polls with
/// compaction off), then one poll with it on: phase 1 writes the branch's manifest. Its id.
fn side_with_manifest(e: &Env, a: &mut Store) -> String {
    let side = branch(a, "mk", "side");
    let mut i = 0;
    while side_count(e, &side) <= fin_store::COMPACT_TRIGGER {
        let ops = vec![asset(&format!("/m/{i}.mov"))];
        try_on(e, a, &format!("s{i}"), &side, ops).unwrap();
        i += 1;
        let mut waited = 0;
        while poll_with(e, a, OFF).export.segments_written == 0 {
            assert!(waited < 120, "not exported");
            e.advance(1);
            waited += 1;
        }
    }
    poll_with(e, a, TickOptions::default());
    assert_eq!(manifests(e), 1, "{:?}", a.compaction_status());
    side
}

/// Waits (real time, at most `secs`) for `s`'s beat thread to idle-release `branch`.
fn released_within(s: &Store, branch: &str, secs: u64) -> bool {
    let until = std::time::Instant::now() + Duration::from_secs(secs);
    while held(s, branch).is_some() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    held(s, branch).is_none()
}

// K1 (a): an idle server takes `main` for a step it cannot run and keeps it.

#[test]
fn an_idle_server_takes_no_lease_for_a_step_it_cannot_run() {
    let e = env();
    released_project(&e);
    let mut s = e.open("a");
    s.set_compaction_grace_for_test(Duration::from_secs(3600));
    let side = side_with_manifest(&e, &mut s);
    let mut t = e.open("b");
    t.set_compaction_grace_for_test(Duration::from_secs(5));
    // S works on `side` only (its own compaction deferred); `main` idles. T polls as an idle
    // finisherd does: a compaction run at every poll.
    let (mut longest, mut run) = (0u64, 0u64);
    for i in 0..60 {
        let ops = vec![asset(&format!("/m/x{i}.mov"))];
        try_on(&e, &mut s, &format!("x{i}"), &side, ops).unwrap();
        poll_with(&e, &mut s, OFF);
        poll_with(&e, &mut t, TickOptions::default());
        e.advance(2);
        run = if held(&t, MAIN).is_some() { run + 2 } else { 0 };
        longest = longest.max(run);
    }
    assert!(held(&s, &side).is_some(), "S keeps its branch");
    assert!(longest <= 40, "T held main {longest} s doing nothing");
    // S writes `main` again.
    let r = try_on(&e, &mut s, "m1", MAIN, vec![asset("/m/m1.mov")]);
    assert!(r.is_ok(), "{r:?}");
}

// K1 (b): a waiting phase-2 step keeps no lease alive across the idle window.

/// A sync folder (its idle window ten minutes) where `a` wrote a new branch past the trigger:
/// its manifest is written, the grace period 30 s, `main` and the branch held. `(a, side)`.
fn synced_side(e: &Env) -> (Store, String) {
    released_project(e);
    edit_project_file(&e.dir, |f| {
        f.insert("storageOverride".into(), "sync:dropbox".into());
    });
    let mut a = e.open("a");
    a.set_compaction_grace_for_test(Duration::from_secs(30));
    let side = side_with_manifest(e, &mut a);
    assert!(held(&a, MAIN).is_some() && held(&a, &side).is_some());
    (a, side)
}

/// `branch`'s lease record, as a sync client would carry it.
fn record(e: &Env, branch: &str) -> Vec<u8> {
    fs::read(leases(e).join(names::branch_record(branch))).unwrap()
}

/// `side`'s pack moved away (as on a sync folder, not arrived yet): where it went, and the
/// path it comes back to.
fn pack_away(e: &Env, side: &str) -> (PathBuf, PathBuf) {
    let away = e.root.join("away");
    fs::create_dir_all(&away).unwrap();
    let dir = e.dir.join(".finisher/segments").join(side);
    let pack = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|f| f.path())
        .find(|p| fin_store::segment::decode(&fs::read(p).unwrap()).is_ok_and(|s| s.header.pack))
        .unwrap();
    let to = away.join(pack.file_name().unwrap());
    fs::rename(&pack, &to).unwrap();
    (to, pack)
}

/// Phase 2 of `side`'s manifest waits for its missing pack, retried every 60 s, for twelve
/// minutes (the idle window is ten on a sync folder), a poll every 10 s; then `main` and the
/// branch are idle-released.
fn waited_until_released(e: &Env, a: &mut Store, side: &str) {
    let mut waits = 0;
    for _ in 0..72 {
        e.advance(10);
        waits += poll_with(e, a, TickOptions::default())
            .compact
            .waiting
            .len();
    }
    assert!(waits >= 5, "phase 2 waited: {:?}", a.compaction_status());
    assert!(released_within(a, MAIN, 2), "{:?}", a.lease_state());
    assert!(released_within(a, side, 2), "{:?}", a.lease_state_of(side));
}

#[test]
fn a_waiting_phase_2_on_a_sync_folder_lets_main_and_its_branch_idle_release() {
    let e = env();
    let (mut a, side) = synced_side(&e);
    let (away, pack) = pack_away(&e, &side);
    waited_until_released(&e, &mut a, &side);
    // Released, the step is not retried on a timer: twelve more minutes with the pack still
    // missing leave both records as they are (B1, round 4).
    let record = |b: &str| record(&e, b);
    let (main_rec, side_rec) = (record(MAIN), record(&side));
    let mut retried = 0;
    for _ in 0..72 {
        e.advance(10);
        retried += poll_with(&e, &mut a, TickOptions::default())
            .compact
            .waiting
            .len();
        assert!(record(MAIN) == main_rec, "main's record changed");
        assert!(record(&side) == side_rec, "{side}'s record changed");
    }
    assert_eq!(retried, 0, "{:?}", a.compaction_status());
    // Round 6 (optional 4): an asked-for run (`fin project compact`) unparks it.
    let r = a.compact(true).unwrap();
    assert_eq!(r.waiting.len(), 1, "an asked-for run left it parked: {r:?}");
    // The pack arrives: phase 2 runs again and finishes.
    fs::rename(&away, &pack).unwrap();
    let mut finished = false;
    for _ in 0..12 {
        e.advance(10);
        if !poll_with(&e, &mut a, TickOptions::default())
            .compact
            .finished
            .is_empty()
        {
            finished = true;
            break;
        }
    }
    assert!(finished, "{:?}", a.compaction_status());
    assert_eq!(manifests(&e), 0);
}

// Round 6 (optional 3): a phase 2 waiting for a missing pack waits for that file alone; a
// user writing its branch (holding it, not `main`) does not unpark it at every commit.

#[test]
fn a_phase_2_waiting_for_its_pack_stays_parked_while_a_user_writes_its_branch() {
    let e = env();
    let (mut a, side) = synced_side(&e);
    let (away, pack) = pack_away(&e, &side);
    waited_until_released(&e, &mut a, &side);
    let main_rec = record(&e, MAIN);
    for i in 0..6 {
        let ops = vec![asset(&format!("/m/u{i}.mov"))];
        try_on(&e, &mut a, &format!("u{i}"), &side, ops).unwrap();
        for _ in 0..3 {
            e.advance(10);
            let r = poll_with(&e, &mut a, TickOptions::default());
            assert!(r.compact.waiting.is_empty(), "retried: {:?}", r.compact);
        }
        assert!(record(&e, MAIN) == main_rec, "main's record changed");
    }
    assert!(held(&a, &side).is_some());
    // The pack arrives: phase 2 runs again (it may still wait for the new segments' grace).
    fs::rename(&away, &pack).unwrap();
    let mut ran = false;
    for _ in 0..12 {
        e.advance(10);
        let r = poll_with(&e, &mut a, TickOptions::default());
        if !r.compact.finished.is_empty() || !r.compact.waiting.is_empty() {
            ran = true;
            break;
        }
    }
    assert!(ran, "{:?}", a.compaction_status());
}

// O-a: a foreign branch a run took is released at the run's end.

#[test]
fn a_branch_taken_for_phase_2_is_released_when_the_run_ends() {
    let e = env();
    released_project(&e);
    let mut s = e.open("a");
    s.set_compaction_grace_for_test(Duration::from_secs(3600));
    let side = side_with_manifest(&e, &mut s);
    // S stops: its leases idle-release.
    e.advance_stepped(&tables(&[&s]), 35);
    poll_with(&e, &mut s, OFF);
    assert!(
        released_within(&s, &side, 5),
        "{:?}",
        s.lease_state_of(&side)
    );
    assert!(released_within(&s, MAIN, 5), "{:?}", s.lease_state());
    let mut t = e.open("b");
    t.set_compaction_grace_for_test(Duration::from_secs(5));
    let mut finished = false;
    for _ in 0..30 {
        e.advance(2);
        let r = poll_with(&e, &mut t, TickOptions::default());
        if !r.compact.finished.is_empty() {
            finished = true;
            break;
        }
    }
    assert!(
        finished,
        "T finishes S's manifest: {:?}",
        t.compaction_status()
    );
    assert_eq!(held(&t, &side), None, "released at the run's end");
    let r = try_on(&e, &mut s, "x1", &side, vec![asset("/m/x1.mov")]);
    assert!(r.is_ok(), "{r:?}");
}

// O-b: a run never takes a branch its subtree makes read-only.

#[test]
fn a_run_takes_no_lease_of_a_conflict_copied_branch() {
    let e = env();
    released_project(&e);
    let mut a = e.open("a");
    a.set_compaction_grace_for_test(Duration::from_secs(60));
    let side = side_with_manifest(&e, &mut a);
    // A sync client's copy of `side`'s record: `side`'s subtree is read-only.
    let rec = leases(&e).join(names::branch_record(&side));
    let (stem, ext) = names::branch_record(&side)
        .split_once('.')
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .unwrap();
    let copy = leases(&e).join(format!("{stem} (Bob's conflicted copy 2026-11-27).{ext}"));
    fs::copy(&rec, &copy).unwrap();
    e.advance_stepped(&tables(&[&a]), 35);
    poll_with(&e, &mut a, OFF);
    assert_eq!(
        a.read_only_for(&side),
        Some(ReadOnlyReason::ConflictCopy),
        "{:?}",
        a.status()
    );
    assert!(
        released_within(&a, &side, 5),
        "{:?}",
        a.lease_state_of(&side)
    );
    // Past the grace period: phase 2 of `side`'s manifest is not this server's to run now.
    for _ in 0..20 {
        e.advance(2);
        poll_with(&e, &mut a, TickOptions::default());
        assert_eq!(held(&a, &side), None, "{:?}", a.compaction_status());
    }
    assert_eq!(manifests(&e), 1);
}

// O-c: an unreadable record is not a released one.

#[test]
fn an_unreadable_record_keeps_mains_held_elsewhere_note() {
    let e = env();
    released_project(&e);
    // Another server's record of `main`, live (unreleased).
    let path = leases(&e).join(names::branch_record(MAIN));
    let mut r = record::decode_branch(&fs::read(&path).unwrap()).unwrap();
    let other = "b".repeat(64);
    (r.server_id, r.holder, r.epoch, r.released) = (other.clone(), other, r.epoch + 1, false);
    fs::write(&path, record::encode_branch(&r)).unwrap();
    let mut a = e.open("a");
    let err = try_once(&mut a, "a1", MAIN, vec![asset("/m/a.mov")]).unwrap_err();
    assert_eq!(reason(&err), "LEASE_HELD", "{err:?}");
    // Torn mid-write (as a sync client or a crash leaves it): who holds it cannot be read.
    let mut torn = fs::read(&path).unwrap();
    torn[40] ^= 0xff;
    fs::write(&path, &torn).unwrap();
    for _ in 0..3 {
        e.advance(6);
        poll_with(&e, &mut a, OFF);
        assert!(
            matches!(a.lease_state(), LeaseState::HeldElsewhere { .. }),
            "{:?}",
            a.lease_state()
        );
        assert_eq!(a.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    }
}

// O-d: D2's "a lease with a pending gate is not idle-released".

#[test]
fn a_lease_whose_gate_is_pending_is_not_idle_released() {
    let e = env();
    released_project(&e);
    // Another server writes `main` last: A's next acquisition waits for the folder (10 s).
    let mut b = e.open("b");
    try_on(&e, &mut b, "b1", MAIN, vec![asset("/m/b.mov")]).unwrap();
    e.flush(&mut b);
    b.close().unwrap();
    let mut a = e.open("a");
    assert!(a.acquire_for_test(MAIN));
    assert_eq!(a.read_only_for(MAIN), Some(ReadOnlyReason::CatchingUp));
    // No pass lifts the gate (no poll): past the 30 s window, the lease is kept.
    e.advance_stepped(&tables(&[&a]), 35);
    assert!(
        !released_within(&a, MAIN, 1),
        "released while catching up: {:?}, {:?}",
        a.lease_state(),
        a.read_only_for(MAIN)
    );
    assert!(held(&a, MAIN).is_some());
    // The gate lifts at the next poll; then the window runs.
    poll_with(&e, &mut a, OFF);
    assert_eq!(a.read_only_for(MAIN), None);
    e.advance_stepped(&tables(&[&a]), 35);
    assert!(released_within(&a, MAIN, 5), "{:?}", a.lease_state());
}

/// S writes `side` past the trigger (its manifest written) and stops: its leases idle-release.
/// Then T opens, its grace period 5 s. `(s, t, side)`.
fn handed_over(e: &Env) -> (Store, Store, String) {
    released_project(e);
    let mut s = e.open("a");
    s.set_compaction_grace_for_test(Duration::from_secs(3600));
    let side = side_with_manifest(e, &mut s);
    e.advance_stepped(&tables(&[&s]), 35);
    poll_with(e, &mut s, OFF);
    assert!(
        released_within(&s, &side, 5),
        "{:?}",
        s.lease_state_of(&side)
    );
    assert!(released_within(&s, MAIN, 5), "{:?}", s.lease_state());
    let mut t = e.open("b");
    t.set_compaction_grace_for_test(Duration::from_secs(5));
    (s, t, side)
}

// Round 4, O3: the pass that lifts a run's gate fails after the run took its leases.

#[test]
fn a_run_whose_lifting_pass_fails_lets_go_of_what_it_took() {
    let e = env();
    let (_s, mut t, side) = handed_over(&e);
    t.fail_next_compaction_at(CompactFail::RunImportPass);
    let mut failed = false;
    for _ in 0..30 {
        e.advance(2);
        t.poll_now_for_test();
        if t.tick_with(e.clock.now(), TickOptions::default()).is_err() {
            failed = true;
            break;
        }
    }
    assert!(failed, "{:?}", t.compaction_status());
    assert_eq!(held(&t, &side), None, "{:?}", t.lease_state_of(&side));
    assert_eq!(held(&t, MAIN), None, "{:?}", t.lease_state());
    assert_ne!(t.read_only_for(MAIN), Some(ReadOnlyReason::CatchingUp));
    // The next run takes them again and finishes.
    let mut finished = false;
    for _ in 0..10 {
        e.advance(2);
        if !poll_with(&e, &mut t, TickOptions::default())
            .compact
            .finished
            .is_empty()
        {
            finished = true;
            break;
        }
    }
    assert!(finished, "{:?}", t.compaction_status());
}

/// `dir` read-only while it lives: nothing in it can be deleted (a plain I/O failure).
#[cfg(unix)]
struct ReadOnlyDir(PathBuf);

#[cfg(unix)]
impl ReadOnlyDir {
    fn new(dir: PathBuf) -> ReadOnlyDir {
        set_mode(&dir, 0o555);
        ReadOnlyDir(dir)
    }
}

#[cfg(unix)]
impl Drop for ReadOnlyDir {
    fn drop(&mut self) {
        set_mode(&self.0, 0o755);
    }
}

#[cfg(unix)]
fn set_mode(dir: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
}

/// The steps of `r` that waited because a delete failed.
#[cfg(unix)]
fn failed_deletes(r: &fin_store::TickReport) -> usize {
    failed_deletes_in(&r.compact)
}

/// The steps of a run's report `r` that waited because a delete failed.
#[cfg(unix)]
fn failed_deletes_in(r: &fin_store::CompactReport) -> usize {
    let w = &r.waiting;
    w.iter()
        .filter(|(_, why)| why.contains("cannot delete"))
        .count()
}

// Round 5 (1): a kept orphan pack is looked at again every 60 s, taking leases; once they
// are released it is parked as a waiting phase 2 is.

/// A kept orphan pack of `side` (no manifest names it; its delete fails: `side`'s segments
/// read-only while the guard lives), looked at with leases until they idle-release, then
/// parked: twelve more minutes leave both records. `(a, side, guard, packs of side)`.
#[cfg(unix)]
fn parked_orphan(e: &Env) -> (Store, String, ReadOnlyDir, impl Fn() -> usize) {
    let (mut a, side) = synced_side(e);
    // As a crash between the packs and the manifest leaves it: no manifest names the pack.
    for f in fs::read_dir(e.dir.join(".finisher/compaction")).unwrap() {
        fs::remove_file(f.unwrap().path()).unwrap();
    }
    let dir = e.dir.join(".finisher/segments").join(&side);
    let packs = {
        let dir = dir.clone();
        move || {
            let files = fs::read_dir(&dir).unwrap().flatten();
            files
                .filter(|f| {
                    fin_store::segment::decode(&fs::read(f.path()).unwrap())
                        .is_ok_and(|s| s.header.pack)
                })
                .count()
        }
    };
    assert_eq!(packs(), 1);
    // Its delete fails: the orphan is kept, and looked at again later.
    let ro = ReadOnlyDir::new(dir);
    let mut looks = 0;
    for _ in 0..72 {
        e.advance(10);
        looks += failed_deletes(&poll_with(e, &mut a, TickOptions::default()));
    }
    assert!(
        looks >= 5,
        "the orphan was looked at: {:?}",
        a.compaction_status()
    );
    assert!(released_within(&a, MAIN, 2), "{:?}", a.lease_state());
    assert!(
        released_within(&a, &side, 2),
        "{:?}",
        a.lease_state_of(&side)
    );
    // Released, it is not looked at with leases: twelve more minutes leave both records.
    let (main_rec, side_rec) = (record(e, MAIN), record(e, &side));
    let mut again = 0;
    for _ in 0..72 {
        e.advance(10);
        again += failed_deletes(&poll_with(e, &mut a, TickOptions::default()));
        assert!(record(e, MAIN) == main_rec, "main's record changed");
        assert!(record(e, &side) == side_rec, "{side}'s record changed");
    }
    assert_eq!(again, 0, "{:?}", a.compaction_status());
    (a, side, ro, packs)
}

#[cfg(unix)]
#[test]
fn a_kept_orphan_pack_lets_main_and_its_branch_idle_release_and_stay_released() {
    let e = env();
    let (mut a, _side, ro, packs) = parked_orphan(&e);
    // The folder writable again, the long fallback looks once more and deletes it.
    drop(ro);
    let mut deleted = 0;
    for _ in 0..(COMPACT_PARKED_RETRY.as_secs() / 30 + 4) {
        e.advance(30);
        deleted += poll_with(&e, &mut a, TickOptions::default())
            .compact
            .deleted;
        if deleted > 0 {
            break;
        }
    }
    assert_eq!(deleted, 1, "{:?}", a.compaction_status());
    assert_eq!(packs(), 0);
}

// Round 6 (optional 4): an asked-for run (`fin project compact`) looks at a parked orphan.

#[cfg(unix)]
#[test]
fn an_asked_for_run_unparks_a_parked_orphan() {
    let e = env();
    let (mut a, _side, _ro, packs) = parked_orphan(&e);
    let r = a.compact(true).unwrap();
    assert_eq!(
        failed_deletes_in(&r),
        1,
        "an asked-for run left it parked: {r:?}"
    );
    assert_eq!(packs(), 1);
}

// Round 5 (2): a step parked after a plain I/O failure on an idle server is retried with
// leases once per `COMPACT_PARKED_RETRY`, no more, so the folder still converges.

#[cfg(unix)]
#[test]
fn a_phase_2_parked_after_a_failed_delete_is_retried_once_per_parked_retry() {
    let e = env();
    let (mut a, side) = synced_side(&e);
    let ro = ReadOnlyDir::new(e.dir.join(".finisher/segments").join(&side));
    // Phase 2 cannot delete the segments it replaces: it waits, retried every 60 s while
    // `main` and the branch are held, and parked once they idle-release.
    let (mut t, mut last) = (0, None);
    for _ in 0..72 {
        e.advance(10);
        t += 10;
        if failed_deletes(&poll_with(&e, &mut a, TickOptions::default())) > 0 {
            last = Some(t);
        }
    }
    let last = last.unwrap_or_else(|| panic!("phase 2 waited: {:?}", a.compaction_status()));
    assert!(released_within(&a, MAIN, 2), "{:?}", a.lease_state());
    assert!(
        released_within(&a, &side, 2),
        "{:?}",
        a.lease_state_of(&side)
    );
    let quiet = |a: &mut Store, t: &mut u64, until: u64| {
        let (main_rec, side_rec) = (record(&e, MAIN), record(&e, &side));
        while *t + 30 < until {
            e.advance(30);
            *t += 30;
            let r = poll_with(&e, a, TickOptions::default());
            assert!(
                r.compact.waiting.is_empty(),
                "retried at {t} s: {:?}",
                r.compact
            );
            assert!(
                record(&e, MAIN) == main_rec,
                "main's record changed at {t} s"
            );
            assert!(
                record(&e, &side) == side_rec,
                "the branch's record changed at {t} s"
            );
        }
    };
    let every = COMPACT_PARKED_RETRY.as_secs();
    quiet(&mut a, &mut t, last + every);
    // At the interval: one retry, with its leases, let go when the run ends.
    let (main_rec, side_rec) = (record(&e, MAIN), record(&e, &side));
    let (mut retries, mut at) = (0, 0);
    for _ in 0..4 {
        e.advance(30);
        t += 30;
        let n = failed_deletes(&poll_with(&e, &mut a, TickOptions::default()));
        if n > 0 {
            at = t;
        }
        retries += n;
    }
    assert_eq!(retries, 1, "{:?}", a.compaction_status());
    assert!(record(&e, MAIN) != main_rec && record(&e, &side) != side_rec);
    assert_eq!(held(&a, MAIN), None, "{:?}", a.lease_state());
    assert_eq!(held(&a, &side), None, "{:?}", a.lease_state_of(&side));
    // Parked again: quiet until the next interval.
    quiet(&mut a, &mut t, at + every / 2);
    // The folder writable again, the next retry finishes.
    drop(ro);
    let mut finished = false;
    for _ in 0..(every / 60 + 4) {
        e.advance(30);
        if !poll_with(&e, &mut a, TickOptions::default())
            .compact
            .finished
            .is_empty()
        {
            finished = true;
            break;
        }
    }
    assert!(finished, "{:?}", a.compaction_status());
    assert_eq!(manifests(&e), 0);
}
