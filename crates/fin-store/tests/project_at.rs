//! `Store::project_at` (plan 6E Task 7a, Decision 9): a branch's project at a given rev, the
//! state a render job's `prepare` snapshots at the rev its preflight checked. A rev the store
//! can no longer reconstruct (no snapshot and no inverses reach it, as after a fold) and a rev
//! past the head are `REV_UNAVAILABLE {branch, rev}`, never `DB_ERROR`.

use crate::integration_support;

use std::path::PathBuf;

use fin_core::{Op, Project, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{MAIN, Store};
use integration_support::tg;
use rusqlite::{Connection, params};
use tempfile::TempDir;

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

struct Env {
    _tmp: TempDir,
    data: PathBuf,
    dir: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    Env {
        data: tmp.path().join("server-data"),
        dir: tmp.path().join("p"),
        _tmp: tmp,
    }
}

fn tx(id: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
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
        ops,
    }
}

fn asset() -> Op {
    fin_core::AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        secs(600),
        Some(VideoInfo::coded(1920, 1080, secs(30))),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    )
    .into()
}

/// A 1 s clip `id` of `asset` (the store-minted, tagged id) at `at`.
fn insert(asset: &str, id: &str, at: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(1),
        mode: fin_core::InsertMode::Overwrite,
        body: fin_core::ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into()
}

/// The asset at rev 1, then one clip a rev through rev `n`; the project after each rev.
fn store(e: &Env, n: u64) -> (Store, Vec<Project>) {
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    let mut states = vec![s.snapshot(MAIN).unwrap().1];
    let a1 = s.commit(tx("m1", 0, vec![asset()])).unwrap().bindings["$a"].clone();
    states.push(s.snapshot(MAIN).unwrap().1);
    for rev in 2..=n {
        s.commit(tx(
            &format!("m{rev}"),
            rev - 1,
            vec![insert(&a1, &format!("$c{rev}"), rev as i64)],
        ))
        .unwrap();
        states.push(s.snapshot(MAIN).unwrap().1);
    }
    (s, states)
}

#[test]
fn project_at_equals_snapshot_at_head() {
    let e = env();
    let (s, _) = store(&e, 4);
    let (head, project) = s.snapshot(MAIN).unwrap();
    assert_eq!(head, 4);
    assert_eq!(s.project_at(MAIN, head).unwrap(), project);
    // A branch reference by name resolves as `snapshot`'s does.
    let err = s.project_at("nope", 1).unwrap_err();
    assert_eq!(err.code(), "BRANCH_NOT_FOUND");
}

#[test]
fn project_at_older_rev() {
    let e = env();
    let (s, states) = store(&e, 6);
    for (rev, want) in states.iter().enumerate() {
        assert_eq!(&s.project_at(MAIN, rev as u64).unwrap(), want, "rev {rev}");
    }
    // A commit after the rev read changes nothing at it.
    let (mut s, _) = (s, ());
    s.commit(tx("late", 6, vec![insert(&tg(&s, "a1"), "$late", 30)]))
        .unwrap();
    assert_eq!(s.project_at(MAIN, 3).unwrap(), states[3]);
    assert_ne!(s.project_at(MAIN, 7).unwrap(), states[6]);
}

#[test]
fn project_at_compacted_rev_unavailable() {
    let e = env();
    let (s, states) = store(&e, 6);
    // Fold revs 0..=3 as a compaction would: the state at 3 becomes the oldest snapshot and
    // the rows at or below it go, so no snapshot and no inverses reach an older rev.
    let conn = Connection::open(s.db_path()).unwrap();
    conn.execute(
        "INSERT OR REPLACE INTO snapshots (branch, seq, json) VALUES (?1, 3, ?2)",
        params![MAIN, serde_json::to_string(&states[3]).unwrap()],
    )
    .unwrap();
    conn.execute(
        "DELETE FROM snapshots WHERE branch = ?1 AND seq < 3",
        params![MAIN],
    )
    .unwrap();
    conn.execute(
        "DELETE FROM txs WHERE branch = ?1 AND seq <= 3",
        params![MAIN],
    )
    .unwrap();
    drop(conn);
    for rev in [0, 1, 2] {
        let err = s.project_at(MAIN, rev).unwrap_err();
        assert_eq!(err.code(), "REV_UNAVAILABLE", "rev {rev}: {err}");
        let e = fin_core::CoreError::from(err);
        assert_eq!(e.details["branch"], MAIN);
        assert_eq!(e.details["rev"], rev);
        assert!(e.fix.as_deref().is_some_and(|f| f.contains("fin render")));
    }
    // What the fold kept still reads.
    for rev in 3..=6 {
        assert_eq!(
            s.project_at(MAIN, rev).unwrap(),
            states[rev as usize],
            "rev {rev}"
        );
    }
    // A rev past the head is no state either.
    let err = s.project_at(MAIN, 7).unwrap_err();
    assert_eq!(err.code(), "REV_UNAVAILABLE");
}

fn marker(label: &str) -> Op {
    fin_core::MarkerAdd {
        id: "$m".into(),
        timeline: "tl1".into(),
        at: secs(1),
        duration: None,
        label: label.into(),
        color: None,
    }
    .into()
}

/// Deletes the rows of `MAIN` at seq ≥ `from` and their snapshots, as a 4B import rewind does
/// before the winning line's records take those seqs again.
fn rewind_rows(s: &Store, from: u64) {
    let conn = Connection::open(s.db_path()).unwrap();
    for table in ["txs", "snapshots"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE branch = ?1 AND seq >= ?2"),
            params![MAIN, from as i64],
        )
        .unwrap();
    }
}

#[test]
fn project_at_hash_names_the_record() {
    let e = env();
    let (mut s, states) = store(&e, 3);
    // Rev 0 has no record; every later rev names the one at its seq, the head's included.
    assert_eq!(
        s.project_and_hash_at(MAIN, 0).unwrap(),
        (states[0].clone(), None)
    );
    let (p2, h2) = s.project_and_hash_at(MAIN, 2).unwrap();
    assert_eq!(p2, states[2]);
    let (p3, h3) = s.project_and_hash_at(MAIN, 3).unwrap();
    assert_eq!(p3, states[3]);
    let (h2, h3) = (h2.unwrap(), h3.unwrap());
    assert_ne!(h2, h3);
    assert!(h3.starts_with("blake3:"), "{h3}");
    // Rev 3 rewritten by another record (a 4B rewind): the same rev number, a new hash.
    rewind_rows(&s, 3);
    s.commit(tx("other", 2, vec![marker("winner")])).unwrap();
    let (q3, g3) = s.project_and_hash_at(MAIN, 3).unwrap();
    assert_ne!(q3, states[3]);
    assert_ne!(g3.unwrap(), h3);
    assert_eq!(s.project_and_hash_at(MAIN, 2).unwrap().1.unwrap(), h2);
}
