//! Shared helpers of the arch D39 tests (`additive.rs`, `additive_basis.rs`): a newer writer's
//! records and snapshots, planted in a project folder or a database, and the stores that read
//! them.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fin_core::{CoreError, Link, Op, Project, Rational, Record, SCHEMA_VERSION, Tx, encode_record};
use fin_store::names::{SegmentName, hash12};
use fin_store::segment::{self, Header, Segment};
use fin_store::{BranchCreate, BranchSet, CherryPickReq, MergeReq};
use fin_store::{MAIN, Store, db_path};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use tempfile::TempDir;

pub const S: u32 = SCHEMA_VERSION;

pub struct Env {
    pub _tmp: TempDir,
    pub root: PathBuf,
    pub dir: PathBuf,
}

pub fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    Env {
        dir: root.join("My Project"),
        root,
        _tmp: tmp,
    }
}

impl Env {
    pub fn data(&self, server: &str) -> PathBuf {
        self.root.join(format!("server-{server}"))
    }

    /// Server `name`, on its own database, with the test lease (it may commit).
    pub fn open(&self, name: &str) -> Store {
        let mut s = Store::open(&self.data(name), &self.dir).unwrap();
        s.set_test_lease(0, true);
        s
    }
}

/// Server `a` creates the project, and `b` follows it on a copy of its database at rev 0.
pub fn pair(e: &Env) -> (Store, Store) {
    let a = Store::create(&e.data("a"), &e.dir, "Demo", Rational::from_int(30), None).unwrap();
    let to = db_path(&e.data("b"), a.project_id());
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    Connection::open(a.db_path())
        .unwrap()
        .execute("VACUUM INTO ?1", [to.to_string_lossy()])
        .unwrap();
    (a, e.open("b"))
}

pub fn marker(n: u64) -> Op {
    serde_json::from_value(json!({ "op": "marker.add", "id": "$m", "timeline": "tl1",
                                   "at": n.to_string(), "label": format!("m{n}") }))
    .unwrap()
}

pub fn tx(s: &Store, id: &str, ops: Vec<Op>) -> Tx {
    tx_on(s, MAIN, id, ops)
}

pub fn tx_on(s: &Store, branch: &str, id: &str, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: s.head(branch),
        schema_version: S,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

/// Exports everything pending now (the 2 s delay passed).
pub fn export(s: &mut Store) {
    let t = Instant::now();
    s.tick_report(t).unwrap();
    let r = s.tick_report(t + Duration::from_secs(3)).unwrap().export;
    assert_eq!(r.error, None);
}

pub fn hash(b: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(b).to_hex())
}

pub fn seg_dir(dir: &Path) -> PathBuf {
    dir.join(".finisher").join("segments").join(MAIN)
}

/// The one segment `a` exported, and its record's hash.
pub fn first_segment(dir: &Path) -> (Segment, String) {
    let path = fs::read_dir(seg_dir(dir))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let seg = segment::decode(&fs::read(path).unwrap()).unwrap();
    let tip = hash(seg.records.last().unwrap());
    (seg, tip)
}

/// Writes a segment of `records` (seqs `first..`) chained after `prev`; returns it.
pub fn plant(e: &Env, s: &Store, prev: &Segment, first: u64, records: &[Vec<u8>]) -> Segment {
    let h = Header {
        // Format 2 holds `branch` records.
        format_version: 2,
        min_reader_version: 1,
        project_id: s.project_id().into(),
        branch: MAIN.into(),
        writer_id: "someone-newer".into(),
        epoch: prev.header.epoch,
        first_seq: first,
        last_seq: first + records.len() as u64 - 1,
        prev_segment_hash: Some(prev.hash.clone()),
        op_schema_versions: [1, 1],
        created_at: 0,
        genesis_hash: s.genesis_hash(),
        branch_record: None,
        pack: false,
        replaces: Vec::new(),
    };
    let refs: Vec<&[u8]> = records.iter().map(Vec::as_slice).collect();
    let (bytes, hash) = segment::encode(&h, &refs);
    let name = SegmentName::new(h.epoch, h.first_seq, h.last_seq, hash12(&hash).unwrap()).unwrap();
    fs::write(seg_dir(&e.dir).join(name.to_string()), &bytes).unwrap();
    segment::decode(&bytes).unwrap()
}

/// What a newer writer stored at `seq` after `parent`: a marker, one model version up with
/// this reader's floor when `newer`, plus an op and a key this reader does not know when
/// `unknown`.
pub fn record(seq: u64, parent: &str, newer: bool, unknown: bool) -> Vec<u8> {
    record_on(MAIN, seq, parent, newer, unknown)
}

/// [`record`] on `branch`.
pub fn record_on(branch: &str, seq: u64, parent: &str, newer: bool, unknown: bool) -> Vec<u8> {
    let intent = Tx {
        tx_id: format!("f{branch}{seq}"),
        author: "newer".into(),
        branch: branch.into(),
        base_rev: seq - 1,
        schema_version: S,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![marker(seq)],
    };
    let bindings: BTreeMap<String, String> = [("$m".to_string(), format!("m{seq}"))].into();
    let resolved = fin_core::resolve_ops(&intent.ops, &bindings).unwrap();
    let inverse = vec![
        serde_json::from_value(json!({ "op": "marker.remove", "marker": format!("m{seq}") }))
            .unwrap(),
    ];
    let r = Record::new_edit(
        intent.tx_id.clone(),
        seq,
        S,
        Some(parent.to_string()),
        "newer".into(),
        1_700_000_000_000,
        intent,
        resolved,
        inverse,
        bindings,
    );
    let mut v: Value = serde_json::from_slice(&encode_record(&r)).unwrap();
    if newer {
        v["schemaVersion"] = json!(S + 1);
        v["minSchemaVersion"] = json!(S);
        v["intent"]["schemaVersion"] = json!(S + 1);
    }
    if unknown {
        let novel = json!({ "op": "future.op", "target": "tl1" });
        for ptr in ["/intent/ops", "/resolved"] {
            let ops = v.pointer_mut(ptr).unwrap().as_array_mut().unwrap();
            ops[0]["novel"] = json!(true);
            ops.push(novel.clone());
        }
    }
    serde_json::to_vec(&v).unwrap()
}

/// `count` current-version records after `parent`, from seq `first`.
pub fn chain(first: u64, parent: &str, count: u64) -> Vec<Vec<u8>> {
    let mut parent = parent.to_string();
    (first..first + count)
        .map(|seq| {
            let r = record(seq, &parent, false, false);
            parent = hash(&r);
            r
        })
        .collect()
}

pub fn markers(p: &Project) -> Vec<String> {
    p.timelines[0]
        .markers
        .iter()
        .map(|m| m.id.clone())
        .collect()
}

pub fn snapshot_seqs(s: &Store) -> Vec<u64> {
    let c = Connection::open(s.db_path()).unwrap();
    let mut stmt = c
        .prepare("SELECT seq FROM snapshots WHERE branch = ?1 ORDER BY seq")
        .unwrap();
    stmt.query_map([MAIN], |r| r.get::<_, i64>(0))
        .unwrap()
        .map(|r| r.unwrap() as u64)
        .collect()
}

pub fn record_bytes(s: &Store, seq: u64) -> Vec<u8> {
    Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT record_bytes FROM txs WHERE branch = ?1 AND seq = ?2",
            params![MAIN, seq as i64],
            |r| r.get(0),
        )
        .unwrap()
}

pub fn assert_update_needed(e: CoreError, since: u64) {
    assert_eq!(e.code, "NEWER_FORMAT", "{e:?}");
    assert_eq!(e.details["class"], "additive");
    assert_eq!(e.details["sinceSeq"], since);
    assert_eq!(e.details["schemaVersion"], S + 1);
    assert_eq!(e.details["supported"], S);
    assert!(e.fix.is_some());
}

/// Inserts `project` as `main`'s DB snapshot at `seq`, one model version up with this reader's
/// floor, edited by `edit`.
pub fn plant_db_snapshot(s: &Store, seq: u64, project: &Project, edit: impl Fn(&mut Value)) {
    let mut v = serde_json::to_value(project).unwrap();
    v["schemaVersion"] = json!(S + 1);
    v["minModelSchemaVersion"] = json!(S);
    edit(&mut v);
    Connection::open(s.db_path())
        .unwrap()
        .execute(
            "INSERT INTO snapshots (branch, seq, json) VALUES (?1, ?2, ?3)",
            params![MAIN, seq as i64, v.to_string()],
        )
        .unwrap();
}

/// `a` commits and exports one record; returns the pair, `a`'s segment and its record's hash.
pub fn started(e: &Env) -> (Store, Store, Segment, String) {
    let (mut a, b) = pair(e);
    a.commit(tx(&a, "t1", vec![marker(1)])).unwrap();
    export(&mut a);
    let (seg1, tip) = first_segment(&e.dir);
    (a, b, seg1, tip)
}

/// A `branch` record on `main` at `seq` making `id` from `main` at `fork_seq` (`fork_hash`).
pub fn branch_record(seq: u64, parent: &str, id: &str, fork_seq: u64, fork_hash: &str) -> Vec<u8> {
    let intent = Tx {
        tx_id: format!("b{seq}"),
        author: "newer".into(),
        branch: MAIN.into(),
        base_rev: seq - 1,
        schema_version: S,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![],
    };
    let mut r = Record::new_edit(
        intent.tx_id.clone(),
        seq,
        S,
        Some(parent.to_string()),
        "newer".into(),
        1_700_000_000_000,
        intent,
        vec![],
        vec![],
        BTreeMap::new(),
    );
    r.set_link(Link::Branch {
        branch_id: id.into(),
        name: format!("{id}-name"),
        fork_seq,
        fork_hash: Some(fork_hash.into()),
        epoch: 0,
        recovers: None,
        parent: None,
        appender: None,
    });
    encode_record(&r)
}

/// Writes `id`'s first segment, made by the `branch` record `made_by`.
pub fn plant_child(e: &Env, s: &Store, id: &str, made_by: &[u8], first: u64, records: &[Vec<u8>]) {
    let h = Header {
        format_version: 2,
        min_reader_version: 1,
        project_id: s.project_id().into(),
        branch: id.into(),
        writer_id: "someone-newer".into(),
        epoch: 0,
        first_seq: first,
        last_seq: first + records.len() as u64 - 1,
        prev_segment_hash: None,
        op_schema_versions: [1, 1],
        created_at: 0,
        genesis_hash: s.genesis_hash(),
        branch_record: Some(hash(made_by)),
        pack: false,
        replaces: Vec::new(),
    };
    let refs: Vec<&[u8]> = records.iter().map(Vec::as_slice).collect();
    let (bytes, hash) = segment::encode(&h, &refs);
    let name = SegmentName::new(0, first, h.last_seq, hash12(&hash).unwrap()).unwrap();
    let dir = e.dir.join(".finisher").join("segments").join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name.to_string()), bytes).unwrap();
}

pub fn imported(s: &mut Store) {
    let r = s.import().unwrap();
    assert!(!r.newer && r.error.is_none(), "{r:?}");
}

pub fn rename(s: &mut Store, branch: &str, name: &str) -> Result<fin_core::CommittedTx, CoreError> {
    s.set_branch(BranchSet {
        tx_id: format!("set-{name}"),
        author: "test".into(),
        branch: branch.into(),
        name: Some(name.into()),
        archived: None,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .map_err(CoreError::from)
}

/// `main` (fully known, writable) with branch `br1` forked at 1, whose own record at 2 holds
/// an op and a key this Finisher does not know: `br1` is partial from 2, `main` is not.
pub fn partial_child(e: &Env) -> Store {
    let (_a, mut b, seg1, tip) = started(e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    plant(e, &b, &seg1, 2, std::slice::from_ref(&made));
    plant_child(
        e,
        &b,
        "br1",
        &made,
        2,
        &[record_on("br1", 2, &tip, true, true)],
    );
    imported(&mut b);
    assert_eq!(b.head("br1"), 2);
    b
}

pub fn pick(s: &mut Store, origin: &str, into: &str) -> Result<(), CoreError> {
    s.cherry_pick(CherryPickReq {
        tx_id: format!("pick-{origin}"),
        author: "test".into(),
        origin: origin.into(),
        into: into.into(),
        dry_run: false,
        args_hash: None,
    })
    .map(|_| ())
    .map_err(CoreError::from)
}

pub fn merge(s: &mut Store, id: &str, up_to: Option<u64>) -> Result<(), CoreError> {
    s.merge(MergeReq {
        tx_id: id.into(),
        author: "test".into(),
        from: MAIN.into(),
        into: "br1".into(),
        skip_conflicting: false,
        include: None,
        source_up_to: up_to,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .map(|_| ())
    .map_err(CoreError::from)
}

pub fn record_bytes_on(s: &Store, branch: &str, seq: u64) -> Vec<u8> {
    Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT record_bytes FROM txs WHERE branch = ?1 AND seq = ?2",
            params![branch, seq as i64],
            |r| r.get(0),
        )
        .unwrap()
}

/// `main` with markers 1 and 2 and branch `br` made here at 2 (its fork snapshot at 2, its
/// own `branch` record at 3: its head), closed; returns the branch id, `main`'s state at 1
/// and at 2.
pub fn forked_at_2(e: &Env) -> (String, Project, Project) {
    let (mut a, b) = pair(e);
    drop(b);
    for n in 1..=2 {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let br = a
        .create_branch(BranchCreate {
            tx_id: "mk".into(),
            author: "test".into(),
            name: Some("try".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap()
        .branch
        .id;
    let (at1, at2) = (
        a.project_at(MAIN, 1).unwrap(),
        a.project_at(MAIN, 2).unwrap(),
    );
    a.close().unwrap();
    (br, at1, at2)
}

/// Replaces `branch`'s snapshot at `seq` in server `a`'s database by `v`.
pub fn replace_snapshot(e: &Env, branch: &str, seq: u64, v: &Value) {
    let s = e.open("a");
    let c = Connection::open(s.db_path()).unwrap();
    drop(s);
    let n = c
        .execute(
            "UPDATE snapshots SET json = ?1 WHERE branch = ?2 AND seq = ?3",
            params![v.to_string(), branch, seq as i64],
        )
        .unwrap();
    assert_eq!(n, 1);
}

/// Sets `branch`'s snapshot at `seq` in the database at `db` to `v`, through a connection of
/// its own.
pub fn set_snapshot(db: &Path, branch: &str, seq: u64, v: &Value) {
    let n = Connection::open(db)
        .unwrap()
        .execute(
            "UPDATE snapshots SET json = ?1 WHERE branch = ?2 AND seq = ?3",
            params![v.to_string(), branch, seq as i64],
        )
        .unwrap();
    assert_eq!(n, 1);
}

/// [`record`] one model version up whose intent starts with an op this reader does not know:
/// the marker add sits at op index 1.
pub fn record_unknown_first(seq: u64, parent: &str) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(&record(seq, parent, true, false)).unwrap();
    let novel = json!({ "op": "future.op", "target": "tl1" });
    for ptr in ["/intent/ops", "/resolved"] {
        let ops = v.pointer_mut(ptr).unwrap().as_array_mut().unwrap();
        ops.insert(0, novel.clone());
    }
    serde_json::to_vec(&v).unwrap()
}

pub fn diff_json(s: &Store, branch: &str, seq: u64) -> Value {
    let d: String = Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT diff FROM txs WHERE branch = ?1 AND seq = ?2",
            params![branch, seq as i64],
            |r| r.get(0),
        )
        .unwrap();
    serde_json::from_str(&d).unwrap()
}

/// A newer record on `branch` at `seq` after `parent` (one model version up, this reader's
/// floor) holding exactly `ops`, with `inverse` and no bindings.
pub fn newer_with(
    branch: &str,
    seq: u64,
    parent: &str,
    ops: Vec<Value>,
    inverse: Vec<Value>,
) -> Vec<u8> {
    let mut v: Value =
        serde_json::from_slice(&record_on(branch, seq, parent, true, false)).unwrap();
    v["intent"]["ops"] = json!(ops);
    v["resolved"] = json!(ops);
    v["inverse"] = json!(inverse);
    v["bindings"] = json!({});
    serde_json::to_vec(&v).unwrap()
}

/// Inserts the record `bytes` as a row of `branch` in the database at `db`, through a
/// connection of its own (exported, an empty diff).
pub fn insert_row(db: &std::path::Path, branch: &str, bytes: &[u8]) {
    let v: Value = serde_json::from_slice(bytes).unwrap();
    Connection::open(db)
        .unwrap()
        .execute(
            "INSERT INTO txs (seq, branch, tx_id, kind, record_bytes, tx_hash, parent_hash, epoch,
                              exported, diff, schema_version, author, committed_at)
             VALUES (?1, ?2, ?3, 'edit', ?4, ?5, ?6, 0, 1, ?7, ?8, ?9, ?10)",
            params![
                v["seq"].as_i64().unwrap(),
                branch,
                v["txId"].as_str().unwrap(),
                bytes,
                hash(bytes),
                v["parentHash"].as_str(),
                json!({ "changes": [], "shifts": [] }).to_string(),
                v["schemaVersion"].as_i64().unwrap(),
                v["author"].as_str().unwrap(),
                v["committedAt"].as_i64().unwrap(),
            ],
        )
        .unwrap();
}

pub fn tx_hash(db: &std::path::Path, branch: &str, seq: u64) -> String {
    Connection::open(db)
        .unwrap()
        .query_row(
            "SELECT tx_hash FROM txs WHERE branch = ?1 AND seq = ?2",
            params![branch, seq as i64],
            |r| r.get(0),
        )
        .unwrap()
}

/// The marker `at2` holds and `at1` does not.
pub fn added(at1: &Project, at2: &Project) -> String {
    let before = markers(at1);
    markers(at2)
        .into_iter()
        .find(|m| !before.contains(m))
        .unwrap()
}

/// A fork snapshot of `at1` marked `partialSince` seq 2 at `version`.
pub fn fork_seed(at1: &Project, version: u32) -> Value {
    let mut v = serde_json::to_value(at1).unwrap();
    v["partialSince"] = json!({ "seq": 2, "schemaVersion": version });
    v
}

/// Sets `bytes` aside in `s`'s quarantine, as a diverged tail's record.
pub fn quarantined(s: &Store, bytes: &[u8]) {
    Connection::open(s.db_path())
        .unwrap()
        .execute(
            "INSERT INTO quarantine (tx_hash, branch, origin, reason, detail, record_bytes,
                                     added_at, seen_at, current)
             VALUES (?1, 'main', 'local', 'DIVERGED_TAIL', 'planted', ?2, 0, 0, 1)",
            params![hash(bytes), bytes],
        )
        .unwrap();
}
