//! A differing seed makes its branch and the branch's descendants read-only (#578, spec §3.7,
//! §3.8 "Decided (owner, 2026-11-25, #578)"): from detection (`seedDiffers.<b>`) to the swap
//! of the rebuilt database every write to them is refused with the per-branch retryable
//! reason `CATCHING_UP` (not `ENGINE_BUSY`), and so is the branch as a merge, pick, drop or
//! fork source; reads go on, and other branches stay writable. A failed seed rebuild keeps
//! it, with `fin project rebuild` as the fix.

use crate::integration_support;
use crate::seed_support;

use fin_core::events::names::DETAIL_KEYS;
use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::{
    BranchCreate, BranchSet, CheckpointReq, CherryPickReq, DropManyReq, DropReq, HistoryReq, MAIN,
    MergeReq, RevertReq, Store,
};
use integration_support::*;
use seed_support::set_meta;

fn commit_on(
    s: &mut Store,
    branch: &str,
    id: &str,
    ops: Vec<Op>,
) -> Result<CommittedTx, CoreError> {
    s.commit(Tx {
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
    })
    .map_err(CoreError::from)
}

fn create(id: &str, from: &str) -> BranchCreate {
    BranchCreate {
        tx_id: id.into(),
        author: "test".into(),
        name: None,
        from: from.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    }
}

fn merge(id: &str, from: &str, into: &str, dry_run: bool) -> MergeReq {
    MergeReq {
        tx_id: id.into(),
        author: "test".into(),
        from: from.into(),
        into: into.into(),
        skip_conflicting: false,
        include: None,
        source_up_to: None,
        dry_run,
        args_hash: None,
        source_generation: None,
    }
}

/// `main` with two commits, `br1` forked from it with one of its own, and `br2` forked from
/// `br1`; then `br1`'s seed is recorded as differing.
struct Setup {
    s: Store,
    own: CommittedTx,
    br1: String,
    br2: String,
}

fn setup(e: &Env) -> Setup {
    let mut s = e.create("a");
    commit(&mut s, "m1", vec![asset("/m/1.mov")]);
    commit(&mut s, "m2", vec![asset("/m/2.mov")]);
    let br1 = s.create_branch(create("b1", MAIN)).unwrap().branch.id;
    let own = commit_on(&mut s, &br1, "x1", vec![asset("/m/x1.mov")]).unwrap();
    let br2 = s.create_branch(create("b2", &br1)).unwrap().branch.id;
    set_meta(&s, &format!("seedDiffers.{br1}"), Some("3"));
    Setup { s, own, br1, br2 }
}

/// A `PROJECT_READ_ONLY` with reason `CATCHING_UP` for `branch`; its fix.
fn catching_up(
    r: Result<impl std::fmt::Debug, impl Into<CoreError>>,
    branch: &str,
    seed: &str,
) -> String {
    let e: CoreError = r.map_err(Into::into).expect_err("refused");
    assert_eq!(e.code, "PROJECT_READ_ONLY", "{e:?}");
    assert_eq!(e.details["reason"], "CATCHING_UP", "{e:?}");
    assert_eq!(e.details["branch"], branch, "{e:?}");
    assert_eq!(e.details["seedBranch"], seed, "{e:?}");
    known_keys(&e.details);
    e.fix.expect("a fix")
}

/// Every key of `details` is one the journal keeps (`DETAIL_KEYS`; any other is scrubbed to
/// `other`).
fn known_keys(details: &serde_json::Value) {
    for k in details.as_object().expect("an object").keys() {
        assert!(DETAIL_KEYS.get(k).is_some(), "{k} is not in DETAIL_KEYS");
    }
}

fn history(id: &str, branch: &str) -> HistoryReq {
    HistoryReq {
        tx_id: id.into(),
        author: "test".into(),
        stack: None,
        branch: branch.into(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    }
}

#[test]
fn a_differing_seed_makes_its_branch_and_descendants_catch_up() {
    let e = env();
    let Setup {
        mut s,
        own,
        br1,
        br2,
    } = setup(&e);
    let (b1, b2) = (br1.as_str(), br2.as_str());
    let heads = (s.head(MAIN), s.head(b1), s.head(b2));
    // The branch and its descendant: every writer is refused.
    let fix = catching_up(
        commit_on(&mut s, b1, "c1", vec![asset("/m/c1.mov")]),
        b1,
        b1,
    );
    assert!(fix.contains("wait"), "{fix}");
    catching_up(
        commit_on(&mut s, b2, "c2", vec![asset("/m/c2.mov")]),
        b2,
        b1,
    );
    catching_up(
        s.undo(HistoryReq {
            tx_id: "u1".into(),
            author: "test".into(),
            branch: b1.into(),
            stack: None,
            dry_run: false,
            args_hash: None,
            to: None,
            after_seq: None,
        }),
        b1,
        b1,
    );
    catching_up(
        s.set_branch(BranchSet {
            tx_id: "s1".into(),
            author: "test".into(),
            branch: b2.into(),
            name: Some("renamed".into()),
            archived: None,
            dry_run: false,
            args_hash: None,
            expect_head: None,
        }),
        b2,
        b1,
    );
    // Merges into it, and the branch as a merge, pick, drop or fork source.
    catching_up(s.merge(merge("g1", MAIN, b1, false)), b1, b1);
    catching_up(s.merge(merge("g2", b1, MAIN, false)), b1, b1);
    catching_up(s.create_branch(create("b3", b1)), b1, b1);
    catching_up(s.create_branch(create("b4", b2)), b2, b1);
    catching_up(
        s.cherry_pick(CherryPickReq {
            tx_id: "p1".into(),
            author: "test".into(),
            origin: own.tx.tx_id.clone(),
            into: MAIN.into(),
            dry_run: false,
            args_hash: None,
        }),
        b1,
        b1,
    );
    catching_up(
        s.drop(DropReq {
            tx_id: "d1".into(),
            author: "test".into(),
            from: b1.into(),
            into: MAIN.into(),
            drops: vec![own.tx.tx_id.clone()],
            undrops: vec![],
            dry_run: false,
            args_hash: None,
            source_generation: None,
        }),
        b1,
        b1,
    );
    // Nothing was written, and the project itself is not read-only.
    assert_eq!((s.head(MAIN), s.head(b1), s.head(b2)), heads);
    assert_eq!(s.read_only(), None);
    // Reads go on, and a dry run plans (it writes nothing).
    assert!(
        s.ops_since(b1, 0)
            .unwrap()
            .iter()
            .any(|r| r.tx.tx_id == "x1")
    );
    assert!(s.merge(merge("g3", b1, MAIN, true)).is_ok());
    // Other branches stay writable.
    commit_on(&mut s, MAIN, "m3", vec![asset("/m/3.mov")]).unwrap();
    let br5 = s.create_branch(create("b5", MAIN)).unwrap().branch.id;
    commit_on(&mut s, &br5, "c5", vec![asset("/m/c5.mov")]).unwrap();
    // A retry of a committed txId is still answered.
    assert_eq!(
        commit_on(&mut s, b1, "x1", vec![asset("/m/x1.mov")])
            .unwrap()
            .rev,
        own.rev
    );
    // Status names the branches that catch up.
    let w = s
        .status()
        .warnings
        .into_iter()
        .find(|w| w.code == "SEED_DIFFERS")
        .expect("warned");
    assert_eq!(w.details.unwrap()["readOnly"], serde_json::json!([b1, b2]));
    // Settled (the swap): writable again.
    set_meta(&s, &format!("seedDiffers.{b1}"), None);
    commit_on(&mut s, b2, "c6", vec![asset("/m/c6.mov")]).unwrap();
}

#[test]
fn a_failed_seed_rebuild_keeps_the_branch_read_only_until_a_manual_rebuild() {
    let e = env();
    let Setup { mut s, br1, .. } = setup(&e);
    let b1 = br1.as_str();
    set_meta(&s, "seedRebuildFailed", Some("IO_ERROR"));
    let fix = catching_up(
        commit_on(&mut s, b1, "c1", vec![asset("/m/c1.mov")]),
        b1,
        b1,
    );
    assert!(fix.contains("fin project rebuild"), "{fix}");
    let e2: CoreError = commit_on(&mut s, b1, "c2", vec![asset("/m/c2.mov")]).unwrap_err();
    assert_eq!(e2.details["seedRebuildFailed"], "IO_ERROR", "{e2:?}");
}

/// The other writers and sources: `dropMany` from the branch, a checkpoint, a redo and a
/// revert on it; each is refused before anything it would look up.
#[test]
fn every_other_history_writer_is_refused_too() {
    let e = env();
    let Setup {
        mut s,
        own,
        br1,
        br2,
    } = setup(&e);
    let (b1, b2) = (br1.as_str(), br2.as_str());
    catching_up(
        s.drop_many(DropManyReq {
            tx_id: "dm1".into(),
            author: "test".into(),
            from: b1.into(),
            into: MAIN.into(),
            drops: vec![own.tx.tx_id.clone()],
            undrops: vec![],
            dry_run: false,
            args_hash: format!("blake3:{}", "0".repeat(64)),
            source_generation: None,
        }),
        b1,
        b1,
    );
    catching_up(
        s.checkpoint(CheckpointReq {
            tx_id: "k1".into(),
            author: "test".into(),
            branch: b2.into(),
            name: "cp".into(),
            dry_run: false,
            args_hash: None,
        }),
        b2,
        b1,
    );
    catching_up(s.redo(history("r1", b1)), b1, b1);
    catching_up(
        s.revert(RevertReq {
            tx_id: "v1".into(),
            author: "test".into(),
            merge_id: "no-such-merge".into(),
            branch: b2.into(),
            dry_run: false,
            args_hash: None,
        }),
        b2,
        b1,
    );
}

/// An archived branch in the lineage still carries its seed's read-only state down.
#[test]
fn an_archived_ancestor_with_a_differing_seed_holds_its_descendants() {
    let e = env();
    let Setup {
        mut s, br1, br2, ..
    } = setup(&e);
    set_meta(&s, &format!("seedDiffers.{br1}"), None);
    s.set_branch(BranchSet {
        tx_id: "arch".into(),
        author: "test".into(),
        branch: br1.clone(),
        name: None,
        archived: Some(true),
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .unwrap();
    set_meta(&s, &format!("seedDiffers.{br1}"), Some("3"));
    catching_up(
        commit_on(&mut s, &br2, "c1", vec![asset("/m/c1.mov")]),
        &br2,
        &br1,
    );
}

/// `SEED_DIFFERS`'s detail keys, due and failed, are known keys (#578, #762). Status
/// warnings are not journaled, so this keeps the table honest rather than guarding the
/// journal.
#[test]
fn seed_differs_details_are_known_keys() {
    let e = env();
    let Setup { s, .. } = setup(&e);
    let details = |s: &Store| {
        s.status()
            .warnings
            .into_iter()
            .find(|w| w.code == "SEED_DIFFERS")
            .expect("warned")
            .details
            .unwrap()
    };
    let d = details(&s);
    for k in [
        "readOnly",
        "seqs",
        "rebuild",
        "discarded",
        "compactionWaits",
    ] {
        assert!(d.get(k).is_some(), "{d}");
    }
    known_keys(&d);
    set_meta(&s, "seedRebuildFailed", Some("IO_ERROR"));
    let d = details(&s);
    assert_eq!(d["rebuildFailed"], "IO_ERROR", "{d}");
    known_keys(&d);
}
