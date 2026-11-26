//! A model-8 database (version 11) whose records add and update an asset (plan arch-schema9
//! Task 8 points 4, 7 and 8; review of Task 8, S4): it migrates to 12, its records replay to
//! the golden state below (each asset a `legacy` location, its `fp1:` kept), and the folder (a
//! layout-2 project file, not `OLD_LAYOUT`) opens writable and takes a commit.
//!
//! The database is built here from schema-8 JSON records: a fresh project, its version set back
//! to 11, two schema-8 `edit` rows chained after the genesis (an `asset.add` with a clip, then
//! an `asset.update` with its inverse), as a model-8 Finisher stored them.

use std::path::{Path, PathBuf};

use fin_core::{Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::{MAIN, Store};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use tempfile::TempDir;

const FP_A: &str = "fp1:1111111111111111111111111111111111111111111111111111111111111111";
const FP_B: &str = "fp1:2222222222222222222222222222222222222222222222222222222222222222";

fn hash(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

fn video() -> Value {
    json!({ "width": 1920, "height": 1080, "rate": "30" })
}

fn audio() -> Value {
    json!({ "sampleRate": 48000, "channels": 2 })
}

/// A schema-8 media `asset.add` (`id`) or `asset.update` of `a1` naming `path` and `fp`.
fn asset_op(op: &str, id: &str, path: &str, fp: &str) -> Value {
    json!({ "op": op, "id": id, "kind": "media", "path": path, "fingerprint": fp,
            "duration": "600", "video": video(), "audio": audio() })
}

/// A schema-8 `edit` record at `seq` after `parent`, as a model-8 Finisher encoded it.
fn record(
    seq: u64,
    parent: &str,
    ops: Value,
    resolved: Value,
    inverse: Value,
    b: Value,
) -> Vec<u8> {
    let tx_id = format!("01JC00000000000000000008{seq:02}");
    let v = json!({
        "author": "ann", "bindings": b, "committedAt": 1_700_000_000_000_i64 + seq as i64,
        "intent": { "author": "ann", "baseRev": seq - 1, "branch": MAIN, "ops": ops,
                    "schemaVersion": 8, "txId": tx_id },
        "inverse": inverse, "kind": "edit", "parentHash": parent, "resolved": resolved,
        "schemaVersion": 8, "seq": seq, "txId": tx_id,
    });
    serde_json::to_vec(&v).unwrap()
}

/// The schema-8 diff of a record: its changes, with an asset's file named `path`.
fn diff(changes: Value) -> String {
    json!({ "changes": changes, "shifts": [] }).to_string()
}

fn asset_change(change: &str, path: Option<&str>) -> Value {
    let mut c = json!({ "kind": "asset", "id": "a1", "change": change, "op": 0 });
    if let Some(p) = path {
        c["path"] = json!(p);
    }
    c
}

fn insert(db: &Path, bytes: &[u8], diff: &str) {
    let v: Value = serde_json::from_slice(bytes).unwrap();
    Connection::open(db)
        .unwrap()
        .execute(
            "INSERT INTO txs (seq, branch, tx_id, kind, record_bytes, tx_hash, parent_hash, epoch,
                              exported, diff, schema_version, author, committed_at)
             VALUES (?1, ?2, ?3, 'edit', ?4, ?5, ?6, 0, 0, ?7, 8, ?8, ?9)",
            params![
                v["seq"].as_i64().unwrap(),
                MAIN,
                v["txId"].as_str().unwrap(),
                bytes,
                hash(bytes),
                v["parentHash"].as_str(),
                diff,
                v["author"].as_str().unwrap(),
                v["committedAt"].as_i64().unwrap(),
            ],
        )
        .unwrap();
}

/// A layout-2 project folder whose database is a model-8 one (version 11) holding the two
/// asset records: `(tmp, server data, folder)`.
fn model_8_folder() -> (TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("server-data");
    let dir = tmp.path().join("Project");
    let store = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    let (db, genesis) = (store.db_path().to_path_buf(), store.genesis_hash());
    drop(store);
    let add = record(
        1,
        &genesis,
        json!([asset_op("asset.add", "$a", "/Users/ann/Movies/a.mov", FP_A),
               { "op": "item.insert", "id": "$c", "kind": "clip", "track": "t1", "at": "0",
                 "asset": "$a", "sourceIn": "0", "duration": "8", "mode": "ripple" }]),
        json!([asset_op("asset.add", "a1", "/Users/ann/Movies/a.mov", FP_A),
               { "op": "item.insert", "id": "c1", "kind": "clip", "track": "t1", "at": "0",
                 "asset": "a1", "sourceIn": "0", "duration": "8", "mode": "ripple" }]),
        json!([{ "op": "item.remove", "id": "c1", "mode": "ripple" },
               { "op": "asset.remove", "id": "a1" }]),
        json!({ "$a": "a1", "$c": "c1" }),
    );
    let item = json!({ "kind": "item", "id": "c1", "change": "added", "op": 1, "track": "t1" });
    insert(&db, &add, &diff(json!([asset_change("added", None), item])));
    let update = asset_op("asset.update", "a1", "media/a-v2.mov", FP_B);
    let back = asset_op("asset.update", "a1", "/Users/ann/Movies/a.mov", FP_A);
    let upd = record(
        2,
        &hash(&add),
        json!([update]),
        json!([update]),
        json!([back]),
        json!({}),
    );
    let params = ["path", "fingerprint", "duration", "video", "audio"];
    let changes: Vec<Value> = params
        .iter()
        .map(|p| asset_change("updated", Some(p)))
        .collect();
    insert(&db, &upd, &diff(json!(changes)));
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "DROP INDEX IF EXISTS txs_newer; PRAGMA user_version = 11; \
         UPDATE meta SET value = '11' WHERE key IN ('formatVersion', 'minReaderVersion');",
    )
    .unwrap();
    (tmp, data, dir)
}

/// The golden asset `a1` at a rev: a `legacy` location verbatim, the `fp1:` as stored.
fn golden_asset(path: &str, fp: &str) -> Value {
    json!({ "id": "a1", "kind": "media",
            "location": { "root": { "kind": "legacy" }, "path": path },
            "fingerprint": fp, "duration": "600", "video": video(), "audio": audio() })
}

/// S4 (Task 8.5): the model-8 database migrates to 13 and its schema-8 records replay to the
/// golden state, at the head and at the rev before the update.
#[test]
fn a_model_8_database_with_asset_updates_migrates_and_replays_to_the_golden() {
    let (_tmp, data, dir) = model_8_folder();
    let store = Store::open(&data, &dir).unwrap();
    let conn = Connection::open(store.db_path()).unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 14);
    let (rev, head) = store.snapshot(MAIN).unwrap();
    assert_eq!((rev, head.schema_version), (2, SCHEMA_VERSION));
    let assets = serde_json::to_value(&head.assets).unwrap();
    assert_eq!(
        assets,
        json!({ "a1": golden_asset("media/a-v2.mov", FP_B) })
    );
    let clip = &head.timelines[0].tracks[0].items;
    assert_eq!(clip.len(), 1);
    assert_eq!(clip[0].id, "c1");
    let at1 = store.project_at(MAIN, 1).unwrap();
    assert_eq!(
        serde_json::to_value(&at1.assets).unwrap(),
        json!({ "a1": golden_asset("/Users/ann/Movies/a.mov", FP_A) })
    );
}

/// S4 (Task 8 point 8): the layout-2 folder at schema 8 is not `OLD_LAYOUT`: it opens
/// writable and takes a commit at the head, its `legacy` asset kept.
#[test]
fn a_layout_2_schema_8_folder_opens_writable_and_takes_a_commit() {
    let (_tmp, data, dir) = model_8_folder();
    let mut store = Store::open(&data, &dir).unwrap();
    assert_eq!(store.read_only(), None);
    let (rev, _) = store.snapshot(MAIN).unwrap();
    let op: Op = serde_json::from_value(
        json!({ "op": "marker.add", "timeline": "tl1", "id": "$m", "at": "1", "label": "x" }),
    )
    .unwrap();
    let tx = Tx {
        tx_id: "01JC0000000000000000000903".into(),
        author: "ann".into(),
        branch: MAIN.into(),
        base_rev: rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![op],
    };
    let committed = store.commit(tx).unwrap();
    assert_eq!(committed.rev, rev + 1);
    let (head_rev, head) = store.snapshot(MAIN).unwrap();
    assert_eq!(head_rev, rev + 1);
    assert_eq!(head.timelines[0].markers.len(), 1);
    assert_eq!(
        serde_json::to_value(&head.assets["a1"]).unwrap(),
        golden_asset("media/a-v2.mov", FP_B)
    );
    // And again after a reopen.
    drop(store);
    let store = Store::open(&data, &dir).unwrap();
    assert_eq!(store.snapshot(MAIN).unwrap().0, rev + 1);
}
