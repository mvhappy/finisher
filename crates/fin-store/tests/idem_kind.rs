//! Owner decision D3: an idempotency key is bound to its record's kind (#340). An edit sent
//! under a key a history record holds (a checkpoint, an undo, a branch) answers
//! `IDEM_KEY_REUSED {txId, rev, branch, kind}`, as history writes already do, never that record
//! as a successful commit; the edit's own retry still answers from the log. The author is
//! checked first (#305).

use std::path::PathBuf;

use fin_core::{CoreError, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{BranchCreate, CheckpointReq, HistoryReq, MAIN, Store, StoreError};
use tempfile::TempDir;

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

/// `r` is `IDEM_KEY_REUSED` naming `key`'s record of `kind`, without its ops.
fn other_kind<T: std::fmt::Debug>(r: Result<T, StoreError>, key: &str, kind: &str) {
    let e: CoreError = r.unwrap_err().into();
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{key}: {e:?}");
    assert_eq!(e.details["txId"], key, "{e:?}");
    assert_eq!(e.details["kind"], kind, "{e:?}");
    assert!(e.details.get("committedOps").is_none(), "{e:?}");
}

#[test]
fn an_edit_under_a_history_records_key_is_idem_key_reused() {
    let mut p = project();
    p.s.checkpoint(CheckpointReq {
        tx_id: "c1".into(),
        author: "ann".into(),
        branch: MAIN.into(),
        name: "v1".into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    p.s.undo(HistoryReq {
        tx_id: "u1".into(),
        author: "ann".into(),
        stack: None,
        branch: p.feature.clone(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    })
    .unwrap();
    let head = p.s.head(MAIN);
    for (key, kind) in [("c1", "checkpoint"), ("u1", "undo"), ("b1", "branch")] {
        let branch = if key == "u1" {
            p.feature.clone()
        } else {
            MAIN.to_string()
        };
        other_kind(
            p.s.commit(tx(key, "ann", &branch, 1, vec![asset("$b")])),
            key,
            kind,
        );
    }
    assert_eq!(p.s.head(MAIN), head, "nothing committed");
    // Another author: the author answers first, whatever the kind.
    let e: CoreError =
        p.s.commit(tx("c1", "bob", MAIN, 1, vec![asset("$b")]))
            .unwrap_err()
            .into();
    assert_eq!(e.details["requestedAuthor"], "bob", "{e:?}");
}

#[test]
fn an_edits_own_retry_still_answers_from_the_log() {
    let mut p = project();
    let first =
        p.s.commit(tx("k1", "ann", MAIN, 1, vec![asset("$b")]))
            .unwrap();
    assert_eq!(
        p.s.commit(tx("k1", "ann", MAIN, 1, vec![asset("$b")]))
            .unwrap(),
        first
    );
}

#[test]
fn a_retry_in_a_shape_normalising_refuses_is_held_to_the_kind_too() {
    let mut p = project();
    p.s.checkpoint(CheckpointReq {
        tx_id: "c2".into(),
        author: "ann".into(),
        branch: MAIN.into(),
        name: "v2".into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    let a1 = tg(&p.s, "a1");
    let retry = Tx {
        schema_version: 1,
        ..tx("c2", "ann", MAIN, 1, vec![insert(&a1)])
    };
    assert!(fin_core::normalize(retry.clone()).is_err());
    other_kind(p.s.commit(retry), "c2", "checkpoint");
}
