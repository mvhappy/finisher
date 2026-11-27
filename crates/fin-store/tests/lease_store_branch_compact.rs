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
//!   user wrote after a `CATCHING_UP` hold is kept when the run ends (O2).

mod integration_support;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::{LeaseState, MonoClock, names, record};
use fin_store::{BranchCreate, CompactFail, MAIN, ReadOnlyReason, Store, TickOptions};
use integration_support::{Env, asset, commit, edit_project_file, env};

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

#[test]
fn a_waiting_phase_2_on_a_sync_folder_lets_main_and_its_branch_idle_release() {
    let e = env();
    released_project(&e);
    edit_project_file(&e.dir, |f| {
        f.insert("storageOverride".into(), "sync:dropbox".into());
    });
    let mut a = e.open("a");
    a.set_compaction_grace_for_test(Duration::from_secs(30));
    let side = side_with_manifest(&e, &mut a);
    assert!(held(&a, MAIN).is_some() && held(&a, &side).is_some());
    // The pack has not arrived (as on a sync folder): phase 2 waits, retried every 60 s.
    let away = e.root.join("away");
    fs::create_dir_all(&away).unwrap();
    let dir = e.dir.join(".finisher/segments").join(&side);
    let pack = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|f| f.path())
        .find(|p| fin_store::segment::decode(&fs::read(p).unwrap()).is_ok_and(|s| s.header.pack))
        .unwrap();
    fs::rename(&pack, away.join(pack.file_name().unwrap())).unwrap();
    // Twelve minutes (the window is ten on a sync folder), a poll every 10 s.
    let mut waits = 0;
    for _ in 0..72 {
        e.advance(10);
        waits += poll_with(&e, &mut a, TickOptions::default())
            .compact
            .waiting
            .len();
    }
    assert!(waits >= 5, "phase 2 waited: {:?}", a.compaction_status());
    assert!(released_within(&a, MAIN, 2), "{:?}", a.lease_state());
    assert!(
        released_within(&a, &side, 2),
        "{:?}",
        a.lease_state_of(&side)
    );
    // Released, the step is not retried on a timer: twelve more minutes with the pack still
    // missing leave both records as they are (B1, round 4).
    let record = |b: &str| fs::read(leases(&e).join(names::branch_record(b))).unwrap();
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
    // The pack arrives: phase 2 runs again and finishes.
    fs::rename(away.join(pack.file_name().unwrap()), &pack).unwrap();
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

// O-a: a foreign branch a run took is released at the run's end.

#[test]
fn a_branch_taken_for_phase_2_is_released_when_the_run_ends() {
    let e = env();
    released_project(&e);
    let mut s = e.open("a");
    s.set_compaction_grace_for_test(Duration::from_secs(3600));
    let side = side_with_manifest(&e, &mut s);
    // S stops: its leases idle-release.
    e.advance(35);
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
    e.advance(35);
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
        assert_eq!(a.read_only(), Some(ReadOnlyReason::LeaseHeld));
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
    assert_eq!(a.read_only(), Some(ReadOnlyReason::CatchingUp));
    // No pass lifts the gate (no poll): past the 30 s window, the lease is kept.
    e.advance(35);
    assert!(!released_within(&a, MAIN, 1), "released while catching up");
    assert!(held(&a, MAIN).is_some());
    // The gate lifts at the next poll; then the window runs.
    poll_with(&e, &mut a, OFF);
    assert_eq!(a.read_only(), None);
    e.advance(35);
    assert!(released_within(&a, MAIN, 5), "{:?}", a.lease_state());
}

/// S writes `side` past the trigger (its manifest written) and stops: its leases idle-release.
/// Then T opens, its grace period 5 s. `(s, t, side)`.
fn handed_over(e: &Env) -> (Store, Store, String) {
    released_project(e);
    let mut s = e.open("a");
    s.set_compaction_grace_for_test(Duration::from_secs(3600));
    let side = side_with_manifest(e, &mut s);
    e.advance(35);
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
    assert_ne!(t.read_only(), Some(ReadOnlyReason::CatchingUp));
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
