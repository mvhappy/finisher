//! The switch (U2 stage 3 Task 5a; spec 4 §4.9.3, §4.9.2 "Fork and conflict-copy scope"): the
//! store takes `main`'s lease through `leases/`, and every reader of the old lease files moves
//! with it.
//!
//! - A new project writes `leases/main.json` (record v4), `leases/main.claim-*` and its beat
//!   `leases/<deviceHash>.beat`, and never `lease.json`, a `lease.claim-*` or `lease.lock`; a
//!   held lease stays alive for another server by its beat.
//! - A commit trusts a shared fence pass for 1 s, and never holds the database's write lock
//!   while the pass waits on the folder (moved from `tests/lease.rs`, where they drove the
//!   project lease).
//! - Rewind condition (c) per branch: `tests/integration_rewind.rs` and the unit tests of
//!   `import::rewind`.
//! - `leases/` is scanned: a sync client's copy of `leases/<b>.json` or of a `leases/<b>.claim-*`
//!   is branch `b`'s `CONFLICT_COPY`; a copy of a beat or a probe is listed only; any other
//!   conflict copy there is the project's.

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use fin_core::CoreError;
use fin_store::lease::{LeaseState, beat, claim, names, record};
use fin_store::{BranchCreate, MAIN, ReadOnlyReason, Store};
use integration_support::{Env, asset, commit, env, held_epoch, insert, tg};

fn dot(e: &Env) -> PathBuf {
    e.dir.join(".finisher")
}

fn leases(e: &Env) -> PathBuf {
    dot(e).join(names::LEASES_DIR)
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.map(|x| x.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Every file under `dir`, recursively.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    for x in rd {
        let p = x.unwrap().path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[test]
fn a_new_project_writes_only_the_branch_lease_files() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/1.mov")]);
    e.flush(&mut a);
    let own = a.device_hash_for_test();

    let root = names_in(&dot(&e));
    assert!(!root.iter().any(|n| n == "lease.json"), "{root:?}");
    assert!(
        !root.iter().any(|n| n.starts_with("lease.claim-")),
        "{root:?}"
    );
    assert!(
        root.contains(&names::probe(&own)),
        "the probe is named by the device hash: {root:?}"
    );
    assert!(!root.iter().any(|n| n.contains(a.server_id())), "{root:?}");

    let files = names_in(&leases(&e));
    assert!(files.contains(&"main.json".to_string()), "{files:?}");
    assert!(files.contains(&names::branch_claim(MAIN, 1)), "{files:?}");
    assert!(files.contains(&names::beat(&own)), "{files:?}");
    let rec = record::decode_branch(&fs::read(leases(&e).join("main.json")).unwrap())
        .expect("a v4 record");
    assert_eq!((rec.server_id.as_str(), rec.epoch), (own.as_str(), 1));
    assert!(!rec.released);
    let b =
        beat::decode(&fs::read(leases(&e).join(names::beat(&own))).unwrap()).expect("a v1 beat");
    assert_eq!(b.server_id, own);
    assert_eq!(b.run, rec.run);

    // No raw server id in any lease byte; no `lease.lock` in the server data.
    for f in walk(&leases(&e)) {
        let bytes = fs::read(&f).unwrap();
        let raw = a.server_id().as_bytes();
        assert!(
            !bytes.windows(raw.len()).any(|w| w == raw),
            "{f:?} holds the server id"
        );
    }
    let data = walk(&e.data("a"));
    assert!(!data.iter().any(|p| p.ends_with("lease.lock")), "{data:?}");
    assert!(data.iter().any(|p| p.ends_with("beat.lock")), "{data:?}");

    // A clean close releases `main`'s record (v4), and still writes no project-scope file.
    a.close().unwrap();
    let rec = record::decode_branch(&fs::read(leases(&e).join("main.json")).unwrap()).unwrap();
    assert!(rec.released);
    assert!(!dot(&e).join("lease.json").exists());
}

#[test]
fn a_held_lease_is_alive_by_its_beat_and_stale_without_it() {
    let e = env();
    let a = e.create("a");
    let mut b = e.open("b");
    assert!(
        matches!(b.lease_state(), LeaseState::HeldElsewhere { epoch: 1, .. }),
        "{:?}",
        b.lease_state()
    );
    let beats = a.lease().expect("holding").heartbeats();
    // Long past stale-after (45 s): A's beat keeps it held.
    e.advance_held(&a, 60);
    e.poll(&mut b);
    assert!(
        matches!(b.lease_state(), LeaseState::HeldElsewhere { epoch: 1, .. }),
        "{:?}",
        b.lease_state()
    );
    assert!(a.lease().unwrap().heartbeats() > beats, "A beat");
    assert_eq!(held_epoch(&a), Some(1));

    // A's beats stop: B takes `main` over, at epoch 2.
    a.lease().unwrap().fail_heartbeats(u32::MAX);
    let mut waited = 0;
    while held_epoch(&b).is_none() {
        assert!(waited <= 120, "not taken: {:?}", b.lease_state());
        e.advance(2);
        waited += 2;
        e.poll(&mut b);
        // Leases are acquired on demand (U2 stage 3 Task 6): try as a write would.
        b.acquire_for_test(fin_store::MAIN);
    }
    assert_eq!(held_epoch(&b), Some(2));
    assert!(leases(&e).join(names::branch_claim(MAIN, 2)).exists());
    assert!(!dot(&e).join("lease.json").exists());
}

/// Moved from `tests/lease.rs`: a commit trusts a full fence (a shared pass: one listing of
/// `leases/`) for 1 s; a lease lost meanwhile is still refused (the in-memory part).
#[test]
fn commit_trusts_a_fence_pass_for_one_second() {
    let e = env();
    let mut a = e.create("a");
    let dir = leases(&e);
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    // The table's first beat, and its pass, at the clock's start: the next is not due until
    // 5 s, past this test's commits, so no beat's pass lands among them however late its
    // thread runs (a late first beat's trust let t1 skip its pass, #859).
    let table = a.lease().expect("holding").scheduler().clone();
    assert!(table.wait_attempts(1) >= 1);
    e.advance_held(&a, 2);
    let before = claim::listings_for_test(&dir);
    commit(&mut a, "t1", vec![asset("/m/1.mov")]);
    commit(&mut a, "t2", vec![asset("/m/2.mov")]);
    assert_eq!(
        claim::listings_for_test(&dir) - before,
        1,
        "the second commit trusted the first pass"
    );
    e.advance_held(&a, 2);
    let before = claim::listings_for_test(&dir);
    commit(&mut a, "t3", vec![asset("/m/3.mov")]);
    assert!(claim::listings_for_test(&dir) > before);
    a.lease().unwrap().fail_heartbeats(u32::MAX);
    e.advance(21);
    // Lost (self-fenced) before the write starts: the write takes the lease again, at a new
    // epoch (U2 stage 3 Task 6); a lease lost after its fence is `LEASE_LOST`
    // (`tests/lease_store_branch.rs`).
    assert_eq!(held_epoch(&a), None);
    integration_support::try_commit(&mut a, "t4", vec![asset("/m/4.mov")]).unwrap();
    assert_eq!(held_epoch(&a), Some(2), "{:?}", a.lease_state());
}

/// Moved from `tests/lease.rs`: while a commit's fence pass waits on the share, the database
/// stays writable.
#[test]
fn commit_does_not_hold_the_database_lock_during_a_blocked_fence_pass() {
    let e = env();
    let mut a = e.create("a");
    let db = a.db_path().to_path_buf();
    // Past the 1 s a commit trusts the last pass (create's import's, or a beat's). Should a beat
    // run the next pass instead, it takes the hook: the commit's pass then waits for it, still
    // outside the database lock.
    e.advance_held(&a, 2);
    e.clock.advance(Duration::from_millis(1_100));
    let (entered, wait_entered) = mpsc::channel();
    let (go, wait_go) = mpsc::channel::<()>();
    a.lease()
        .expect("holding")
        .scheduler()
        .during_next_pass(move || {
            entered.send(()).unwrap();
            wait_go.recv().unwrap();
        });
    let committer = std::thread::spawn(move || {
        integration_support::try_commit(&mut a, "t1", vec![asset("/m/1.mov")]).map(|c| c.rev)
    });
    wait_entered.recv_timeout(Duration::from_secs(10)).unwrap();
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.busy_timeout(Duration::ZERO).unwrap();
    conn.execute_batch("BEGIN IMMEDIATE; ROLLBACK;")
        .expect("no write lock held across the fence pass");
    go.send(()).unwrap();
    assert_eq!(committer.join().unwrap().unwrap(), 1);
}

fn branch(s: &mut Store, name: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: format!("b-{name}"),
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

fn tx_on(s: &Store, id: &str, branch: &str, ops: Vec<fin_core::Op>) -> fin_core::Tx {
    fin_core::Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: s.head(branch),
        schema_version: fin_core::SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

/// `name` with a Dropbox marker before its extension.
fn dropbox(name: &str) -> String {
    let (stem, ext) = name.split_once('.').unwrap();
    format!("{stem} (Bob's conflicted copy 2026-11-26).{ext}")
}

#[test]
fn conflict_copies_of_branch_lease_files_scope_to_their_branch() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/1.mov")]);
    let one = branch(&mut a, "one");
    let a1 = tg(&a, "a1");
    e.flush(&mut a);
    let own = a.device_hash_for_test();
    let dir = leases(&e);
    let cc = ReadOnlyReason::ConflictCopy;
    let rec = fs::read(dir.join("main.json")).unwrap();

    // `leases/` is scanned: a copy of `one`'s record scopes to `one` only.
    let copy = dir.join(dropbox(&names::branch_record(&one)));
    fs::write(&copy, &rec).unwrap();
    let r = a.import().unwrap();
    assert!(
        r.foreign
            .iter()
            .any(|f| f.path.file_name() == copy.file_name()),
        "{:?}",
        r.foreign
    );
    assert_eq!(a.read_only(), None);
    assert_eq!(a.read_only_for(&one), Some(cc));
    assert_eq!(a.read_only_for(MAIN), None);
    let err: CoreError = a
        .commit(tx_on(&a, "o1", &one, vec![insert(0, &a1)]))
        .unwrap_err()
        .into();
    assert_eq!(err.details["reason"], "CONFLICT_COPY", "{err:?}");
    assert_eq!(err.details["scope"], one.as_str());
    commit(&mut a, "m1", vec![asset("/m/2.mov")]);
    fs::remove_file(&copy).unwrap();
    a.import().unwrap();
    assert_eq!(a.read_only_for(&one), None);

    // A copy of a claim of `main` scopes to `main` (its subtree is the whole project).
    let claim = dir.join(names::branch_claim(MAIN, 1));
    let copy = dir.join(format!("{} 2", names::branch_claim(MAIN, 1)));
    fs::copy(&claim, &copy).unwrap();
    a.import().unwrap();
    assert_eq!(a.read_only_for(MAIN), Some(cc));
    assert_eq!(
        a.status().branches[0].read_only.as_ref().map(|r| r.reason),
        Some(cc)
    );
    fs::remove_file(&copy).unwrap();
    a.import().unwrap();
    assert_eq!(a.read_only(), None);

    // Copies of a beat and of a probe are listed only.
    let beat_copy = dir.join(dropbox(&names::beat(&own)));
    fs::copy(dir.join(names::beat(&own)), &beat_copy).unwrap();
    let probe_copy = dot(&e).join(format!("{} (Bob's conflicted copy)", names::probe(&own)));
    fs::write(&probe_copy, b"").unwrap();
    let r = a.import().unwrap();
    for c in [&beat_copy, &probe_copy] {
        assert!(
            r.foreign
                .iter()
                .any(|f| f.path.file_name() == c.file_name() && f.conflict_copy.is_some()),
            "{c:?} in {:?}",
            r.foreign
        );
    }
    assert_eq!(a.read_only(), None);
    assert_eq!(a.read_only_for(&one), None);
    fs::remove_file(&beat_copy).unwrap();
    fs::remove_file(&probe_copy).unwrap();

    // Any other conflict copy in `leases/` is the project's.
    let seg = fin_store::names::SegmentName::new(1, 1, 1, "abcdefabcdef").unwrap();
    let stray = dir.join(dropbox(&seg.to_string()));
    fs::write(&stray, b"x").unwrap();
    a.import().unwrap();
    assert_eq!(a.read_only(), Some(cc));
    fs::remove_file(&stray).unwrap();

    // The old root names stay recognised (`OLD_LAYOUT` folders): `lease.json` itself is not
    // foreign, its copy is the project's.
    fs::write(dot(&e).join("lease.json"), [0u8; 512]).unwrap();
    let r = a.import().unwrap();
    assert!(
        !r.foreign.iter().any(|f| f.path.ends_with("lease.json")),
        "{:?}",
        r.foreign
    );
    assert_eq!(a.read_only(), None);
    let old_copy = dot(&e).join("lease (Bob's conflicted copy).json");
    fs::write(&old_copy, b"{}").unwrap();
    a.import().unwrap();
    assert_eq!(a.read_only(), Some(cc));
}

/// A store that lets `main`'s lease go while it lives (here: a test lease replaces it; a newer
/// format or a twin does the same) has its table release the record (Task 3's let-go), unless
/// rows are still unexported: then the record is left unreleased to go stale, as a dropped
/// project lease always was, so those rows stay this server's to export.
#[test]
fn a_lease_let_go_with_rows_unexported_is_left_to_go_stale() {
    let main = |e: &Env| {
        record::decode_branch(&fs::read(leases(e).join("main.json")).unwrap()).expect("v4")
    };
    for unexported in [false, true] {
        let e = env();
        let mut a = e.create("a");
        commit(&mut a, "t1", vec![asset("/m/1.mov")]);
        if !unexported {
            e.flush(&mut a);
        }
        let table = a.lease().expect("holding").scheduler().clone();
        a.set_test_lease(9, true);
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while table.held() > 0 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(table.held(), 0, "unexported {unexported}: out of the table");
        let rec = main(&e);
        assert_eq!(rec.epoch, 1);
        assert_eq!(rec.released, !unexported, "unexported {unexported}");
        let mut b = e.open("b");
        e.poll_try(&mut b);
        assert_eq!(
            held_epoch(&b).is_some(),
            !unexported,
            "unexported {unexported}: {:?}",
            b.lease_state()
        );
    }
}

/// Rows an earlier run of this server left unexported keep `main`'s record unreleased when the
/// lease is let go, as rows this run committed do (`Activity::set_unexported`, seeded at open
/// and at every acquisition from the database).
#[test]
fn rows_left_unexported_by_an_earlier_run_keep_the_record_unreleased() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/1.mov")]);
    drop(a); // not exported: the record is left for the restart to re-take
    let mut a2 = e.open("a");
    // Same process: not the restart shortcut (another run's); its first poll or write takes
    // it back at once (U2 stage 3 Task 6).
    assert!(a2.acquire_for_test(MAIN), "re-taken at once");
    assert!(
        !integration_support::folder_tx_ids(&e.dir).contains(&"t1".to_string()),
        "t1 still unexported"
    );
    let table = a2.lease().expect("holding").scheduler().clone();
    a2.set_test_lease(9, true); // a twin or a newer format lets the lease go
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while table.held() > 0 && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(table.held(), 0, "let go");
    let rec = record::decode_branch(&fs::read(leases(&e).join("main.json")).unwrap()).unwrap();
    assert!(
        !rec.released,
        "released with t1 unexported in this server's database: {rec:?}"
    );
    assert_eq!(table.released(), 0);
}
