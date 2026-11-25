//! A commit's idempotency key is bound to its branch (readiness audit NODE-7, owner decision
//! D3): the same `txId` sent to another branch answers `IDEM_KEY_REUSED`, with or without an
//! `argsHash`, instead of a silent no-op that returns the other branch's commit.

use std::path::PathBuf;

use fin_core::{CoreError, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{BranchCreate, MAIN, Store, StoreError};
use tempfile::TempDir;

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

fn tx(id: &str, branch: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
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

fn code(e: StoreError) -> CoreError {
    e.into()
}

/// Main at rev 1 (one asset) and a branch `feature` forked from it; returns its id.
fn project() -> (TempDir, Store, String) {
    let tmp = tempfile::tempdir().unwrap();
    let data: PathBuf = tmp.path().join("server-data");
    let dir: PathBuf = tmp.path().join("p");
    let mut s = Store::create(&data, &dir, "Demo", secs(30), None).unwrap();
    s.commit(tx("m1", MAIN, 0, vec![asset("$a")])).unwrap();
    let made = s
        .create_branch(BranchCreate {
            tx_id: "b1".into(),
            author: "ann".into(),
            name: Some("feature".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap();
    (tmp, s, made.branch.id)
}

#[test]
fn the_same_key_on_another_branch_is_idem_key_reused() {
    let (_tmp, mut s, feature) = project();
    let first = s.commit(tx("k1", MAIN, 1, vec![asset("$b")])).unwrap();
    let head = s.head(&feature);
    // No argsHash (a client that sends none): still refused, by name and by id.
    for r in ["feature", feature.as_str()] {
        let err = code(s.commit(tx("k1", r, 1, vec![asset("$b")])).unwrap_err());
        assert_eq!(err.code, "IDEM_KEY_REUSED", "{r}: {err:?}");
        assert_eq!(err.details["txId"], "k1");
        assert_eq!(err.details["branch"], MAIN);
        assert_eq!(err.details["requestedBranch"], feature.as_str());
        assert!(
            err.fix
                .as_deref()
                .unwrap_or("")
                .contains("new idempotency key")
        );
    }
    assert_eq!(
        s.head(&feature),
        head,
        "nothing was committed to the other branch"
    );
    // The same branch, by id or by its display name: the commit, as before.
    assert_eq!(
        s.commit(tx("k1", MAIN, 1, vec![asset("$b")])).unwrap(),
        first
    );
    assert_eq!(
        s.commit(tx("k1", "main", 1, vec![asset("$b")])).unwrap(),
        first
    );
}

#[test]
fn a_retry_whose_branch_reference_no_longer_resolves_answers_from_the_log() {
    // The branch was renamed since: the old name names nothing, so the key's own branch stands.
    let (_tmp, mut s, feature) = project();
    let first = s.commit(tx("k2", &feature, 1, vec![asset("$c")])).unwrap();
    assert_eq!(
        s.commit(tx("k2", "gone", 1, vec![asset("$c")])).unwrap(),
        first
    );
}
