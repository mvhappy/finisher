//! The store holds a lease per branch (U2 stage 3 Task 6; spec 4 §4.9.3 "Acquisition on
//! demand", "A write that stages several branches", "Merging a phone's branch", §4.9.5
//! "Segments"):
//!
//! - a write to a branch this server does not hold acquires that branch's lease first, outside
//!   the database lock; reads never acquire; an open acquires nothing but the restart
//!   shortcut's re-takes;
//! - a new branch is leased at its create, its `branch` record at that first epoch;
//! - recovery's `--create` (the one multi-branch write) acquires its set in id order, all or
//!   nothing, and a lease lost in the set rolls the whole write back;
//! - a merge, pick or revert takes only its target's lease;
//! - epochs are per branch (`txs.epoch`, a segment's epoch);
//! - two servers write different branches of one folder; the same branch is `LEASE_HELD`
//!   `{branch, holder}`;
//! - a twin or a newer project file drops every lease; a takeover takes one named branch;
//! - the write fence holds off an idle release; a lease already lost at a write's start is
//!   acquired again, never `LEASE_LOST`.

mod integration_support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::authority::HeldLease;
use fin_store::lease::{LeaseState, LostKind, names, record};
use fin_store::{BranchCreate, MAIN, Store};
use integration_support::{Env, asset, commit, env, try_commit};
use rusqlite::Connection;

fn leases(e: &Env) -> PathBuf {
    e.dir.join(".finisher").join(names::LEASES_DIR)
}

fn record_of(e: &Env, branch: &str) -> Option<record::BranchRecord> {
    let bytes = fs::read(leases(e).join(names::branch_record(branch))).ok()?;
    record::decode_branch(&bytes)
}

fn held(s: &Store, branch: &str) -> Option<u64> {
    match s.lease_state_of(branch) {
        LeaseState::Held { epoch } => Some(epoch),
        _ => None,
    }
}

/// A commit to `branch`; one refused `CATCHING_UP` (the ordering rule after acquiring a branch
/// another server held: the 10 s directory-cache wait) is retried once the wait is over.
fn try_on(
    e: &Env,
    s: &mut Store,
    id: &str,
    branch: &str,
    ops: Vec<Op>,
) -> Result<CommittedTx, CoreError> {
    match try_once(s, id, branch, ops.clone()) {
        Err(err) if err.details["reason"] == "CATCHING_UP" => {
            e.advance(11);
            e.poll(s);
            try_once(s, id, branch, ops)
        }
        r => r,
    }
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

fn on(e: &Env, s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> CommittedTx {
    try_on(e, s, id, branch, ops).unwrap()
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

/// `txs.epoch` of `tx_id`.
fn tx_epoch(s: &Store, tx_id: &str) -> u64 {
    Connection::open(s.db_path())
        .unwrap()
        .query_row("SELECT epoch FROM txs WHERE tx_id = ?1", [tx_id], |r| {
            r.get(0)
        })
        .unwrap()
}

/// The epochs in the headers of `segments/<branch>/`'s segments.
fn segment_epochs(e: &Env, branch: &str) -> Vec<u64> {
    let dir = e.dir.join(".finisher").join("segments").join(branch);
    let mut v: Vec<u64> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| fin_store::segment::decode(&fs::read(f.path()).ok()?).ok())
        .map(|s| s.header.epoch)
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// A project created by `a` and released at once: its next open holds no lease.
fn released_project(e: &Env) {
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    a.close().unwrap();
}

#[test]
fn open_acquires_nothing_and_a_write_acquires_its_branch() {
    let e = env();
    released_project(&e);
    let mut a = e.open("a");
    assert_eq!(held(&a, MAIN), None, "{:?}", a.lease_state_of(MAIN));
    assert!(
        record_of(&e, MAIN).unwrap().released,
        "the open took nothing"
    );
    // Reads never acquire.
    a.snapshot(MAIN).unwrap();
    e.poll(&mut a);
    assert_eq!(held(&a, MAIN), None);
    assert!(record_of(&e, MAIN).unwrap().released);
    assert_eq!(
        a.read_only(),
        None,
        "not held is not read-only: a write acquires"
    );
    // The write acquires `main` (one epoch above the released record's) and commits there.
    on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
    assert_eq!(held(&a, MAIN), Some(2));
    assert_eq!(tx_epoch(&a, "t1"), 2);
    let rec = record_of(&e, MAIN).unwrap();
    assert_eq!((rec.epoch, rec.released), (2, false));
}

#[test]
fn a_restart_re_takes_only_the_branches_with_rows_unexported() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "mk", "side");
    let other = branch(&mut a, "mk2", "other");
    e.flush(&mut a);
    // `side` gets a row that is never exported; the process dies (no close).
    on(&e, &mut a, "s1", &side, vec![asset("/m/s.mov")]);
    drop(a);
    fin_store::lease::forget_process_for_test(&e.dir.join(".finisher"));
    let a = e.open("a");
    // Re-taken at a fresh epoch: `side` (rows unexported); released: `main`, `other`.
    assert_eq!(held(&a, &side), Some(2), "{:?}", a.lease_state_of(&side));
    assert_eq!(held(&a, MAIN), None);
    assert_eq!(held(&a, &other), None);
    assert!(record_of(&e, MAIN).unwrap().released);
    assert!(record_of(&e, &other).unwrap().released);
}

#[test]
fn the_acquisition_runs_outside_the_database_lock() {
    let e = env();
    released_project(&e);
    let mut a = e.open("a");
    let db = a.db_path().to_path_buf();
    let free = Arc::new(AtomicBool::new(false));
    let seen = free.clone();
    // Right before the acquisition's claim, another connection takes the write lock at once.
    fin_store::lease::before_next_claim_for_test(&leases(&e), move || {
        let c = Connection::open(&db).unwrap();
        c.busy_timeout(Duration::ZERO).unwrap();
        seen.store(
            c.execute_batch("BEGIN IMMEDIATE; ROLLBACK;").is_ok(),
            Ordering::SeqCst,
        );
    });
    on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
    assert!(
        free.load(Ordering::SeqCst),
        "the claim ran under the write lock"
    );
}

#[test]
fn a_new_branch_is_leased_at_its_create_and_its_record_carries_that_epoch() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "mk", "side");
    // A fresh id: no record, no claims before; its first lease epoch is 1.
    assert_eq!(held(&a, &side), Some(1));
    let rec = record_of(&e, &side).unwrap();
    assert_eq!((rec.epoch, rec.released), (1, false));
    assert_eq!(
        tx_epoch(&a, "mk"),
        1,
        "the branch record's epoch is its lease's"
    );
    // Its own writes stay on its own lease, `main`'s on `main`'s.
    on(&e, &mut a, "s1", &side, vec![asset("/m/s.mov")]);
    assert_eq!(tx_epoch(&a, "s1"), 1);
}

#[test]
fn epochs_are_per_branch_in_txs_and_in_segments() {
    let e = env();
    released_project(&e);
    let mut a = e.open("a");
    on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
    assert_eq!(held(&a, MAIN), Some(2));
    let side = branch(&mut a, "mk", "side");
    on(&e, &mut a, "s1", &side, vec![asset("/m/s.mov")]);
    on(&e, &mut a, "t2", MAIN, vec![asset("/m/2.mov")]);
    assert_eq!(
        (
            tx_epoch(&a, "t1"),
            tx_epoch(&a, "t2"),
            tx_epoch(&a, "mk"),
            tx_epoch(&a, "s1")
        ),
        (2, 2, 1, 1)
    );
    e.flush(&mut a);
    assert_eq!(segment_epochs(&e, &side), vec![1]);
    assert_eq!(segment_epochs(&e, MAIN), vec![1, 2]);
}

#[test]
fn two_servers_write_different_branches_and_the_same_one_is_lease_held() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "mk", "side");
    e.flush(&mut a);
    a.close().unwrap();
    let mut a = e.open("a");
    let mut b = e.open("b");
    on(&e, &mut b, "b1", &side, vec![asset("/m/b.mov")]);
    on(&e, &mut a, "a1", MAIN, vec![asset("/m/a.mov")]);
    on(&e, &mut b, "b2", &side, vec![asset("/m/b2.mov")]);
    on(&e, &mut a, "a2", MAIN, vec![asset("/m/a2.mov")]);
    assert!(held(&a, MAIN).is_some() && held(&b, &side).is_some());
    assert_eq!(held(&a, &side), None);
    // The same branch from the other server: refused, naming the branch and its holder.
    let err = try_on(&e, &mut b, "b3", MAIN, vec![asset("/m/b3.mov")]).unwrap_err();
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "LEASE_HELD", "{err:?}");
    assert_eq!(err.details["branch"], MAIN, "{err:?}");
    assert_eq!(err.details["holder"], a.device_hash_for_test(), "{err:?}");
    // B's own branch stays writable.
    on(&e, &mut b, "b4", &side, vec![asset("/m/b4.mov")]);
}

fn merge_req(tx: &str, from: &str) -> fin_store::MergeReq {
    fin_store::MergeReq {
        tx_id: tx.into(),
        author: "test".into(),
        from: from.into(),
        into: MAIN.into(),
        skip_conflicting: false,
        dry_run: false,
        args_hash: None,
        include: None,
        source_up_to: None,
        source_generation: None,
    }
}

#[test]
fn a_merge_or_pick_takes_only_its_targets_lease() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    a.close().unwrap();
    let mut a = e.open("a");
    let mut b = e.open("b");
    let p = branch(&mut b, "mk", "phone");
    let picked = on(&e, &mut b, "p1", &p, vec![asset("/m/p.mov")]);
    on(&e, &mut b, "p2", &p, vec![asset("/m/p2.mov")]);
    e.flush(&mut b);
    e.poll(&mut a);
    // B holds `phone` live: A merges it into `main`, reading it, holding only `main`.
    a.merge(merge_req("m1", &p)).unwrap();
    assert!(held(&a, MAIN).is_some());
    assert_eq!(held(&a, &p), None);
    assert!(held(&b, &p).is_some(), "the source's lease is untouched");
    let rec = record_of(&e, &p).unwrap();
    assert_eq!(rec.server_id, b.device_hash_for_test());
    // A pick from it likewise.
    let _ = picked;
    on(&e, &mut b, "p3", &p, vec![asset("/m/p3.mov")]);
    e.flush(&mut b);
    e.poll(&mut a);
    a.cherry_pick(fin_store::CherryPickReq {
        tx_id: "k1".into(),
        author: "test".into(),
        origin: "p3".into(),
        into: MAIN.into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    assert_eq!(held(&a, &p), None);
}

#[test]
fn twin_and_newer_project_file_drop_every_branch_lease() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "mk", "side");
    on(&e, &mut a, "s1", &side, vec![asset("/m/s.mov")]);
    assert!(held(&a, MAIN).is_some() && held(&a, &side).is_some());
    // A newer project file: every lease is let go.
    let pf = e.dir.join("finisher.project.json");
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&pf).unwrap()).unwrap();
    v["schemaVersion"] = serde_json::json!(999);
    v.as_object_mut().unwrap().remove("minSchemaVersion");
    fs::write(&pf, serde_json::to_vec(&v).unwrap()).unwrap();
    e.poll(&mut a);
    assert_eq!((held(&a, MAIN), held(&a, &side)), (None, None));
}

#[test]
fn a_twin_drops_every_branch_lease() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "mk", "side");
    // Rows unexported on both: the restarted process re-takes both leases at its open.
    on(&e, &mut a, "s1", &side, vec![asset("/m/s.mov")]);
    // Another live server under this id: its claim read back with a foreign nonce (as
    // `tests/devices.rs`); the next write finds it.
    let claims = e.dir.join(".finisher").join("devices");
    let name = fs::read_dir(&claims)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut claim: serde_json::Value = serde_json::from_slice(&fs::read(&name).unwrap()).unwrap();
    claim["nonce"] = serde_json::json!("twin");
    fs::write(&name, serde_json::to_vec(&claim).unwrap()).unwrap();
    drop(a);
    fin_store::lease::forget_process_for_test(&e.dir.join(".finisher"));
    let mut a = e.open("a");
    assert!(held(&a, MAIN).is_some() && held(&a, &side).is_some());
    let err = try_commit(&mut a, "t2", vec![asset("/m/2.mov")]).unwrap_err();
    assert_eq!(err.code, "SERVER_ID_SHARED", "{err:?}");
    assert_eq!((held(&a, MAIN), held(&a, &side)), (None, None));
}

#[test]
fn takeover_takes_one_named_branch_main_by_default() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "mk", "side");
    e.flush(&mut a);
    a.close().unwrap();
    let mut a = e.open("a");
    let mut b = e.open("b");
    on(&e, &mut b, "b1", &side, vec![asset("/m/b.mov")]);
    on(&e, &mut b, "b2", MAIN, vec![asset("/m/b2.mov")]);
    // B stops beating: once its leases are stale, A takes `side` over, and only `side`.
    b.lease_of(&side).unwrap().fail_heartbeats(u32::MAX);
    let mut waited = 0;
    while a.takeover_branch(&side, false).is_err() {
        assert!(waited < 120, "{:?}", a.lease_state_of(&side));
        e.advance(2);
        waited += 2;
    }
    assert!(held(&a, &side).is_some());
    assert_eq!(held(&a, MAIN), None, "main is not taken with it");
    // Without a branch, `main` (stale too, as B stopped beating).
    let mut waited = 0;
    while a.takeover(true).is_err() {
        assert!(waited < 120, "{:?}", a.lease_state_of(MAIN));
        e.advance(2);
        waited += 2;
    }
    assert!(held(&a, MAIN).is_some());
}

#[test]
fn an_idle_release_waits_for_a_write_between_its_fence_and_commit() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    let epoch = held(&a, MAIN).unwrap();
    let handle = a.lease().unwrap().scheduler().clone();
    let clock = e.clock.clone();
    // Between the write's fence and its commit, the idle window (30 s) passes, beat by beat.
    a.before_next_lease_check_for_test(move || {
        for _ in 0..40 {
            clock.advance(Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(5));
        }
        handle.wait_idle_steps(3);
    });
    on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
    assert_eq!(held(&a, MAIN), Some(epoch), "held through the write");
    assert_eq!(tx_epoch(&a, "t1"), epoch);
    // Exported and idle for its window: released.
    e.flush(&mut a);
    e.advance(40);
    let idle = |a: &Store| {
        matches!(
            a.lease_state_of(MAIN),
            LeaseState::Lost {
                kind: LostKind::IdleReleased,
                ..
            }
        )
    };
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while !idle(&a) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(idle(&a), "{:?}", a.lease_state_of(MAIN));
    assert!(record_of(&e, MAIN).unwrap().released);
    // Lost before the next write's start: acquired again, at the next epoch.
    on(&e, &mut a, "t2", MAIN, vec![asset("/m/2.mov")]);
    assert_eq!(held(&a, MAIN), Some(epoch + 1));
    assert_eq!(tx_epoch(&a, "t2"), epoch + 1);
}

#[test]
fn a_lease_lost_after_the_fence_refuses_lease_lost_with_its_branch() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let fence = HeldLease::fence(a.lease().unwrap());
    let dot = e.dir.join(".finisher");
    a.before_next_lease_check_for_test(move || {
        fin_store::lease::take_over_branch_record_for_test(&dot, MAIN);
        let _ = fence.check();
    });
    let err = try_commit(&mut a, "t1", vec![asset("/m/1.mov")]).unwrap_err();
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "LEASE_LOST", "{err:?}");
    assert_eq!(err.details["branch"], MAIN, "{err:?}");
    assert_eq!(a.head(MAIN), 1, "rolled back");
}

mod recovery {
    //! Recovery's `--create`: a new recovered branch and a `branchSet` made again on the live
    //! branch `side` (the setup of `tests/recover.rs`
    //! `branch_set_of_live_branch_in_tail_is_applied_again`), on real leases.

    use super::*;
    use fin_store::{RecoverReq, RecoverSel};
    use integration_support::diverge::{Split, split, winner};
    use integration_support::{insert, tg};

    fn id_of(s: &Store, name: &str) -> String {
        s.branches(true)
            .unwrap()
            .into_iter()
            .find(|b| b.name == name)
            .unwrap()
            .id
    }

    fn rename(s: &mut Store, tx: &str, b: &str, name: &str) {
        s.set_branch(fin_store::BranchSet {
            tx_id: tx.into(),
            author: "test".into(),
            branch: b.into(),
            name: Some(name.into()),
            archived: None,
            dry_run: false,
            args_hash: None,
            expect_head: None,
        })
        .unwrap();
    }

    fn a0(s: &Store) -> String {
        let (_, p) = s.snapshot(MAIN).unwrap();
        p.assets.keys().next().unwrap().clone()
    }

    /// A recovery, retried once the ordering rule's wait (`CATCHING_UP`) is over.
    fn retry_catching_up(
        e: &Env,
        s: &mut Store,
        req: impl Fn() -> RecoverReq,
    ) -> fin_store::RecoverReport {
        match s.recover(req()).map_err(CoreError::from) {
            Err(err) if err.details["reason"] == "CATCHING_UP" => {
                e.advance(11);
                e.poll(s);
                s.recover(req()).unwrap()
            }
            r => r.unwrap(),
        }
    }

    fn req(tx_id: &str) -> RecoverReq {
        RecoverReq {
            tx_id: tx_id.into(),
            author: "rec".into(),
            create: Some(RecoverSel::All),
            import_dir: None,
            dismiss: None,
            dry_run: false,
        }
    }

    /// A's tail (an edit on `main`, a rename of `side`) lost to B; A then writes on its real
    /// leases again (the test lease cleared); B still holds `main` and `side`.
    fn diverged(e: &Env) -> Split {
        let mut s = split(
            e,
            |a| assert_eq!(branch(a, "mk", "side"), tg(a, "br1")),
            |_| {},
            |b| {
                winner(b);
                let side = id_of(b, "side");
                // A stopped beating: B takes `side` too, once stale.
                let mut waited = 0;
                while !b.acquire_for_test(&side) {
                    assert!(waited < 120, "{:?}", b.lease_state_of(&side));
                    e.advance(2);
                    waited += 2;
                    e.poll(b);
                }
                on(e, b, "u2", &side, vec![insert(0, &a0(b))]);
            },
        );
        let side = tg(&s.a, "br1");
        let asset0 = a0(&s.a);
        on(e, &mut s.a, "x1", MAIN, vec![insert(0, &asset0)]);
        rename(&mut s.a, "xr", &side, "renamed");
        s.a.set_test_lease(1, false);
        e.poll(&mut s.a);
        s.a.clear_test_lease_for_test();
        s
    }

    #[test]
    fn create_acquires_its_set_all_or_nothing() {
        let e = env();
        let Split { mut a, b, .. } = diverged(&e);
        let side = tg(&a, "br1");
        assert!(held(&b, &side).is_some(), "B holds side");
        let groups = a.recover_groups().unwrap().len();
        assert!(groups > 0);
        let err = a.recover(req("rec")).map_err(CoreError::from).unwrap_err();
        assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
        assert_eq!(err.details["reason"], "LEASE_HELD", "{err:?}");
        assert_eq!(
            err.details["branches"],
            serde_json::json!([side]),
            "{err:?}"
        );
        // Nothing written; the lease this write acquired (the new branch's) let go again.
        assert_eq!(a.recover_groups().unwrap().len(), groups);
        let held_now: Vec<String> = a.held_branches_for_test();
        assert!(!held_now.iter().any(|b| b != MAIN), "{held_now:?}");
        // B lets `side` go: the recovery now takes the whole set and commits.
        b.close().unwrap();
        let r = retry_catching_up(&e, &mut a, || req("rec"));
        assert_eq!(r.created.len(), 1);
        let made = r.created[0].id.clone();
        assert!(held(&a, &side).is_some() && held(&a, &made).is_some());
        let set = r.committed.iter().find(|c| c.tx.branch == side).unwrap();
        assert_eq!(tx_epoch(&a, &set.tx.tx_id), held(&a, &side).unwrap());
    }

    #[test]
    fn a_lease_lost_in_the_set_rolls_the_whole_write_back() {
        let e = env();
        let Split { mut a, b, .. } = diverged(&e);
        let side = tg(&a, "br1");
        b.close().unwrap();
        // Take `side` first (a takeover, then caught up), then lose it between the fence and
        // the commit.
        let groups = a.recover_groups().unwrap().len();
        a.takeover_branch(&side, true).unwrap();
        e.advance(11);
        e.poll(&mut a);
        let fence = HeldLease::fence(a.lease_of(&side).unwrap());
        let dot = e.dir.join(".finisher");
        let s2 = side.clone();
        a.before_next_lease_check_for_test(move || {
            fin_store::lease::take_over_branch_record_for_test(&dot, &s2);
            let _ = fence.check();
        });
        let err = a.recover(req("rec")).map_err(CoreError::from).unwrap_err();
        assert_eq!(err.details["reason"], "LEASE_LOST", "{err:?}");
        assert_eq!(err.details["branch"], side.as_str(), "{err:?}");
        assert_eq!(
            a.recover_groups().unwrap().len(),
            groups,
            "rolled back whole"
        );
    }
}
