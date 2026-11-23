//! Owner decision D3 for the history writes: an idempotency key is bound to its branch for
//! every keyed write, not only `tx.commit` (readiness audit NODE-7, Batch Q phase 2). One
//! representative case per kind: the same key sent to another branch answers
//! `IDEM_KEY_REUSED {txId, rev, branch, requestedBranch}` (with no `argsHash`, which a client
//! may leave out), and the same key on its own branch still answers from the log.

use std::path::PathBuf;

use fin_core::{CoreError, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{
    BranchCreate, BranchSet, CheckpointReq, CherryPickReq, DropReq, HistoryReq, MAIN, MergeReq,
    RevertReq, Store, StoreError,
};
use tempfile::TempDir;

fn tx(id: &str, branch: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "ann".into(),
        branch: branch.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

fn asset(id: &str) -> Op {
    let secs = Rational::from_int;
    fin_core::AssetAdd::media(
        id,
        fin_core::AssetLocation::project("media/a.mov"),
        secs(60),
        Some(VideoInfo {
            width: 1920,
            height: 1080,
            rate: secs(30),
            display: None,
            rotation: None,
            pixel_aspect: None,
        }),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    )
    .into()
}

fn fork(s: &mut Store, key: &str, name: &str, from: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: key.into(),
        author: "ann".into(),
        name: Some(name.into()),
        from: from.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

/// Main at rev 1 (asset `$a`, tx `m1`); `feature` and `other` forked from it there; `feature`
/// adds asset `$f` (tx `f1`, its own record, a merge's or pick's candidate).
struct P {
    _tmp: TempDir,
    s: Store,
    feature: String,
    other: String,
}

fn project() -> P {
    let tmp = tempfile::tempdir().unwrap();
    let data: PathBuf = tmp.path().join("server-data");
    let dir: PathBuf = tmp.path().join("p");
    let mut s = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    s.commit(tx("m1", MAIN, 0, vec![asset("$a")])).unwrap();
    let feature = fork(&mut s, "b1", "feature", MAIN);
    let other = fork(&mut s, "b2", "other", MAIN);
    s.commit(tx("f1", &feature, 1, vec![asset("$f")])).unwrap();
    P {
        _tmp: tmp,
        s,
        feature,
        other,
    }
}

/// `r` is `IDEM_KEY_REUSED` for `key`, bound to `bound`, asked on `requested`.
fn reused<T: std::fmt::Debug>(r: Result<T, StoreError>, key: &str, bound: &str, requested: &str) {
    let e: CoreError = r.unwrap_err().into();
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{key}: {e:?}");
    assert_eq!(e.details["txId"], key, "{e:?}");
    assert_eq!(e.details["branch"], bound, "{e:?}");
    assert_eq!(e.details["requestedBranch"], requested, "{e:?}");
}

#[test]
fn a_checkpoint_key_is_bound_to_its_branch() {
    let mut p = project();
    let req = |branch: &str| CheckpointReq {
        tx_id: "c1".into(),
        author: "ann".into(),
        branch: branch.into(),
        name: "v1".into(),
        dry_run: false,
        args_hash: None,
    };
    let first = p.s.checkpoint(req(MAIN)).unwrap();
    reused(p.s.checkpoint(req("feature")), "c1", MAIN, &p.feature);
    assert_eq!(p.s.checkpoint(req(MAIN)).unwrap(), first);
}

#[test]
fn an_undo_key_is_bound_to_its_branch() {
    let mut p = project();
    let req = |branch: &str| HistoryReq {
        tx_id: "u1".into(),
        author: "ann".into(),
        stack: None,
        branch: branch.into(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    };
    let first = p.s.undo(req(MAIN)).unwrap();
    reused(p.s.undo(req(&p.feature.clone())), "u1", MAIN, &p.feature);
    assert_eq!(p.s.undo(req(MAIN)).unwrap().committed, first.committed);
}

#[test]
fn a_merge_and_its_revert_keys_are_bound_to_their_target() {
    let mut p = project();
    let merge = |into: &str, from: &str| MergeReq {
        tx_id: "g1".into(),
        author: "ann".into(),
        from: from.into(),
        into: into.into(),
        skip_conflicting: false,
        dry_run: false,
        args_hash: None,
        include: None,
        source_up_to: None,
        source_generation: None,
    };
    let first = p.s.merge(merge(MAIN, "feature")).unwrap();
    reused(p.s.merge(merge("other", "feature")), "g1-1", MAIN, &p.other);
    assert_eq!(
        p.s.merge(merge(MAIN, "feature")).unwrap().merge_id,
        first.merge_id
    );

    let revert = |branch: &str| RevertReq {
        tx_id: "r1".into(),
        author: "ann".into(),
        merge_id: "g1".into(),
        branch: branch.into(),
        dry_run: false,
        args_hash: None,
    };
    let reverted = p.s.revert(revert(MAIN)).unwrap();
    reused(p.s.revert(revert("other")), "r1", MAIN, &p.other);
    assert_eq!(
        p.s.revert(revert(MAIN)).unwrap().committed,
        reverted.committed
    );
}

#[test]
fn a_drop_key_is_bound_to_its_target() {
    let mut p = project();
    let feature = p.feature.clone();
    let drop = |into: &str| DropReq {
        tx_id: "d1".into(),
        author: "ann".into(),
        into: into.into(),
        from: feature.clone(),
        drops: vec!["f1".into()],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: None,
    };
    let first = p.s.drop(drop(MAIN)).unwrap();
    reused(p.s.drop(drop("other")), "d1", MAIN, &p.other);
    assert_eq!(p.s.drop(drop(MAIN)).unwrap(), first);
}

#[test]
fn a_cherry_pick_key_is_bound_to_its_target() {
    let mut p = project();
    let pick = |into: &str| CherryPickReq {
        tx_id: "p1".into(),
        author: "ann".into(),
        origin: "f1".into(),
        into: into.into(),
        dry_run: false,
        args_hash: None,
    };
    let first = p.s.cherry_pick(pick(MAIN)).unwrap();
    reused(p.s.cherry_pick(pick("other")), "p1", MAIN, &p.other);
    assert_eq!(
        p.s.cherry_pick(pick(MAIN)).unwrap().committed,
        first.committed
    );
}

#[test]
fn a_branch_create_key_is_bound_to_its_parent_and_a_set_to_its_branch() {
    let mut p = project();
    let create = |from: &str| BranchCreate {
        tx_id: "b9".into(),
        author: "ann".into(),
        name: Some("x".into()),
        from: from.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    };
    let made = p.s.create_branch(create(MAIN)).unwrap();
    reused(p.s.create_branch(create("feature")), "b9", MAIN, &p.feature);
    assert_eq!(
        p.s.create_branch(create(MAIN)).unwrap().branch.id,
        made.branch.id
    );

    let set = |branch: &str| BranchSet {
        tx_id: "s1".into(),
        author: "ann".into(),
        branch: branch.into(),
        name: Some("feat2".into()),
        archived: None,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    };
    let renamed = p.s.set_branch(set(&p.feature.clone())).unwrap();
    reused(p.s.set_branch(set("other")), "s1", &p.feature, &p.other);
    // By its new name or its id: the record.
    assert_eq!(p.s.set_branch(set("feat2")).unwrap(), renamed);
    assert_eq!(p.s.set_branch(set(&p.feature.clone())).unwrap(), renamed);
}
