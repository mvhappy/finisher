//! The `u2s1` fixture (U2 stage 2 plan Task 0): a folder written by the build before stage 2
//! (branch records on the parent's log, segment formats 2/3, project file 2, database 12), kept
//! so stage 2 can prove that such a folder opens read-only `OLD_LAYOUT` (Task 10) with its
//! state intact: reads, verify and `tx.get` work.
//!
//! `u2s1_opens_old_layout_with_its_expected_state` opens it and matches `expected.json`. The writer,
//! `write_u2s1_fixture`, is ignored: only a checkout from before stage 2 (the parent of the
//! commit that added this file) writes this layout, so never regenerate the committed fixture
//! from a newer checkout. See `tests/fixtures/u2s1/README.md`.

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{CommittedTx, Op, SCHEMA_VERSION, Tx};
use fin_store::{
    BranchCreate, BranchSet, DropReq, MAIN, OpenOptions, ReadOnlyReason, Store, TxStatus,
};
use integration_support::diverge::split;
use integration_support::{Env, copy_dir, env, held_epoch, insert};
use rusqlite::Connection;
use serde_json::{Value, json};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/u2s1")
}

/// The fixture laid out in `tmp`: `(server data, folder)`, the database where `fin` keeps it.
fn fixture_u2s1(tmp: &Path) -> (PathBuf, PathBuf) {
    let src = fixture_dir();
    let folder = tmp.join("folder");
    copy_dir(&src.join("folder"), &folder);
    let v: Value =
        serde_json::from_slice(&fs::read(folder.join("finisher.project.json")).unwrap()).unwrap();
    let server_data = tmp.join("server-data");
    let db = fin_store::db_path(&server_data, v["id"].as_str().unwrap());
    fs::create_dir_all(db.parent().unwrap()).unwrap();
    fs::copy(src.join("project.fdb"), &db).unwrap();
    (server_data, folder)
}

/// What the fixture is checked against: every branch's `{rev, project}` (`snapshot.get`), the
/// branch index (`branches(true)`), the current quarantine rows, `main`'s drops and `verify`.
fn state(s: &Store) -> Value {
    let views = s.branches(true).unwrap();
    let mut branches = serde_json::Map::new();
    for v in &views {
        let (rev, project) = s.snapshot(&v.id).unwrap();
        branches.insert(v.id.clone(), json!({ "rev": rev, "project": project }));
    }
    let c = Connection::open(s.db_path()).unwrap();
    let mut stmt = c
        .prepare(
            "SELECT tx_hash, branch, reason, origin, detail FROM quarantine WHERE current = 1 \
             ORDER BY tx_hash",
        )
        .unwrap();
    let quarantine: Vec<Value> = stmt
        .query_map([], |r| {
            Ok(json!({
                "txHash": r.get::<_, String>(0)?,
                "branch": r.get::<_, String>(1)?,
                "reason": r.get::<_, String>(2)?,
                "origin": r.get::<_, String>(3)?,
                "detail": r.get::<_, String>(4)?,
            }))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    json!({
        "branches": branches,
        "branchIndex": views,
        "quarantine": quarantine,
        "dropped": s.dropped(MAIN).unwrap(),
        "verify": s.verify(),
    })
}

/// Task 10 (spec §4.9.5): project file 2 is below this build's 3, so the folder opens
/// read-only `OLD_LAYOUT`, never takes the lease, and reads, verify and `tx.get` give the state
/// the build that wrote it gave.
#[test]
fn u2s1_opens_old_layout_with_its_expected_state() {
    let e = env();
    let (data, folder) = fixture_u2s1(&e.root);
    let opts = OpenOptions {
        relocate: true,
        ..e.opts()
    };
    let mut store = Store::open_with(&data, &folder, opts).unwrap();
    for _ in 0..4 {
        e.advance(10);
        e.poll(&mut store);
    }
    assert_eq!(store.read_only(), Some(ReadOnlyReason::OldLayout));
    assert_eq!(held_epoch(&store), None, "an old layout is never leased");
    assert!(matches!(
        store.tx_status("01JCU2S1000000000000000002").unwrap(),
        TxStatus::Committed(_)
    ));
    let want: Value =
        serde_json::from_slice(&fs::read(fixture_dir().join("expected.json")).unwrap()).unwrap();
    let got = state(&store);
    assert_eq!(got, want);
    // The layout this fixture keeps: the `branch` and `branchSet` records on the parent's log.
    let index = got["branchIndex"].as_array().unwrap();
    assert_eq!(
        index.len(),
        4,
        "main, a branch, a grandchild, an archived branch"
    );
    assert!(!got["quarantine"].as_array().unwrap().is_empty());
    assert!(!got["dropped"].as_array().unwrap().is_empty());
    assert_eq!(got["verify"]["ok"], true);
}

fn tx(id: &str, branch: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "fixture".into(),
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

fn on(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> CommittedTx {
    let base = s.head(branch);
    s.commit(tx(id, branch, base, ops)).unwrap()
}

fn branch(s: &mut Store, id: &str, name: &str, from: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: id.into(),
        author: "fixture".into(),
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

fn set(s: &mut Store, id: &str, b: &str, name: Option<&str>, archived: Option<bool>) {
    s.set_branch(BranchSet {
        tx_id: id.into(),
        author: "fixture".into(),
        branch: b.into(),
        name: name.map(Into::into),
        archived,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .unwrap();
}

fn asset_id(s: &Store) -> String {
    let (_, p) = s.snapshot(MAIN).unwrap();
    p.assets.keys().next().unwrap().clone()
}

/// A (epoch 1) makes `main`, `feature` (`br1`, renamed `feature-renamed`) with a grandchild
/// `sub`, and `old` (archived), drops a `feature` edit for `main`, exports; then, stale after
/// B's takeover (epoch 2), writes `late` on `main`, which the follower F applies and then sets
/// aside when B's `won` arrives (an import-made quarantine row). F's database is the fixture's.
fn generate(e: &Env) -> Store {
    let s = split(
        e,
        |a| {
            let asset = asset_id(a);
            on(
                a,
                "01JCU2S1000000000000000001",
                MAIN,
                vec![insert(0, &asset)],
            );
            let br1 = branch(a, "01JCU2S1000000000000000002", "feature", MAIN);
            on(
                a,
                "01JCU2S1000000000000000003",
                &br1,
                vec![insert(1, &asset)],
            );
            on(
                a,
                "01JCU2S1000000000000000004",
                &br1,
                vec![insert(2, &asset)],
            );
            let sub = branch(a, "01JCU2S1000000000000000005", "sub", &br1);
            on(
                a,
                "01JCU2S1000000000000000006",
                &sub,
                vec![insert(3, &asset)],
            );
            set(
                a,
                "01JCU2S1000000000000000007",
                &br1,
                Some("feature-renamed"),
                None,
            );
            let old = branch(a, "01JCU2S1000000000000000008", "old", MAIN);
            on(
                a,
                "01JCU2S1000000000000000009",
                &old,
                vec![insert(4, &asset)],
            );
            set(a, "01JCU2S1000000000000000010", &old, None, Some(true));
            a.drop(DropReq {
                tx_id: "01JCU2S1000000000000000011".into(),
                author: "fixture".into(),
                into: MAIN.into(),
                from: br1.clone(),
                drops: vec!["01JCU2S1000000000000000003".into()],
                undrops: vec![],
                dry_run: false,
                args_hash: None,
                source_generation: None,
            })
            .unwrap();
        },
        |a| {
            let asset = asset_id(a);
            on(
                a,
                "01JCU2S1000000000000000012",
                MAIN,
                vec![insert(5, &asset)],
            );
        },
        |b| {
            let asset = asset_id(b);
            on(
                b,
                "01JCU2S1000000000000000013",
                MAIN,
                vec![insert(6, &asset)],
            );
        },
    );
    let mut f = s.f;
    e.poll(&mut f);
    e.advance(3);
    e.poll(&mut f);
    f
}

/// Writes `tests/fixtures/u2s1/` (`FIN_U2S1_WRITE=1`, pre-stage-2 checkout only).
#[test]
#[ignore = "writes the committed fixture; only the pre-stage-2 build may run it"]
fn write_u2s1_fixture() {
    if std::env::var_os("FIN_U2S1_WRITE").is_none() {
        return;
    }
    let e = env();
    let f = generate(&e);
    assert!(f.verify().ok, "{:#?}", f.verify());
    let want = state(&f);
    let db = f.db_path().to_path_buf();
    drop(f);
    let out = fixture_dir();
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(out.join("folder/.finisher")).unwrap();
    fs::copy(
        e.dir.join("finisher.project.json"),
        out.join("folder/finisher.project.json"),
    )
    .unwrap();
    for sub in ["segments", "devices"] {
        let from = e.dir.join(".finisher").join(sub);
        if from.exists() {
            copy_dir(&from, &out.join("folder/.finisher").join(sub));
        }
    }
    // Scrub: no local paths, server ids or lease state in the database.
    let c = Connection::open(&db).unwrap();
    c.execute_batch(
        "DELETE FROM meta WHERE key IN ('projectDir','serverIds','createKey'); \
         DELETE FROM lease_state; VACUUM; PRAGMA wal_checkpoint(TRUNCATE);",
    )
    .unwrap();
    drop(c);
    fs::copy(&db, out.join("project.fdb")).unwrap();
    let mut text = serde_json::to_string_pretty(&want).unwrap();
    text.push('\n');
    fs::write(out.join("expected.json"), text).unwrap();
}
