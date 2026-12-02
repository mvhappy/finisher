//! The in-transaction write guard (sub-project 5A Decision 17, spec §4.4 stage 6): every
//! write path checks the branch it changes, by the id the store resolves inside the write
//! transaction, against `Store::with_guard`'s guard. A refusal (`BRANCH_NOT_ALLOWED`,
//! `BRANCH_PROTECTED`) writes nothing and leaves the txId free for a retry that may write.

use crate::integration_support;

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::{
    BranchCreate, BranchSet, CheckpointReq, CherryPickReq, DropReq, HistoryReq, MAIN, MergeReq,
    RecoverReq, RecoverSel, RevertReq, Store, StoreError, WriteGuard,
};
use integration_support::diverge::*;
use integration_support::*;
use rusqlite::Connection;

/// `diverge::winner` with the asset's tagged id (spec 4 §4.9.1): B's `u1` on `main`.
fn winner(b: &mut Store) {
    let (_, p) = b.snapshot(MAIN).unwrap();
    let a1 = p.assets.keys().next().unwrap().clone();
    commit(b, "u1", vec![insert(0, &a1)]);
}

/// `diverge::diverged` with this file's [`winner`].
fn diverged(e: &Env, tail: impl FnOnce(&mut Store)) -> Split {
    let mut s = split(e, |_| {}, |_| {}, winner);
    tail(&mut s.a);
    s.a.set_test_lease(1, false);
    e.poll(&mut s.a);
    s.a.set_test_lease(3, true);
    s
}

fn allow(ids: &[&str]) -> WriteGuard {
    WriteGuard {
        deny_branches: vec![],
        allow_branches: Some(ids.iter().map(|s| s.to_string()).collect()),
        credential: None,
    }
}

fn deny(ids: &[&str]) -> WriteGuard {
    WriteGuard {
        deny_branches: ids.iter().map(|s| s.to_string()).collect(),
        allow_branches: None,
        credential: None,
    }
}

/// What a write may change: the number of records, and every branch's name, state and head.
#[derive(Debug, PartialEq)]
struct Snap {
    txs: i64,
    branches: Vec<(String, String, String, u64)>,
}

fn snap(s: &Store) -> Snap {
    let txs = Connection::open(s.db_path())
        .unwrap()
        .query_row("SELECT count(*) FROM txs", [], |r| r.get(0))
        .unwrap();
    let branches = s
        .branches(true)
        .unwrap()
        .into_iter()
        .map(|b| (b.id, b.name, format!("{:?}", b.state), b.head))
        .collect();
    Snap { txs, branches }
}

fn tx_on(s: &Store, id: &str, branch: &str, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: s.head(branch),
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

fn on(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> CommittedTx {
    write_retrying(s, |s| {
        let tx = tx_on(s, id, branch, ops.clone());
        s.commit(tx).map_err(fin_core::CoreError::from)
    })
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

fn set(tx_id: &str, b: &str, name: Option<&str>, archived: Option<bool>) -> BranchSet {
    BranchSet {
        tx_id: tx_id.into(),
        author: "test".into(),
        branch: b.into(),
        name: name.map(str::to_string),
        archived,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    }
}

fn history(tx_id: &str, branch: &str, dry_run: bool) -> HistoryReq {
    HistoryReq {
        tx_id: tx_id.into(),
        author: "test".into(),
        stack: None,
        branch: branch.into(),
        dry_run,
        args_hash: None,
        to: None,
        after_seq: None,
    }
}

/// `main` with an asset and an edit; `feature` (br1) with an edit `f1` of its own; `other`
/// (br2) without it.
fn project(e: &Env) -> (Store, String, String) {
    let mut s = e.create("a");
    let a1 = tg(&s, "a1");
    commit(&mut s, "t0", vec![asset("/m/0.mov")]);
    commit(&mut s, "t1", vec![insert(0, &a1)]);
    let feature = branch(&mut s, "b1", "feature");
    let other = branch(&mut s, "b2", "other");
    on(&mut s, "f1", &feature, vec![insert(5, &a1)]);
    assert_eq!(
        (feature.clone(), other.clone()),
        (tg(&s, "br1"), tg(&s, "br2"))
    );
    (s, feature, other)
}

/// The refusal `op` answers under `guard`, which must write nothing.
fn refused<T: std::fmt::Debug>(
    s: &mut Store,
    guard: WriteGuard,
    op: &mut impl FnMut(&mut Store) -> Result<T, StoreError>,
) -> CoreError {
    let before = snap(s);
    let e = s.with_guard(guard, |s| op(s)).expect_err("refused");
    assert_eq!(snap(s), before, "a refused write writes nothing");
    CoreError::from(e)
}

/// `op` changes `target`: refused under an allow-list of every other branch
/// (`BRANCH_NOT_ALLOWED`) and under a deny of `target` (`BRANCH_PROTECTED`), each writing
/// nothing, with `details {branch, name}`; then written under an allow-list of `target`
/// alone, with the same txId (a refusal does not consume it).
fn guarded<T: std::fmt::Debug>(
    s: &mut Store,
    target: &str,
    mut op: impl FnMut(&mut Store) -> Result<T, StoreError>,
) -> T {
    let name = s
        .branches(true)
        .unwrap()
        .into_iter()
        .find(|b| b.id == target)
        .unwrap()
        .name;
    let others: Vec<String> = s
        .branches(true)
        .unwrap()
        .into_iter()
        .map(|b| b.id)
        .filter(|id| id != target)
        .collect();
    let others: Vec<&str> = others.iter().map(String::as_str).collect();
    let e = refused(s, allow(&others), &mut op);
    assert_eq!(e.code, "BRANCH_NOT_ALLOWED", "{e:?}");
    assert_eq!(e.details["branch"], target);
    assert_eq!(e.details["name"], name.as_str());
    let e = refused(s, deny(&[target]), &mut op);
    assert_eq!(e.code, "BRANCH_PROTECTED", "{e:?}");
    assert_eq!(e.details["branch"], target);
    let before = snap(s);
    let out = s.with_guard(allow(&[target]), |s| op(s)).unwrap();
    assert_ne!(snap(s), before, "the allowed write writes");
    out
}

#[test]
fn commit_is_guarded() {
    let e = env();
    let (mut s, feature, _) = project(&e);
    let rev = guarded(&mut s, MAIN, |s| {
        let tx = tx_on(s, "c1", MAIN, vec![insert(10, &tg(s, "a1"))]);
        s.commit(tx)
    })
    .rev;
    assert_eq!(s.head(MAIN), rev);
    // A guard on one branch says nothing about another.
    let tx = tx_on(&s, "c2", &feature, vec![insert(10, &tg(&s, "a1"))]);
    s.with_guard(deny(&[MAIN]), |s| s.commit(tx)).unwrap();
}

#[test]
fn undo_and_redo_are_guarded() {
    let e = env();
    let (mut s, feature, _) = project(&e);
    let undone = guarded(&mut s, &feature, |s| s.undo(history("u1", &feature, false)));
    assert_eq!(undone.committed.len(), 1);
    let redone = guarded(&mut s, &feature, |s| s.redo(history("r1", &feature, false)));
    assert_eq!(redone.committed.len(), 1);
    // A dry run is refused the same way (it plans inside the same write).
    let e = refused(&mut s, deny(&[&feature]), &mut |s: &mut Store| {
        s.undo(history("u2", &feature, true))
    });
    assert_eq!(e.code, "BRANCH_PROTECTED");
}

#[test]
fn checkpoint_is_guarded() {
    let e = env();
    let (mut s, _, _) = project(&e);
    guarded(&mut s, MAIN, |s| {
        s.checkpoint(CheckpointReq {
            tx_id: "cp1".into(),
            author: "test".into(),
            branch: MAIN.into(),
            name: "mark".into(),
            dry_run: false,
            args_hash: None,
        })
    });
}

fn merge(from: &str, into: &str) -> MergeReq {
    MergeReq {
        tx_id: "m1".into(),
        author: "test".into(),
        from: from.into(),
        into: into.into(),
        skip_conflicting: false,
        dry_run: false,
        args_hash: None,
        include: None,
        source_up_to: None,
        source_generation: None,
    }
}

#[test]
fn merge_guards_into_and_only_reads_from() {
    let e = env();
    let (mut s, feature, _) = project(&e);
    let report = guarded(&mut s, MAIN, |s| s.merge(merge(&feature, MAIN)));
    assert!(!report.committed.is_empty());
    // `from` is only read: a deny of it, or an allow-list without it, lets the merge through.
    let e2 = env();
    let (mut s, feature, _) = project(&e2);
    s.with_guard(deny(&[&feature]), |s| s.merge(merge(&feature, MAIN)))
        .unwrap();
    let e3 = env();
    let (mut s, feature, _) = project(&e3);
    s.with_guard(allow(&[MAIN]), |s| s.merge(merge(&feature, MAIN)))
        .unwrap();
}

#[test]
fn cherry_pick_and_revert_are_guarded() {
    let e = env();
    let (mut s, feature, other) = project(&e);
    let picked = guarded(&mut s, &other, |s| {
        s.cherry_pick(CherryPickReq {
            tx_id: "p1".into(),
            author: "test".into(),
            origin: "f1".into(),
            into: other.clone(),
            dry_run: false,
            args_hash: None,
        })
    });
    assert_eq!(picked.committed.len(), 1);
    s.merge(merge(&feature, MAIN)).unwrap();
    let reverted = guarded(&mut s, MAIN, |s| {
        s.revert(RevertReq {
            tx_id: "rv1".into(),
            author: "test".into(),
            merge_id: "m1".into(),
            branch: MAIN.into(),
            dry_run: false,
            args_hash: None,
        })
    });
    assert_eq!(reverted.committed.len(), 1);
}

/// A new branch is not a target: its `branch` record goes on the parent's log, which the
/// create only reads (the fork), and the branch did not exist when the guard was computed,
/// so no list can name it. A credential limited to its own branches must be able to make
/// them, from a protected parent too.
#[test]
fn branch_create_is_not_a_target() {
    let e = env();
    let (mut s, feature, _) = project(&e);
    for (n, guard) in [allow(&[]), deny(&[MAIN]), allow(&[&feature])]
        .into_iter()
        .enumerate()
    {
        let made = s
            .with_guard(guard, |s| {
                s.create_branch(BranchCreate {
                    tx_id: format!("nb{n}"),
                    author: "test".into(),
                    name: Some(format!("new-{n}")),
                    from: MAIN.into(),
                    at: None,
                    dry_run: false,
                    args_hash: None,
                })
            })
            .unwrap();
        assert_eq!(made.branch.parent.as_deref(), Some(MAIN));
    }
}

/// The guard is about the branch renamed, archived or restored, not the parent whose log
/// takes the record.
#[test]
fn branch_set_is_guarded() {
    let e = env();
    let (mut s, _, other) = project(&e);
    guarded(&mut s, &other, |s| {
        s.set_branch(set("bs1", &other, Some("renamed"), None))
    });
    guarded(&mut s, &other, |s| {
        s.set_branch(set("bs2", &other, None, Some(true)))
    });
    // Restoring an archived branch: still the same id.
    guarded(&mut s, &other, |s| {
        s.set_branch(set("bs3", &other, None, Some(false)))
    });
    let names: Vec<String> = s
        .branches(true)
        .unwrap()
        .into_iter()
        .map(|b| b.name)
        .collect();
    assert!(names.contains(&"renamed".to_string()), "{names:?}");
}

/// A rename between the policy stage (which resolved a name to an id and computed the guard)
/// and the store call cannot slip past it: the store resolves the reference again inside the
/// write transaction, and the guard is about ids.
#[test]
fn rename_between_resolve_and_write_is_caught() {
    let e = env();
    let (mut s, feature, other) = project(&e);
    // The policy stage resolves `feature` to its id and protects it.
    assert_eq!(s.resolve_branch("feature").unwrap(), feature);
    let guard = deny(&[&feature]);
    // Then the branch is renamed, and another branch takes its old name.
    s.set_branch(set("rn1", &feature, Some("renamed"), None))
        .unwrap();
    s.set_branch(set("rn2", &other, Some("feature"), None))
        .unwrap();
    let renamed = format!("renamed#{feature}");
    for r in [feature.as_str(), "renamed", renamed.as_str()] {
        let e = refused(&mut s, guard.clone(), &mut |s: &mut Store| {
            let tx = tx_on(s, "w1", r, vec![insert(20, &tg(s, "a1"))]);
            s.commit(tx)
        });
        assert_eq!(e.code, "BRANCH_PROTECTED", "{r}: {e:?}");
        assert_eq!(e.details["branch"], feature.as_str());
        assert_eq!(e.details["name"], "renamed");
    }
    // `feature` now names `other`, which the guard does not protect...
    let tx = tx_on(&s, "w2", "feature", vec![insert(20, &tg(&s, "a1"))]);
    let c = s.with_guard(guard, |s| s.commit(tx)).unwrap();
    assert_eq!(c.tx.branch, other);
    // ...and an allow-list computed for `feature` back when it was br1 refuses it.
    let e = refused(&mut s, allow(&[&feature]), &mut |s: &mut Store| {
        let tx = tx_on(s, "w3", "feature", vec![insert(20, &tg(s, "a1"))]);
        s.commit(tx)
    });
    assert_eq!(e.code, "BRANCH_NOT_ALLOWED");
    assert_eq!(e.details["branch"], other.as_str());
}

/// A guard on `br1_<tag>` applies whether the write names it `feature`, `feature#br1` or `br1`.
#[test]
fn name_and_id_resolve_the_same() {
    let e = env();
    let (mut s, feature, _) = project(&e);
    let by_ref = format!("feature#{feature}");
    for r in ["feature", by_ref.as_str(), feature.as_str(), "FEATURE"] {
        let e = refused(&mut s, deny(&[&feature]), &mut |s: &mut Store| {
            s.undo(history("u1", r, false))
        });
        assert_eq!(e.code, "BRANCH_PROTECTED", "{r}");
        let e = refused(&mut s, allow(&[MAIN]), &mut |s: &mut Store| {
            s.checkpoint(CheckpointReq {
                tx_id: "cp1".into(),
                author: "test".into(),
                branch: r.into(),
                name: "mark".into(),
                dry_run: false,
                args_hash: None,
            })
        });
        assert_eq!(e.code, "BRANCH_NOT_ALLOWED", "{r}");
    }
    let tx = tx_on(&s, "ok", &by_ref, vec![insert(20, &tg(&s, "a1"))]);
    let c = s.with_guard(allow(&[&feature]), |s| s.commit(tx)).unwrap();
    assert_eq!(c.tx.branch, feature);
}

fn recover_all(tx_id: &str) -> RecoverReq {
    RecoverReq {
        tx_id: tx_id.into(),
        author: "rec".into(),
        create: Some(RecoverSel::All),
        import_dir: None,
        dismiss: None,
        dry_run: false,
    }
}

/// Recovery copies a diverged tail onto branches it makes (from the parent, which it only
/// reads, as a create does; each `branch` record is its new branch's own first): no existing
/// branch is a target, so any guard lets it through.
#[test]
fn recover_onto_new_branches_is_not_a_target() {
    let e = env();
    let Split { mut a, .. } = diverged(&e, |a| {
        let a1 = tg(a, "a1");
        commit(a, "x1", vec![insert(0, &a1)]);
    });
    let before = a.head(MAIN);
    let r = a
        .with_guard(allow(&[]), |s| s.recover(recover_all("rec")))
        .unwrap();
    assert_eq!(r.created.len(), 1);
    assert!(r.committed.len() >= 2, "{:?}", r.committed);
    assert_eq!(
        a.head(MAIN),
        before,
        "main never moves: the `branch` record is the child's"
    );
}

/// A `branchSet` of a live branch that recovery applies again changes that branch: guarded
/// as `set_branch` is. Since U2 stage 2 the `branchSet` is on the branch's own log, so the
/// tail it is set aside with is that branch's: B's edit on `side` beats A's rename there.
#[test]
fn recover_applying_a_branch_set_is_guarded() {
    let e = env();
    let mut s = split(
        &e,
        |a| {
            branch(a, "mk", "side");
        },
        |_| {},
        |b| {
            winner(b);
            let (_, p) = b.snapshot(MAIN).unwrap();
            let a1 = p.assets.keys().next().unwrap().clone();
            on(b, "u2", "side", vec![insert(5, &a1)]);
        },
    );
    let br1 = tg(&s.a, "br1");
    s.a.set_branch(set("xr", &br1, Some("renamed"), None))
        .unwrap();
    s.a.set_test_lease(1, false);
    e.poll(&mut s.a);
    s.a.set_test_lease(3, true);
    let mut a = s.a;
    let r = guarded(&mut a, &br1, |s| s.recover(recover_all("rec")));
    assert!(r.created.is_empty());
    assert_eq!(r.committed.len(), 1);
    assert_eq!(a.resolve_branch("renamed").unwrap(), br1);
}

#[test]
fn guard_is_restored_after_the_call() {
    let e = env();
    let (mut s, _, _) = project(&e);
    let inner = s.with_guard(deny(&[MAIN]), |s| {
        let tx = tx_on(s, "g1", MAIN, vec![insert(10, &tg(s, "a1"))]);
        s.commit(tx).map_err(|e| e.code().to_string())
    });
    assert_eq!(inner.unwrap_err(), "BRANCH_PROTECTED");
    // Unguarded again once `with_guard` returned, an error included.
    let tx = tx_on(&s, "g1", MAIN, vec![insert(10, &tg(&s, "a1"))]);
    s.commit(tx).unwrap();
}

fn as_credential(credential: &str) -> WriteGuard {
    WriteGuard {
        credential: Some(credential.into()),
        ..WriteGuard::default()
    }
}

/// Plan 5A Task 9 (review of Task 7, M3): a write for a credential that was ended is
/// refused inside its transaction and writes nothing, on every write path.
#[test]
fn ended_credential_writes_nothing() {
    let e = env();
    let (mut s, feature, _) = project(&e);
    let cred = "agent:01GUARDENDEDTEST000000000";
    s.with_guard(as_credential(cred), |s| {
        let tx = tx_on(s, "c1", MAIN, vec![insert(9, &tg(s, "a1"))]);
        s.commit(tx)
    })
    .unwrap();
    fin_store::end_credential(cred);
    let e = refused(&mut s, as_credential(cred), &mut |s: &mut Store| {
        let tx = tx_on(s, "c2", MAIN, vec![insert(10, &tg(s, "a1"))]);
        s.commit(tx)
    });
    assert_eq!(e.code, "CREDENTIAL_REVOKED", "{e:?}");
    let e = refused(&mut s, as_credential(cred), &mut |s: &mut Store| {
        s.undo(history("u1", &feature, false))
    });
    assert_eq!(e.code, "CREDENTIAL_REVOKED", "{e:?}");
    // Another credential, and none, still write.
    s.with_guard(as_credential("agent:01GUARDOTHERTEST0000000000"), |s| {
        let tx = tx_on(s, "c3", MAIN, vec![insert(11, &tg(s, "a1"))]);
        s.commit(tx)
    })
    .unwrap();
}

/// No write of an ended credential lands after `end_credential` returns: one already past
/// its check commits before it returns, every later one is refused. The write is parked in
/// flight (past its check, before the SQLite commit) when the credential ends (#459).
#[test]
fn end_credential_waits_for_writes_in_flight() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::Duration;
    let e = env();
    let (mut s, _, _) = project(&e);
    let db = s.db_path().to_path_buf();
    let cred = "agent:01GUARDINFLIGHTTEST0000000";
    let count = |p: &std::path::Path| -> i64 {
        Connection::open(p)
            .unwrap()
            .query_row("SELECT count(*) FROM txs", [], |r| r.get(0))
            .unwrap()
    };
    let before = count(&db);
    let (parked_tx, parked) = mpsc::channel();
    let (go, go_rx) = mpsc::channel::<()>();
    // The writer's next write waits for `end_credential` to return: "later" is after it.
    let (returned, returned_rx) = mpsc::channel::<()>();
    s.before_next_commit_for_test(move || {
        parked_tx.send(()).unwrap();
        go_rx.recv().unwrap();
    });
    let writer = std::thread::spawn(move || {
        let mut s = s;
        let tx = tx_on(&s, "w0", MAIN, vec![insert(20, &tg(&s, "a1"))]);
        s.with_guard(as_credential(cred), |s| s.commit(tx)).unwrap();
        returned_rx.recv().unwrap();
        // Past the end: refused.
        let tx = tx_on(&s, "w1", MAIN, vec![insert(21, &tg(&s, "a1"))]);
        let e = s
            .with_guard(as_credential(cred), |s| s.commit(tx))
            .unwrap_err();
        assert_eq!(CoreError::from(e).code, "CREDENTIAL_REVOKED");
    });
    parked
        .recv_timeout(Duration::from_secs(60))
        .expect("the write parks in flight");
    let ended = Arc::new(AtomicBool::new(false));
    let (calling, called) = mpsc::channel();
    let ender = {
        let ended = ended.clone();
        std::thread::spawn(move || {
            calling.send(()).unwrap();
            fin_store::end_credential(cred);
            ended.store(true, Ordering::SeqCst);
        })
    };
    // `end_credential` is called and waits for the write in flight, which has not committed.
    called.recv().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !ended.load(Ordering::SeqCst),
        "end_credential returned with a write in flight"
    );
    assert_eq!(count(&db), before);
    go.send(()).unwrap();
    ender.join().unwrap();
    // The write in flight landed before `end_credential` returned, and nothing after.
    assert_eq!(count(&db), before + 1);
    returned.send(()).unwrap();
    writer.join().unwrap();
    assert_eq!(
        count(&db),
        before + 1,
        "nothing landed after end_credential returned"
    );
}

/// 5E Decision 16: a protected branch (the policy stage's `denyBranches`, by id) stays
/// protected when it is renamed between the policy stage and the write: every write path
/// that names it by its new name (a commit, a merge or a drop into it, a checkpoint, an
/// archive) is `BRANCH_PROTECTED` inside the transaction and writes nothing, while a write
/// to the branch that took its old name goes through under the same guard. (`main` itself
/// cannot be renamed or archived: `INVALID_OP`.)
#[test]
fn deny_branches_hold_through_a_rename_between_check_and_write() {
    let e = env();
    let (mut s, feature, other) = project(&e);
    // The policy stage resolves `other` and protects it by id.
    assert_eq!(s.resolve_branch("other").unwrap(), other);
    let guard = deny(&[MAIN, &other]);
    // Then it is renamed, and `feature` takes its old name.
    s.set_branch(set("rn1", &other, Some("release"), None))
        .unwrap();
    s.set_branch(set("rn2", &feature, Some("other"), None))
        .unwrap();
    let check = |e: CoreError, what: &str| {
        assert_eq!(e.code, "BRANCH_PROTECTED", "{what}: {e:?}");
        assert_eq!(e.details["branch"], other.as_str(), "{what}");
        assert_eq!(e.details["name"], "release", "{what}");
    };
    let e = refused(&mut s, guard.clone(), &mut |s: &mut Store| {
        let tx = tx_on(s, "w1", "release", vec![insert(20, &tg(s, "a1"))]);
        s.commit(tx)
    });
    check(e, "commit");
    let e = refused(&mut s, guard.clone(), &mut |s: &mut Store| {
        s.merge(merge(&feature, "release"))
    });
    check(e, "merge");
    let e = refused(&mut s, guard.clone(), &mut |s: &mut Store| {
        s.drop(DropReq {
            tx_id: "d1".into(),
            author: "test".into(),
            into: "release".into(),
            from: feature.clone(),
            drops: vec!["f1".into()],
            undrops: vec![],
            dry_run: false,
            args_hash: None,
            source_generation: None,
        })
    });
    check(e, "drop");
    let e = refused(&mut s, guard.clone(), &mut |s: &mut Store| {
        s.checkpoint(CheckpointReq {
            tx_id: "cp1".into(),
            author: "test".into(),
            branch: "release".into(),
            name: "mark".into(),
            dry_run: false,
            args_hash: None,
        })
    });
    check(e, "checkpoint");
    let e = refused(&mut s, guard.clone(), &mut |s: &mut Store| {
        s.set_branch(set("ar1", "release", None, Some(true)))
    });
    check(e, "archive");
    // `main` is protected the same way, whatever names the others have.
    let e = refused(&mut s, guard.clone(), &mut |s: &mut Store| {
        s.drop(DropReq {
            tx_id: "d2".into(),
            author: "test".into(),
            into: MAIN.into(),
            from: feature.clone(),
            drops: vec!["f1".into()],
            undrops: vec![],
            dry_run: false,
            args_hash: None,
            source_generation: None,
        })
    });
    assert_eq!(e.code, "BRANCH_PROTECTED", "{e:?}");
    // `other` now names `feature`, which the guard does not protect.
    let tx = tx_on(&s, "w2", "other", vec![insert(20, &tg(&s, "a1"))]);
    let c = s.with_guard(guard, |s| s.commit(tx)).unwrap();
    assert_eq!(c.tx.branch, feature);
}
