//! `Store::commit_expecting` (plan 7G Decision 6): a commit sent with `expectRev` is refused
//! with `CONFLICT {reason: headMoved, expected, head}` when the branch head is not that rev,
//! instead of being rebased; at the head, or without `expectRev`, it commits as any commit does;
//! a keyed retry of a commit that already landed answers that commit, however the head moved;
//! a dry run (`Store::plan_commit_expecting`) refuses as the commit would.

use std::path::PathBuf;

use fin_core::{CoreError, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{CommitOpts, MAIN, Store};
use tempfile::TempDir;

struct Env {
    _tmp: TempDir,
    data: PathBuf,
    dir: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    Env {
        data: tmp.path().join("server-data"),
        dir: tmp.path().join("Project"),
        _tmp: tmp,
    }
}

fn create(e: &Env) -> Store {
    Store::create(&e.data, &e.dir, "Demo", Rational::from_int(30), None).unwrap()
}

fn tx(id: &str, base_rev: u64) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![asset()],
    }
}

fn asset() -> Op {
    let video = VideoInfo {
        width: 1920,
        height: 1080,
        rate: Rational::from_int(30),
        display: None,
        rotation: None,
        pixel_aspect: None,
    };
    fin_core::AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        Rational::from_int(60),
        Some(video),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    )
    .into()
}

fn expecting(rev: u64) -> CommitOpts {
    CommitOpts {
        expect_rev: Some(rev),
        ..CommitOpts::default()
    }
}

/// The head moved past the expected rev: `CONFLICT {reason: headMoved, expected, head}`, and
/// nothing is committed (the head stays, the txId stays unknown).
#[test]
fn commit_expect_rev_refuses_moved_head() {
    let e = env();
    let mut s = create(&e);
    let base = s.head(MAIN);
    s.commit(tx("person", base)).unwrap();
    let head = s.head(MAIN);
    assert_eq!(head, base + 1);
    let err = CoreError::from(
        s.commit_expecting(tx("agent", base), None, &expecting(base))
            .unwrap_err(),
    );
    assert_eq!(err.code, "CONFLICT", "{err:?}");
    assert_eq!(err.details["reason"], "headMoved", "{err:?}");
    assert_eq!(err.details["expected"], base, "{err:?}");
    assert_eq!(err.details["head"], head, "{err:?}");
    assert_eq!(err.details["txId"], "agent", "{err:?}");
    assert!(err.fix.is_some(), "{err:?}");
    assert_eq!(s.head(MAIN), head, "nothing committed");
    // Not committed, so the same txId at the new head lands.
    let ok = s
        .commit_expecting(tx("agent", head), None, &expecting(head))
        .unwrap();
    assert_eq!(ok.rev, head + 1);
}

/// `expectRev` equal to the head commits, at the head.
#[test]
fn commit_expect_rev_equality_commits() {
    let e = env();
    let mut s = create(&e);
    s.commit(tx("first", s.head(MAIN))).unwrap();
    let head = s.head(MAIN);
    let c = s
        .commit_expecting(tx("second", head), None, &expecting(head))
        .unwrap();
    assert_eq!(c.rev, head + 1);
    assert_eq!(c.tx.base_rev, head);
}

/// Without `expectRev` a stale tx rebases, as every commit does.
#[test]
fn commit_expect_rev_absent_rebases() {
    let e = env();
    let mut s = create(&e);
    let base = s.head(MAIN);
    s.commit(tx("person", base)).unwrap();
    let c = s
        .commit_expecting(tx("agent", base), None, &CommitOpts::default())
        .unwrap();
    assert_eq!(c.rev, base + 2);
    assert_eq!(c.tx.base_rev, base + 1, "rebased onto the head");
}

/// A retry of a commit that landed answers the landed commit, even though the head moved since
/// and its `expectRev` is no longer the head (the dedupe comes first).
#[test]
fn commit_expect_rev_keyed_retry_answers_landed() {
    let e = env();
    let mut s = create(&e);
    let base = s.head(MAIN);
    let landed = s
        .commit_expecting(tx("key", base), None, &expecting(base))
        .unwrap();
    s.commit(tx("person", s.head(MAIN))).unwrap();
    let again = s
        .commit_expecting(tx("key", base), None, &expecting(base))
        .unwrap();
    assert_eq!(again.rev, landed.rev);
    assert_eq!(again.tx.tx_id, "key");
}

/// A dry run (`tx.commit {dryRun: true, expectRev}`) refuses a moved head as the commit would,
/// and at the head plans the commit without keeping it.
#[test]
fn plan_expect_rev_refuses_moved_head() {
    let e = env();
    let mut s = create(&e);
    let base = s.head(MAIN);
    s.commit(tx("person", base)).unwrap();
    let head = s.head(MAIN);
    let err = CoreError::from(
        s.plan_commit_expecting(tx("agent", base), None, &expecting(base))
            .unwrap_err(),
    );
    assert_eq!(err.code, "CONFLICT", "{err:?}");
    assert_eq!(err.details["reason"], "headMoved", "{err:?}");
    let planned = s
        .plan_commit_expecting(tx("agent", head), None, &expecting(head))
        .unwrap();
    assert_eq!(planned.rev, head + 1);
    assert_eq!(s.head(MAIN), head, "a plan keeps nothing");
}
