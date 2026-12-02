//! The `u2s2` fixture (U2 stage 3 plan Task 0): a folder written by the build before stage 3
//! (per-branch logs, project file 3, database 13, the project lease `.finisher/lease.json` and
//! its `lease.claim-*` files), kept so stage 3 can prove that such a folder opens read-only
//! `OLD_LAYOUT` (Task 13a: project file 4) with its state intact: reads, verify and `tx.get`
//! work, and no lease is taken.
//!
//! `u2s2_opens_old_layout_with_its_expected_state` opens it and matches `expected.json`. The writer,
//! `write_u2s2_fixture`, is ignored: only a checkout from before stage 3 writes this layout, so
//! never regenerate the committed fixture from a newer checkout. See
//! `tests/fixtures/u2s2/README.md`.

use crate::integration_support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use fin_core::record::LogPos;
use fin_core::{CommittedTx, Link, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::record;
use fin_store::{
    BranchCreate, BranchSet, DropReq, MAIN, OpenOptions, ReadOnlyReason, Store, TxStatus,
};
use integration_support::diverge::split;
use integration_support::{Env, copy_dir, env, held_epoch, insert};
use rusqlite::Connection;
use serde_json::{Value, json};

/// The device the `handed` branch is transferred to: no server of the fixture has it, so
/// `handed` has a foreign appender (`REMOTE_OWNER` on every server that opens the folder).
const FOREIGN: &str = "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";

/// What the scrub writes as the lease record's `holder` (it names the machine otherwise).
const HOLDER: &str = "fixture (finisher 0.0.0)";

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/u2s2")
}

/// The fixture laid out in `tmp`: `(server data, folder)`, the database where `fin` keeps it.
fn fixture_u2s2(tmp: &Path) -> (PathBuf, PathBuf) {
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
/// branch index (`branches(true)`), the current quarantine rows, `main`'s drops and `verify`
/// (read-only reasons depend on who holds the lease, so the test checks them itself).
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

/// Every file under `dir`, by relative path, with its bytes.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, at: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in fs::read_dir(at).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                out.insert(p.strip_prefix(root).unwrap().into(), fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// Task 13a (spec §4.9.5): project file 3 is below this build's 4, so the folder opens
/// read-only `OLD_LAYOUT`, never takes a lease (no `leases/`, its released root `lease.json`
/// untouched), and reads, verify and `tx.get` give the state the build that wrote it gave.
#[test]
fn u2s2_opens_old_layout_with_its_expected_state() {
    let e = env();
    let (data, folder) = fixture_u2s2(&e.root);
    let dot = folder.join(".finisher");
    let lease = record::decode(&fs::read(dot.join(record::FILE)).unwrap()).unwrap();
    assert!(lease.released, "the fixture's lease was released");
    assert_eq!(lease.holder, HOLDER);
    let before = files(&folder);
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
        store.tx_status("01JCU2S2000000000000000002").unwrap(),
        TxStatus::Committed(_)
    ));
    let want: Value =
        serde_json::from_slice(&fs::read(fixture_dir().join("expected.json")).unwrap()).unwrap();
    let got = state(&store);
    assert_eq!(got, want);
    // What the fixture holds: main, a renamed branch with a grandchild, an archived branch, a
    // branch with a foreign appender; a drop; a `SUPERSEDED` and an `ORPHANED` row.
    let index = got["branchIndex"].as_array().unwrap();
    assert_eq!(index.len(), 5, "{index:#?}");
    let reasons: Vec<&str> = got["quarantine"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["reason"].as_str().unwrap())
        .collect();
    assert!(reasons.contains(&"SUPERSEDED"), "{reasons:?}");
    assert!(reasons.contains(&"ORPHANED"), "{reasons:?}");
    assert!(!got["dropped"].as_array().unwrap().is_empty());
    // The project's reason comes before every branch's own (`handed`'s `REMOTE_OWNER`).
    for v in index {
        let id = v["id"].as_str().unwrap();
        assert_eq!(
            store.read_only_for(id),
            Some(ReadOnlyReason::OldLayout),
            "{id}"
        );
    }
    assert_eq!(got["verify"]["ok"], true);
    // Read-only: a commit on `main` is refused, and nothing in the folder changes.
    let asset = asset_id(&store);
    let base = store.head(MAIN);
    let err = fin_core::CoreError::from(
        store
            .commit(tx(
                "01JCU2S2000000000000000099",
                MAIN,
                base,
                vec![insert(0, &asset)],
            ))
            .unwrap_err(),
    );
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "OLD_LAYOUT");
    drop(store);
    assert!(!dot.join("leases").exists(), "no branch lease");
    assert!(files(&folder) == before, "the folder is byte-identical");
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

/// `branch`'s head record as a log position (a transfer's `at`).
fn head_pos(s: &Store, branch: &str) -> LogPos {
    let c = Connection::open(s.db_path()).unwrap();
    let (seq, hash): (i64, String) = c
        .query_row(
            "SELECT seq, tx_hash FROM txs WHERE branch = ?1 ORDER BY seq DESC LIMIT 1",
            [branch],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    LogPos {
        seq: seq as u64,
        hash,
    }
}

/// A's part before the takeover (epoch 1), as `u2s1`'s, plus `handed`: a branch with one insert,
/// then transferred to [`FOREIGN`] (`append_link_for_test`: no command writes a transfer yet).
fn before(a: &mut Store) {
    let asset = asset_id(a);
    let n = |i: u32| format!("01JCU2S2{i:018}");
    on(a, &n(1), MAIN, vec![insert(0, &asset)]);
    let br1 = branch(a, &n(2), "feature", MAIN);
    on(a, &n(3), &br1, vec![insert(1, &asset)]);
    on(a, &n(4), &br1, vec![insert(2, &asset)]);
    let sub = branch(a, &n(5), "sub", &br1);
    on(a, &n(6), &sub, vec![insert(3, &asset)]);
    set(a, &n(7), &br1, Some("feature-renamed"), None);
    let old = branch(a, &n(8), "old", MAIN);
    on(a, &n(9), &old, vec![insert(4, &asset)]);
    set(a, &n(10), &old, None, Some(true));
    a.drop(DropReq {
        tx_id: n(11),
        author: "fixture".into(),
        into: MAIN.into(),
        from: br1.clone(),
        drops: vec![n(3)],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    let handed = branch(a, &n(12), "handed", MAIN);
    on(a, &n(13), &handed, vec![insert(5, &asset)]);
    let at = head_pos(a, &handed);
    let link = Link::BranchSet {
        branch_id: handed.clone(),
        name: None,
        archived: None,
        recovers: None,
        appender: Some(FOREIGN.into()),
        from: Some(a.device_hash_for_test()),
        at: Some(at),
    };
    a.append_link_for_test(&n(14), &handed, link).unwrap();
}

/// A, stale after B's takeover (epoch 2), writes `late` on `main` and forks `lost` from it with
/// one insert; the follower F applies them, then B's `won` at the same seq arrives: F sets `late`
/// aside (`SUPERSEDED`) and orphans `lost` (`ORPHANED`). Then B closes cleanly (`lease.json`
/// released). F's database is the fixture's.
fn generate(e: &Env) -> Store {
    let s = split(
        e,
        before,
        |a| {
            let asset = asset_id(a);
            on(
                a,
                "01JCU2S2000000000000000015",
                MAIN,
                vec![insert(6, &asset)],
            );
            let lost = branch(a, "01JCU2S2000000000000000016", "lost", MAIN);
            on(
                a,
                "01JCU2S2000000000000000017",
                &lost,
                vec![insert(0, &asset)],
            );
        },
        |b| {
            let asset = asset_id(b);
            on(
                b,
                "01JCU2S2000000000000000018",
                MAIN,
                vec![insert(7, &asset)],
            );
        },
    );
    let (a, b, mut f) = (s.a, s.b, s.f);
    drop(a);
    e.poll(&mut f);
    e.advance(3);
    e.poll(&mut f);
    // After F's last poll, so F (which would take a released lease) never sees it free.
    b.close().unwrap();
    f
}

/// Writes `tests/fixtures/u2s2/` (`FIN_U2S2_WRITE=1`, pre-stage-3 checkout only).
#[test]
#[ignore = "writes the committed fixture; only the pre-stage-3 build may run it"]
fn write_u2s2_fixture() {
    if std::env::var_os("FIN_U2S2_WRITE").is_none() {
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
    fs::create_dir_all(out.join("folder")).unwrap();
    fs::copy(
        e.dir.join("finisher.project.json"),
        out.join("folder/finisher.project.json"),
    )
    .unwrap();
    let dot = out.join("folder/.finisher");
    copy_dir(&e.dir.join(".finisher"), &dot);
    // Scrub: the lease record's holder names the machine.
    let path = dot.join(record::FILE);
    let mut r = record::decode(&fs::read(&path).unwrap()).expect("a valid lease record");
    assert!(r.released, "B's close released the lease");
    r.holder = HOLDER.into();
    fs::write(&path, record::encode(&r)).unwrap();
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
