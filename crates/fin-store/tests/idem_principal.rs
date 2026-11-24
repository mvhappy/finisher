//! Owner decision D3: an idempotency key is bound to its principal too (#305). At the store the
//! principal is the record's author (the server stamps a credential principal's). The same key
//! sent by another author on the same branch answers `IDEM_KEY_REUSED {txId, rev, author,
//! requestedAuthor}`, before the `argsHash` check, so the other writer's ops never appear; the
//! key's own author still gets its record back. One representative case per keyed write.

use std::path::PathBuf;

use fin_core::{CoreError, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{
    BranchCreate, BranchSet, CheckpointReq, CherryPickReq, DropReq, HistoryReq, MAIN, MergeReq,
    RevertReq, Store, StoreError,
};
use tempfile::TempDir;

const HASH_A: &str = "blake3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "blake3:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn tx(id: &str, author: &str, branch: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: author.into(),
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

/// `id` as `s` mints it (spec 4 §4.9.1): `a1` → `a1_<tag>`, the tag of `s`'s namespace or of
/// the one its first claim takes.
fn tg(s: &Store, id: &str) -> String {
    let tag = s.namespace().map_or_else(
        || fin_core::ids::device_tag(s.project_id(), s.server_id(), 0),
        |(_, t)| t,
    );
    format!("{id}_{tag}")
}

/// A clip of main's asset `a1` (the id `$a` was bound to, tagged) on track `t1`.
fn insert(a1: &str) -> Op {
    let r = Rational::from_int;
    fin_core::ItemInsert {
        id: "$c".into(),
        track: "t1".into(),
        at: r(0),
        duration: r(1),
        mode: fin_core::InsertMode::Ripple,
        body: fin_core::ItemBody::Clip {
            asset: a1.into(),
            source_in: r(0),
            speed: r(1),
        },
    }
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

/// Main at rev 1 (asset `$a`); `feature` forked from it, adding `$f` (tx `f1`).
struct P {
    _tmp: TempDir,
    s: Store,
    feature: String,
}

fn project() -> P {
    let tmp = tempfile::tempdir().unwrap();
    let data: PathBuf = tmp.path().join("server-data");
    let dir: PathBuf = tmp.path().join("p");
    let mut s = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    s.commit(tx("m1", "ann", MAIN, 0, vec![asset("$a")]))
        .unwrap();
    let feature = fork(&mut s, "b1", "feature", MAIN);
    s.commit(tx("f1", "ann", &feature, 1, vec![asset("$f")]))
        .unwrap();
    P {
        _tmp: tmp,
        s,
        feature,
    }
}

/// `r` is `IDEM_KEY_REUSED` for `key`, made by `ann`, asked by `bob`; no other writer's ops.
fn reused<T: std::fmt::Debug>(r: Result<T, StoreError>, key: &str) {
    let e: CoreError = r.unwrap_err().into();
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{key}: {e:?}");
    assert_eq!(e.details["txId"], key, "{e:?}");
    assert_eq!(e.details["author"], "ann", "{e:?}");
    assert_eq!(e.details["requestedAuthor"], "bob", "{e:?}");
    assert!(e.details.get("committedOps").is_none(), "{e:?}");
    assert!(
        e.fix
            .as_deref()
            .unwrap_or("")
            .contains("new idempotency key"),
        "{e:?}"
    );
}

#[test]
fn a_commit_key_is_bound_to_its_author() {
    let mut p = project();
    let first =
        p.s.commit(tx("k1", "ann", MAIN, 1, vec![asset("$b")]))
            .unwrap();
    let head = p.s.head(MAIN);
    // With or without an argsHash (ann's commit has none): refused for bob, nothing committed.
    for hash in [None, Some(HASH_A)] {
        let mut t = tx("k1", "bob", MAIN, 1, vec![asset("$b")]);
        t.args_hash = hash.map(str::to_string);
        reused(p.s.commit(t), "k1");
    }
    assert_eq!(p.s.head(MAIN), head, "nothing was committed");
    assert_eq!(
        p.s.commit(tx("k1", "ann", MAIN, 1, vec![asset("$b")]))
            .unwrap(),
        first
    );
}

#[test]
fn a_hashed_commit_key_refuses_another_author_before_its_hash() {
    let mut p = project();
    let mut ours = tx("k2", "ann", MAIN, 1, vec![asset("$b")]);
    ours.args_hash = Some(HASH_A.into());
    let first = p.s.commit(ours.clone()).unwrap();
    let mut theirs = tx("k2", "bob", MAIN, 1, vec![asset("$c")]);
    theirs.args_hash = Some(HASH_B.into());
    reused(p.s.commit(theirs), "k2");
    assert_eq!(p.s.commit(ours).unwrap(), first);
}

#[test]
fn a_retry_in_a_shape_normalising_refuses_is_bound_to_its_author_too() {
    let mut p = project();
    let a1 = tg(&p.s, "a1");
    let first =
        p.s.commit(tx("k3", "ann", MAIN, 1, vec![insert(&a1)]))
            .unwrap();
    // A schema-1 tx holding an item op is refused by normalising, and answered from the log
    // before that (the dedupe comes first).
    let retry = |author: &str| Tx {
        schema_version: 1,
        ..tx("k3", author, MAIN, 1, vec![insert(&a1)])
    };
    assert!(fin_core::normalize(retry("ann")).is_err());
    reused(p.s.commit(retry("bob")), "k3");
    assert_eq!(p.s.commit(retry("ann")).unwrap(), first);
}

#[test]
fn an_empty_author_is_not_compared() {
    // A local client that sent no author: its retry, and a stamped author's, as before.
    let mut p = project();
    let first =
        p.s.commit(tx("k4", "", MAIN, 1, vec![asset("$b")]))
            .unwrap();
    assert_eq!(
        p.s.commit(tx("k4", "ann", MAIN, 1, vec![asset("$b")]))
            .unwrap(),
        first
    );
    let second =
        p.s.commit(tx("k5", "ann", MAIN, 2, vec![asset("$c")]))
            .unwrap();
    assert_eq!(
        p.s.commit(tx("k5", "", MAIN, 2, vec![asset("$c")]))
            .unwrap(),
        second
    );
}

#[test]
fn a_checkpoint_key_is_bound_to_its_author() {
    let mut p = project();
    let req = |author: &str| CheckpointReq {
        tx_id: "c1".into(),
        author: author.into(),
        branch: MAIN.into(),
        name: "v1".into(),
        dry_run: false,
        args_hash: None,
    };
    let first = p.s.checkpoint(req("ann")).unwrap();
    reused(p.s.checkpoint(req("bob")), "c1");
    assert_eq!(p.s.checkpoint(req("ann")).unwrap(), first);
}

#[test]
fn an_undo_key_is_bound_to_its_author() {
    let mut p = project();
    let req = |author: &str| HistoryReq {
        tx_id: "u1".into(),
        author: author.into(),
        stack: None,
        branch: MAIN.into(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    };
    let first = p.s.undo(req("ann")).unwrap();
    reused(p.s.undo(req("bob")), "u1");
    assert_eq!(p.s.undo(req("ann")).unwrap().committed, first.committed);
}

#[test]
fn a_merge_and_its_revert_keys_are_bound_to_their_author() {
    let mut p = project();
    let merge = |author: &str| MergeReq {
        tx_id: "g1".into(),
        author: author.into(),
        from: "feature".into(),
        into: MAIN.into(),
        skip_conflicting: false,
        dry_run: false,
        args_hash: None,
        include: None,
        source_up_to: None,
        source_generation: None,
    };
    let first = p.s.merge(merge("ann")).unwrap();
    reused(p.s.merge(merge("bob")), "g1-1");
    assert_eq!(p.s.merge(merge("ann")).unwrap().merge_id, first.merge_id);

    let revert = |author: &str| RevertReq {
        tx_id: "r1".into(),
        author: author.into(),
        merge_id: "g1".into(),
        branch: MAIN.into(),
        dry_run: false,
        args_hash: None,
    };
    let reverted = p.s.revert(revert("ann")).unwrap();
    reused(p.s.revert(revert("bob")), "r1");
    assert_eq!(
        p.s.revert(revert("ann")).unwrap().committed,
        reverted.committed
    );
}

#[test]
fn a_drop_key_is_bound_to_its_author() {
    let mut p = project();
    let feature = p.feature.clone();
    let drop = |author: &str| DropReq {
        tx_id: "d1".into(),
        author: author.into(),
        into: MAIN.into(),
        from: feature.clone(),
        drops: vec!["f1".into()],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: None,
    };
    let first = p.s.drop(drop("ann")).unwrap();
    reused(p.s.drop(drop("bob")), "d1");
    assert_eq!(p.s.drop(drop("ann")).unwrap(), first);
}

#[test]
fn a_cherry_pick_key_is_bound_to_its_author() {
    let mut p = project();
    let pick = |author: &str| CherryPickReq {
        tx_id: "p1".into(),
        author: author.into(),
        origin: "f1".into(),
        into: MAIN.into(),
        dry_run: false,
        args_hash: None,
    };
    let first = p.s.cherry_pick(pick("ann")).unwrap();
    reused(p.s.cherry_pick(pick("bob")), "p1");
    assert_eq!(
        p.s.cherry_pick(pick("ann")).unwrap().committed,
        first.committed
    );
}

#[test]
fn branch_create_and_set_keys_are_bound_to_their_author() {
    let mut p = project();
    let create = |author: &str| BranchCreate {
        tx_id: "b9".into(),
        author: author.into(),
        name: Some("x".into()),
        from: MAIN.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    };
    let made = p.s.create_branch(create("ann")).unwrap();
    reused(p.s.create_branch(create("bob")), "b9");
    assert_eq!(
        p.s.create_branch(create("ann")).unwrap().branch.id,
        made.branch.id
    );

    let feature = p.feature.clone();
    let set = |author: &str| BranchSet {
        tx_id: "s1".into(),
        author: author.into(),
        branch: feature.clone(),
        name: Some("feat2".into()),
        archived: None,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    };
    let renamed = p.s.set_branch(set("ann")).unwrap();
    reused(p.s.set_branch(set("bob")), "s1");
    assert_eq!(p.s.set_branch(set("ann")).unwrap(), renamed);
}

#[test]
fn another_authors_key_of_another_kind_names_the_author_first() {
    // Ann's edit under `k1`; Bob's undo, checkpoint and merge under it: the author answers
    // first, so Bob learns nothing of Ann's record beyond whose it is.
    let mut p = project();
    p.s.commit(tx("k1", "ann", MAIN, 1, vec![asset("$b")]))
        .unwrap();
    reused(
        p.s.undo(HistoryReq {
            tx_id: "k1".into(),
            author: "bob".into(),
            stack: None,
            branch: MAIN.into(),
            dry_run: false,
            args_hash: None,
            to: None,
            after_seq: None,
        }),
        "k1",
    );
    reused(
        p.s.checkpoint(CheckpointReq {
            tx_id: "k1".into(),
            author: "bob".into(),
            branch: MAIN.into(),
            name: "v1".into(),
            dry_run: false,
            args_hash: None,
        }),
        "k1",
    );
    let feature = p.feature.clone();
    reused(
        p.s.drop(DropReq {
            tx_id: "k1".into(),
            author: "bob".into(),
            into: MAIN.into(),
            from: feature,
            drops: vec!["f1".into()],
            undrops: vec![],
            dry_run: false,
            args_hash: None,
            source_generation: None,
        }),
        "k1",
    );
}
