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

use crate::integration_support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::authority::HeldLease;
use fin_store::lease::{LeaseState, LostKind, names, record};
use fin_store::{BranchCreate, MAIN, Store};
use integration_support::{Env, asset, commit, env, tables, try_commit};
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
        a.read_only_for(MAIN),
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
    // Its own writes stay on its own lease, `main`'s on `main`'s: after a reopen `main` is
    // re-taken at epoch 2, `side` stays at 1 until it is written.
    on(&e, &mut a, "s1", &side, vec![asset("/m/s.mov")]);
    assert_eq!(tx_epoch(&a, "s1"), 1);
    e.flush(&mut a);
    a.close().unwrap();
    let mut a = e.open("a");
    on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
    assert_eq!((held(&a, MAIN), held(&a, &side)), (Some(2), None));
    assert_eq!((tx_epoch(&a, "t0"), tx_epoch(&a, "t1")), (1, 2));
    assert_eq!(record_of(&e, &side).unwrap().epoch, 1);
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
    // Between the write's fence and its commit, the idle window (30 s) passes, beat by beat:
    // each second is judged by the table's thread (stepped, as `Env::advance_stepped`), so a
    // starved thread on a loaded host cannot sleep through the 20 s self-fence (#988).
    a.before_next_lease_check_for_test(move || {
        for _ in 0..40 {
            clock.advance(Duration::from_secs(1));
            handle.wait_idle_steps_while_held(2);
        }
        handle.wait_idle_steps(3);
    });
    on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
    assert_eq!(held(&a, MAIN), Some(epoch), "held through the write");
    assert_eq!(tx_epoch(&a, "t1"), epoch);
    // Exported and idle for its window: released.
    e.flush(&mut a);
    e.advance_stepped(&tables(&[&a]), 40);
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

mod review_fixes {
    //! The Task 6 review's findings, each pinned (numbers as in the review).

    use super::*;
    use fin_store::lease::MonoClock;
    use fin_store::{CollectPolicy, ReadOnlyReason, StoreAccess, TickOptions, TickPoint};
    use std::sync::Mutex;

    /// `released_project`, opened again by `a`: no lease held.
    fn reopened(e: &Env) -> Store {
        released_project(e);
        e.open("a")
    }

    fn reason(err: &CoreError) -> &str {
        err.details["reason"].as_str().unwrap_or_default()
    }

    // 1. Acquisitions outside a write lift the ordering rule's block as a write's do.

    #[test]
    fn a_sweep_after_a_reopen_leaves_the_store_writable() {
        let e = env();
        let mut a = reopened(&e);
        let doubts = a.sweep_doubts().unwrap();
        assert!(!doubts.contains(&"readOnly"), "{doubts:?}");
        assert_eq!(a.read_only_for(MAIN), None);
        try_once(&mut a, "t1", MAIN, vec![asset("/m/1.mov")]).unwrap();
    }

    #[test]
    fn set_collect_after_a_reopen_leaves_the_store_writable() {
        let e = env();
        let mut a = reopened(&e);
        a.set_collect(CollectPolicy::Never).unwrap();
        assert_eq!(a.read_only_for(MAIN), None);
        try_once(&mut a, "t1", MAIN, vec![asset("/m/1.mov")]).unwrap();
    }

    #[test]
    fn a_genesis_backfill_at_open_leaves_the_store_writable() {
        let e = env();
        released_project(&e);
        let pf = e.dir.join("finisher.project.json");
        let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&pf).unwrap()).unwrap();
        v.as_object_mut().unwrap().remove("genesis");
        fs::write(&pf, serde_json::to_vec(&v).unwrap()).unwrap();
        let mut a = e.open("a");
        let v: serde_json::Value = serde_json::from_slice(&fs::read(&pf).unwrap()).unwrap();
        assert!(v.get("genesis").is_some(), "backfilled");
        assert_eq!(a.read_only_for(MAIN), None);
        try_once(&mut a, "t1", MAIN, vec![asset("/m/1.mov")]).unwrap();
    }

    // 2. A restore fences each segment by its own branch's lease.

    /// A store behind a mutex, as fin-node keeps it.
    #[derive(Clone)]
    struct Shared(Arc<Mutex<Store>>);

    impl StoreAccess for Shared {
        fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
            Some(f(&mut self.0.lock().unwrap()))
        }
    }

    fn sorted_files(e: &Env, branch: &str) -> Vec<PathBuf> {
        let dir = e.dir.join(".finisher").join("segments").join(branch);
        let mut v: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn a_restore_writes_nothing_for_a_branch_lost_after_its_plan() {
        let e = env();
        let mut a = e.create("a");
        let side = branch(&mut a, "mk", "side");
        for i in 0..3 {
            on(
                &e,
                &mut a,
                &format!("t{i}"),
                MAIN,
                vec![asset(&format!("/m/{i}.mov"))],
            );
            on(
                &e,
                &mut a,
                &format!("s{i}"),
                &side,
                vec![asset(&format!("/m/s{i}.mov"))],
            );
            e.flush(&mut a);
        }
        let (mains, sides) = (sorted_files(&e, MAIN), sorted_files(&e, &side));
        assert_eq!((mains.len(), sides.len()), (3, 3));
        fs::remove_file(&mains[1]).unwrap();
        fs::remove_file(&sides[1]).unwrap();
        e.poll(&mut a);
        e.advance(11);
        let fence = HeldLease::fence(a.lease_of(&side).unwrap());
        let hooks = a.tick_hooks();
        hooks.hang(TickPoint::RestoreWrite);
        a.poll_now_for_test();
        let shared = Shared(Arc::new(Mutex::new(a)));
        let (now, mut access) = (e.clock.now(), shared.clone());
        let tick = std::thread::spawn(move || {
            Store::tick_phased(&mut access, now, TickOptions::default()).map(|_| ())
        });
        hooks.wait_hung();
        // Between the plan and the writes another server takes `side` over.
        fin_store::lease::take_over_branch_record_for_test(&e.dir.join(".finisher"), &side);
        assert!(fence.check().is_err());
        hooks.release();
        tick.join().unwrap().unwrap();
        assert!(mains[1].exists(), "main's segment is re-written");
        assert!(!sides[1].exists(), "nothing is written for the lost branch");
    }

    // 3–5. A write's set: what it acquired goes on any refusal; precedence and order.

    /// Branches `names`, made by `a` (each leased at its create), then released by a close.
    fn released_branches(e: &Env, names: &[&str]) -> Vec<String> {
        let mut a = e.create("a");
        commit(&mut a, "t0", vec![asset("/m/0.mov")]);
        let ids = names
            .iter()
            .enumerate()
            .map(|(i, n)| branch(&mut a, &format!("mk{i}"), n))
            .collect();
        e.flush(&mut a);
        a.close().unwrap();
        ids
    }

    #[test]
    fn a_refused_round_releases_what_earlier_rounds_acquired() {
        let e = env();
        let ids = released_branches(&e, &["side", "other"]);
        let (side, other) = (ids[0].clone(), ids[1].clone());
        let mut a = e.open("a");
        let mut b = e.open("b");
        assert!(b.acquire_for_test(&other));
        // Round 1 finds `side`, round 2 acquires it and finds `other`, round 3 is refused.
        let rounds = [vec![side.clone()], vec![side.clone(), other.clone()]];
        let err = a
            .write_set_for_test("w", &[], &rounds)
            .map_err(CoreError::from)
            .unwrap_err();
        assert_eq!(reason(&err), "LEASE_HELD", "{err:?}");
        assert_eq!(held(&a, &side), None, "round 2's lease is released");
        assert!(record_of(&e, &side).unwrap().released);
        assert_eq!(err.details["branch"], other.as_str(), "{err:?}");
        assert!(a.held_branches_for_test().is_empty());
        // The release leaves the gate as the write found it (round 2, O3).
        assert_eq!(a.read_only(), None);
        assert_eq!(a.read_only_for(&side), None);
    }

    #[test]
    fn a_write_out_of_rounds_names_the_branch_it_still_needed_and_releases_the_rest() {
        let e = env();
        let ids = released_branches(&e, &["b1", "b2", "b3", "b4"]);
        let mut a = e.open("a");
        let rounds: Vec<Vec<String>> = (1..=ids.len()).map(|n| ids[..n].to_vec()).collect();
        let err = a
            .write_set_for_test("w", &[], &rounds)
            .map_err(CoreError::from)
            .unwrap_err();
        assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
        assert_eq!(err.details["branch"], ids[3].as_str(), "{err:?}");
        assert!(
            a.held_branches_for_test().is_empty(),
            "{:?}",
            a.held_branches_for_test()
        );
        for b in &ids[..3] {
            assert!(record_of(&e, b).unwrap().released, "{b}");
        }
    }

    #[test]
    fn an_unreachable_set_is_lease_lost_not_lease_held() {
        let e = env();
        let ids = released_branches(&e, &["side"]);
        let mut a = e.open("a");
        // `.finisher/` without a project file: not ours to lease (#401).
        fs::remove_file(e.dir.join("finisher.project.json")).unwrap();
        let rounds = [vec![MAIN.to_string(), ids[0].clone()]];
        let err = a
            .write_set_for_test("w", &[MAIN, &ids[0]], &rounds)
            .map_err(CoreError::from)
            .unwrap_err();
        assert_eq!(reason(&err), "LEASE_LOST", "{err:?}");
        assert_eq!(err.details["branch"], MAIN, "{err:?}");
    }

    #[test]
    fn in_a_set_a_subtree_reason_outranks_the_lease() {
        let e = env();
        let ids = released_branches(&e, &["side", "other"]);
        let (side, other) = (ids[0].clone(), ids[1].clone());
        let mut a = e.open("a");
        let mut b = e.open("b");
        assert!(b.acquire_for_test(&other));
        // A sync client's copy of `other`'s record: `other`'s subtree is read-only.
        let rec = leases(&e).join(names::branch_record(&other));
        let copy = leases(&e).join(format!("{other} (Bob's conflicted copy 2026-11-04).json"));
        fs::copy(rec, copy).unwrap();
        e.poll(&mut a);
        assert_eq!(a.read_only_for(&other), Some(ReadOnlyReason::ConflictCopy));
        let rounds = [vec![side.clone(), other.clone()]];
        let err = a
            .write_set_for_test("w", &[&side, &other], &rounds)
            .map_err(CoreError::from)
            .unwrap_err();
        assert_eq!(reason(&err), "CONFLICT_COPY", "{err:?}");
        assert_eq!(err.details["branch"], other.as_str(), "{err:?}");
        assert_eq!(held(&a, &side), None, "the set's acquisitions are released");
    }

    #[test]
    fn a_set_is_acquired_and_listed_in_id_order() {
        let e = env();
        let names: Vec<String> = (1..=10).map(|i| format!("b{i}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let ids = released_branches(&e, &refs);
        let (br2, br10) = (ids[1].clone(), ids[9].clone());
        assert!(
            br2.starts_with("br2_") && br10.starts_with("br10_"),
            "{ids:?}"
        );
        let mut a = e.open("a");
        let mut b = e.open("b");
        assert!(b.acquire_for_test(&br2) && b.acquire_for_test(&br10));
        let rounds = [vec![br10.clone(), br2.clone()]];
        let err = a
            .write_set_for_test("w", &[&br10, &br2], &rounds)
            .map_err(CoreError::from)
            .unwrap_err();
        assert_eq!(reason(&err), "LEASE_HELD", "{err:?}");
        assert_eq!(
            err.details["branches"],
            serde_json::json!([br2, br10]),
            "{err:?}"
        );
    }

    // 7. Maintenance compacts a held branch while `main` is not held.

    #[test]
    fn a_server_writing_only_a_side_branch_still_compacts_it() {
        let e = env();
        let mut a = reopened(&e);
        // Longer than the idle window (30 s): nothing binds the leases across it, phase 2 takes
        // them again.
        a.set_compaction_grace_for_test(Duration::from_secs(60));
        let side = branch(&mut a, "mk", "side");
        let count = |e: &Env| {
            fs::read_dir(e.dir.join(".finisher/segments").join(&side))
                .map(|d| d.count())
                .unwrap_or(0)
        };
        let n = fin_store::COMPACT_TRIGGER + 1;
        let mut i = 0;
        while count(&e) < n {
            on(
                &e,
                &mut a,
                &format!("s{i}"),
                &side,
                vec![asset(&format!("/m/{i}.mov"))],
            );
            i += 1;
            let mut waited = 0;
            while e.poll(&mut a).export.segments_written == 0 {
                assert!(waited < 60, "not exported");
                e.advance_stepped(&tables(&[&a]), 1);
                waited += 1;
            }
        }
        assert_eq!(held(&a, MAIN), None, "only side was written");
        assert!(held(&a, &side).is_some());
        e.poll(&mut a);
        let manifests = fs::read_dir(e.dir.join(".finisher/compaction"))
            .map(|d| d.count())
            .unwrap_or(0);
        assert!(
            manifests > 0,
            "side is compacted: {:?}",
            a.compaction_status()
        );
        // Phase 2 after the grace period: the originals and the manifest go.
        for _ in 0..40 {
            e.advance(2);
            e.poll(&mut a);
        }
        assert_eq!(
            count(&e),
            1,
            "only the pack is left: {:?}",
            a.compaction_status()
        );
        let left = fs::read_dir(e.dir.join(".finisher/compaction"))
            .unwrap()
            .count();
        assert_eq!(left, 0, "{:?}", a.compaction_status());
        // Done: nothing keeps `main` now; it is idle-released like any branch.
        e.advance(40);
        e.poll(&mut a);
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while held(&a, MAIN).is_some() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(held(&a, MAIN), None);
    }

    // 8. The ordering rule's wait: whose branch is fresh, and which epochs are known.

    #[test]
    fn taking_another_devices_unimported_branch_waits_for_the_folder() {
        let e = env();
        released_project(&e);
        let mut a = e.open("a");
        let mut b = e.open("b");
        let p = branch(&mut b, "mk", "phone");
        on(&e, &mut b, "p1", &p, vec![asset("/m/p.mov")]);
        e.flush(&mut b);
        b.close().unwrap();
        // `phone`'s lease files are gone (not synced yet); A has not imported `phone`.
        for f in fs::read_dir(leases(&e)).unwrap() {
            let f = f.unwrap().path();
            if f.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(p.as_str())
            {
                fs::remove_file(f).unwrap();
            }
        }
        assert!(a.acquire_for_test(&p));
        // The block is `phone`'s own (U2 stage 3 Task 7): `main` is not held up by it.
        assert_eq!(a.read_only_for(&p), Some(ReadOnlyReason::CatchingUp));
        assert_eq!(a.read_only_for(MAIN), None);
    }

    #[test]
    fn a_foreign_claim_above_the_branchs_own_epochs_waits() {
        let e = env();
        let side = released_branches(&e, &["side"]).remove(0);
        // `main` goes to epoch 3 over two reopens; `side` stays at 1.
        for t in ["t1", "t2"] {
            let mut a = e.open("a");
            on(&e, &mut a, t, MAIN, vec![asset(&format!("/m/{t}.mov"))]);
            e.flush(&mut a);
            a.close().unwrap();
        }
        // A claim of `side` at 2 nobody can read the owner of: another server may have
        // written `side` at 2, though `main` is past it.
        fs::write(leases(&e).join(names::branch_claim(&side, 2)), b"x").unwrap();
        let mut a = e.open("a");
        e.advance(50);
        let mut waited = 0;
        while !a.acquire_for_test(&side) {
            assert!(waited < 120, "{:?}", a.lease_state_of(&side));
            e.advance(2);
            waited += 2;
        }
        assert_eq!(a.read_only_for(&side), Some(ReadOnlyReason::CatchingUp));
    }

    // 9. Folder looks under the store lock are rate-limited.

    #[test]
    fn a_poll_observes_mains_holder_at_the_beat_cadence() {
        let e = env();
        let mut a = reopened(&e);
        let mut b = e.open("b");
        on(&e, &mut b, "b1", MAIN, vec![asset("/m/b.mov")]);
        e.poll(&mut a);
        let (o0, _) = a.lease_looks_for_test();
        for _ in 0..5 {
            e.advance(2);
            e.poll(&mut a);
        }
        let observed = a.lease_looks_for_test().0 - o0;
        assert!(observed <= 3, "{observed} looks in 10 s");
        assert!(matches!(a.lease_state(), LeaseState::HeldElsewhere { .. }));
    }

    #[test]
    fn a_poll_backs_off_a_refused_branch_with_rows_to_export() {
        let e = env();
        let mut a = e.create("a");
        let side = branch(&mut a, "mk", "side");
        e.flush(&mut a);
        on(&e, &mut a, "s1", &side, vec![asset("/m/s.mov")]);
        // Before its export another server takes `side` over.
        fin_store::lease::take_over_branch_record_for_test(&e.dir.join(".finisher"), &side);
        e.poll(&mut a);
        assert_eq!(held(&a, &side), None);
        let (_, t0) = a.lease_looks_for_test();
        for _ in 0..5 {
            e.advance(2);
            e.poll(&mut a);
        }
        let tries = a.lease_looks_for_test().1 - t0;
        assert!(tries <= 3, "{tries} attempts in 10 s");
        assert!(tries >= 1, "still retried");
    }

    // 10. A newer project file, then readable again: plain polls make it writable.

    #[test]
    fn newer_format_then_readable_again_is_writable_by_plain_polls() {
        let e = env();
        let ids = released_branches(&e, &["side"]);
        let side = ids[0].clone();
        let mut a = e.open("a");
        let mut b = e.open("b");
        assert!(b.acquire_for_test(&side));
        on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
        e.flush(&mut a);
        let err = try_once(&mut a, "s1", &side, vec![asset("/m/s.mov")]).unwrap_err();
        assert_eq!(reason(&err), "LEASE_HELD", "{err:?}");
        let pf = e.dir.join("finisher.project.json");
        let original = fs::read(&pf).unwrap();
        let mut v: serde_json::Value = serde_json::from_slice(&original).unwrap();
        v["schemaVersion"] = serde_json::json!(999);
        v.as_object_mut().unwrap().remove("minSchemaVersion");
        fs::write(&pf, serde_json::to_vec(&v).unwrap()).unwrap();
        let table = a.lease().unwrap().scheduler().clone();
        let released = table.released();
        e.poll(&mut a);
        assert_eq!(a.read_only(), Some(ReadOnlyReason::NewerFormat));
        // The poll let `main` go; the beat thread writes its release (step 5) in its own time.
        // Until it does, `main`'s record reads held (#988: on a loaded host the write below
        // came first).
        table.wait_released(released + 1);
        assert!(matches!(
            a.lease_state_of(&side),
            LeaseState::HeldElsewhere { .. }
        ));
        fs::write(&pf, &original).unwrap();
        e.poll(&mut a);
        assert_eq!(a.read_only(), None);
        let state = format!("{:?}", a.lease_state());
        assert!(!state.contains("newer"), "{state}");
        assert!(matches!(
            a.lease_state_of(&side),
            LeaseState::HeldElsewhere { .. }
        ));
        assert_eq!(a.read_only_for(&side), Some(ReadOnlyReason::LeaseHeld));
        try_once(&mut a, "t2", MAIN, vec![asset("/m/2.mov")]).unwrap();
    }

    // Round 2. B1: a release never shortens a pending wait (D2); O1: nor restores a block a
    // clean pass lifted.

    /// Moves the files of `segments/<branch>/` not in `before` to `to`: on a slow folder
    /// (a share, NFS) they are not visible yet. The files moved.
    fn hide_new(e: &Env, branch: &str, before: &[PathBuf], to: &std::path::Path) -> Vec<PathBuf> {
        fs::create_dir_all(to).unwrap();
        let mut moved = Vec::new();
        for f in sorted_files(e, branch) {
            if !before.contains(&f) {
                let dest = to.join(f.file_name().unwrap());
                fs::rename(&f, &dest).unwrap();
                moved.push(f);
            }
        }
        assert!(!moved.is_empty());
        moved
    }

    /// The files [`hide_new`] moved arrive.
    fn arrive(moved: &[PathBuf], from: &std::path::Path) {
        for f in moved {
            fs::rename(from.join(f.file_name().unwrap()), f).unwrap();
        }
    }

    #[test]
    fn a_released_wait_survives_the_branchs_re_take() {
        let e = env();
        let ids = released_branches(&e, &["side", "other"]);
        let (side, other) = (ids[0].clone(), ids[1].clone());
        // Server S writes `side` and lets it go; its segment is not visible to A yet.
        let mut s = e.open("s");
        let before = sorted_files(&e, &side);
        on(&e, &mut s, "s1", &side, vec![asset("/m/s.mov")]);
        e.flush(&mut s);
        s.close().unwrap();
        let away = e.root.join("not-visible-yet");
        let moved = hide_new(&e, &side, &before, &away);
        let mut a = e.open("a");
        let mut b = e.open("b");
        assert!(b.acquire_for_test(&other));
        // A's set acquires `side` (its record names S: a wait) and is refused at `other`.
        let rounds = [vec![side.clone(), other.clone()]];
        let err = a
            .write_set_for_test("w", &[&side, &other], &rounds)
            .map_err(CoreError::from)
            .unwrap_err();
        assert_eq!(reason(&err), "LEASE_HELD", "{err:?}");
        assert_eq!(held(&a, &side), None);
        // Inside the window a write to `side` alone re-takes A's own released record: the
        // wait S's record armed still holds.
        let err = try_once(&mut a, "a1", &side, vec![asset("/m/a.mov")]).unwrap_err();
        assert_eq!(reason(&err), "CATCHING_UP", "{err:?}");
        e.advance(4);
        e.poll(&mut a);
        let err = try_once(&mut a, "a1", &side, vec![asset("/m/a.mov")]).unwrap_err();
        assert_eq!(reason(&err), "CATCHING_UP", "{err:?}");
        // S's segment arrives; past the window a pass imports it, and the write lands on it.
        arrive(&moved, &away);
        e.advance(11);
        e.poll(&mut a);
        try_once(&mut a, "a1", &side, vec![asset("/m/a.mov")]).unwrap();
        assert!(tx_epoch(&a, "s1") > 0, "S's record is imported");
    }

    #[test]
    fn a_refused_write_keeps_a_block_its_pass_lifted_open() {
        let e = env();
        let ids = released_branches(&e, &["side", "other", "third"]);
        let (side, other, third) = (&ids[0], &ids[1], &ids[2]);
        // B writes `side` and lets it go, then holds `other`.
        let mut b = e.open("b");
        on(&e, &mut b, "g1", side, vec![asset("/m/g1.mov")]);
        e.flush(&mut b);
        b.close().unwrap();
        let mut b = e.open("b");
        assert!(b.acquire_for_test(other));
        // A takes `side`: blocked for the directory cache (B's record).
        let mut a = e.open("a");
        let err = try_once(&mut a, "a1", side, vec![asset("/m/a.mov")]).unwrap_err();
        assert_eq!(reason(&err), "CATCHING_UP", "{err:?}");
        assert!(held(&a, side).is_some());
        // The wait is over. A write to `side` and `third` lifts `side`'s block in its pass
        // (U2 stage 3 Task 7: the set's own), then finds `other` (held by B) and is refused.
        e.advance(11);
        let rounds = [vec![side.clone(), third.clone(), other.clone()]];
        let err = a
            .write_set_for_test("w", &[side, third], &rounds)
            .map_err(CoreError::from)
            .unwrap_err();
        assert_eq!(reason(&err), "LEASE_HELD", "{err:?}");
        assert_eq!(held(&a, third), None);
        // The clean pass stands: `side` is writable without another poll.
        assert_eq!(a.read_only_for(side), None);
        try_once(&mut a, "a1", side, vec![asset("/m/a.mov")]).unwrap();
    }

    // Round 2. B2: maintenance acquires `main` only for a run that starts, and binds nothing
    // across the grace period.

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

    /// `a` writes a new branch past compaction's trigger, each write exported, polling with
    /// `opts`: the branch's id.
    fn side_past_trigger(e: &Env, a: &mut Store, opts: TickOptions) -> String {
        let side = branch(a, "mk", "side");
        let mut i = 0;
        while side_count(e, &side) <= fin_store::COMPACT_TRIGGER {
            let ops = vec![asset(&format!("/m/{i}.mov"))];
            on(e, a, &format!("s{i}"), &side, ops);
            i += 1;
            let mut waited = 0;
            while poll_with(e, a, opts).export.segments_written == 0 {
                assert!(waited < 60, "not exported");
                // Stepped: the leases held beat on time through the long setup (#988).
                e.advance_stepped(&tables(&[&*a]), 1);
                waited += 1;
            }
        }
        side
    }

    /// Waits (real time, at most 5 s) for `s`'s beat thread to idle-release `branch`. A lease
    /// lost any other way (self-fenced) is not idle-released.
    fn idle_released(s: &Store, branch: &str) -> bool {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while held(s, branch).is_some() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        matches!(
            s.lease_state_of(branch),
            LeaseState::Lost {
                kind: LostKind::IdleReleased,
                ..
            }
        )
    }

    #[test]
    fn a_deferred_compaction_acquires_nothing_at_a_poll() {
        let e = env();
        let mut a = reopened(&e);
        let off = TickOptions {
            backup: true,
            compaction: false,
        };
        side_past_trigger(&e, &mut a, off);
        let (_, tries) = a.lease_looks_for_test();
        for _ in 0..5 {
            e.advance(2);
            poll_with(&e, &mut a, off);
            assert_eq!(held(&a, MAIN), None, "a poll takes no lease for compaction");
        }
        assert_eq!(a.lease_looks_for_test().1, tries, "no attempt at all");
        assert!(a.due_work().compaction, "the run is due, deferred");
        // The run itself takes `main` at its start.
        let mut shared = Shared(Arc::new(Mutex::new(a)));
        let r = Store::run_due_compaction_step_phased(&mut shared)
            .unwrap()
            .unwrap();
        assert_eq!(r.manifests.len(), 1, "{r:?}");
        assert!(held(&shared.0.lock().unwrap(), MAIN).is_some());
    }

    #[test]
    fn main_is_idle_released_in_the_grace_and_another_server_writes_it() {
        let e = env();
        let mut a = reopened(&e);
        a.set_compaction_grace_for_test(Duration::from_secs(120));
        let side = side_past_trigger(&e, &mut a, TickOptions::default());
        e.poll(&mut a);
        assert_eq!(manifests(&e), 1, "{:?}", a.compaction_status());
        // Nothing binds `main` (or `side`) across the grace period. Stepped: each second is
        // judged on time, so the leases are idle-released, never self-fenced by a starved
        // thread (which would leave `main`'s record held: `b` refused LEASE_HELD, #988).
        e.advance_stepped(&tables(&[&a]), 35);
        e.poll(&mut a);
        assert!(idle_released(&a, MAIN), "{:?}", a.lease_state());
        assert!(idle_released(&a, &side), "{:?}", a.lease_state_of(&side));
        // Another server takes `main` and writes during the grace period.
        let mut b = e.open("b");
        on(&e, &mut b, "b1", MAIN, vec![asset("/m/b.mov")]);
        e.flush(&mut b);
        // A's own write to `main` meanwhile is refused: its note (held elsewhere) stays until
        // A's next attempt, which must not keep the run from making one.
        let err = try_once(&mut a, "a1", MAIN, vec![asset("/m/a.mov")]).unwrap_err();
        assert_eq!(reason(&err), "LEASE_HELD", "{err:?}");
        b.close().unwrap();
        // Phase 2 still runs once the grace period (from the manifest's write) is over.
        let mut waited = 0;
        while side_count(&e, &side) > 1 {
            assert!(waited < 200, "phase 2: {:?}", a.compaction_status());
            e.advance(2);
            e.poll(&mut a);
            waited += 2;
        }
        assert_eq!(manifests(&e), 0, "{:?}", a.compaction_status());
    }

    #[test]
    fn phase_2_finishes_a_branch_whose_epoch_is_above_mains() {
        let e = env();
        let side = released_branches(&e, &["side"]).remove(0);
        // `side` goes to a higher epoch than `main` over reopens that write only `side`.
        for i in 0..4 {
            let mut a = e.open("a");
            on(&e, &mut a, &format!("r{i}"), &side, vec![asset("/m/r.mov")]);
            e.flush(&mut a);
            a.close().unwrap();
        }
        let mut a = e.open("a");
        a.set_compaction_grace_for_test(Duration::from_secs(60));
        let mut i = 0;
        while side_count(&e, &side) <= fin_store::COMPACT_TRIGGER {
            on(&e, &mut a, &format!("s{i}"), &side, vec![asset("/m/s.mov")]);
            i += 1;
            while e.poll(&mut a).export.segments_written == 0 {
                e.advance_stepped(&tables(&[&a]), 1);
            }
        }
        e.poll(&mut a);
        assert_eq!(manifests(&e), 1, "{:?}", a.compaction_status());
        assert!(held(&a, &side).unwrap() > held(&a, MAIN).unwrap());
        let mut waited = 0;
        while manifests(&e) > 0 {
            assert!(waited < 200, "phase 2: {:?}", a.compaction_status());
            e.advance(2);
            e.poll(&mut a);
            waited += 2;
        }
        assert_eq!(side_count(&e, &side), 1, "{:?}", a.compaction_status());
    }
}

/// What a gain replaced says whether that record read released (U2 stage 3 Task 14 review: the
/// cross-host analyser tells a re-take from a takeover by it): a re-take after a clean close
/// replaced a released record, a takeover of a stopped holder did not.
#[test]
fn a_gain_reports_whether_the_record_it_replaced_was_released() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "mk", "side");
    e.flush(&mut a);
    a.close().unwrap();
    let mut b = e.open("b");
    on(&e, &mut b, "b1", &side, vec![asset("/m/b.mov")]);
    let p = b.lease_of(&side).unwrap().previous().clone();
    assert!(p.released && p.record.is_some(), "{p:?}");
    // B stops beating; once its lease of `side` is stale, A takes it over: not released.
    let mut a = e.open("a");
    b.lease_of(&side).unwrap().fail_heartbeats(u32::MAX);
    let mut waited = 0;
    while a.takeover_branch(&side, false).is_err() {
        assert!(waited < 120, "{:?}", a.lease_state_of(&side));
        e.advance(2);
        waited += 2;
    }
    let p = a.lease_of(&side).unwrap().previous().clone();
    assert_eq!(
        (p.released, p.record),
        (false, Some(b.device_hash_for_test()))
    );
}
