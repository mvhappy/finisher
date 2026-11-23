//! Arch D39 (#298, plan arch-schema9 Task 3): a store keeps reading a branch whose records come
//! from one model version up when their floor is this one. A record that used nothing this
//! Finisher does not know leaves the branch writable (owner decision 2026-11-23); one that
//! did makes the branch partial from its seq: still followed and read, never written to
//! (`NEWER_FORMAT` `class: "additive"`), and nothing state-derived is written past it.
//!
//! The values are synthetic (`schemaVersion = SCHEMA_VERSION + 1`, floor `SCHEMA_VERSION`): no
//! real additive step exists yet.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fin_core::{CoreError, Op, Project, Rational, Record, SCHEMA_VERSION, Tx, encode_record};
use fin_store::names::{SegmentName, hash12};
use fin_store::segment::{self, Header, Segment};
use fin_store::{MAIN, SNAPSHOT_EVERY, Store, db_path};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use tempfile::TempDir;

const S: u32 = SCHEMA_VERSION;

struct Env {
    _tmp: TempDir,
    root: PathBuf,
    dir: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    Env {
        dir: root.join("My Project"),
        root,
        _tmp: tmp,
    }
}

impl Env {
    fn data(&self, server: &str) -> PathBuf {
        self.root.join(format!("server-{server}"))
    }

    /// Server `name`, on its own database, with the test lease (it may commit).
    fn open(&self, name: &str) -> Store {
        let mut s = Store::open(&self.data(name), &self.dir).unwrap();
        s.set_test_lease(0, true);
        s
    }
}

/// Server `a` creates the project, and `b` follows it on a copy of its database at rev 0.
fn pair(e: &Env) -> (Store, Store) {
    let a = Store::create(&e.data("a"), &e.dir, "Demo", Rational::from_int(30), None).unwrap();
    let to = db_path(&e.data("b"), a.project_id());
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    Connection::open(a.db_path())
        .unwrap()
        .execute("VACUUM INTO ?1", [to.to_string_lossy()])
        .unwrap();
    (a, e.open("b"))
}

fn marker(n: u64) -> Op {
    serde_json::from_value(json!({ "op": "marker.add", "id": "$m", "timeline": "tl1",
                                   "at": n.to_string(), "label": format!("m{n}") }))
    .unwrap()
}

fn tx(s: &Store, id: &str, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev: s.head(MAIN),
        schema_version: S,
        args_hash: None,
        via: None,
        ops,
    }
}

/// Exports everything pending now (the 2 s delay passed).
fn export(s: &mut Store) {
    let t = Instant::now();
    s.tick_report(t).unwrap();
    let r = s.tick_report(t + Duration::from_secs(3)).unwrap().export;
    assert_eq!(r.error, None);
}

fn hash(b: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(b).to_hex())
}

fn seg_dir(dir: &Path) -> PathBuf {
    dir.join(".finisher").join("segments").join(MAIN)
}

/// The one segment `a` exported, and its record's hash.
fn first_segment(dir: &Path) -> (Segment, String) {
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

/// Writes a segment of `records` (seqs `first..`) chained after `prev`; returns its hash.
fn plant(e: &Env, s: &Store, prev: &Segment, first: u64, records: &[Vec<u8>]) -> String {
    let h = Header {
        format_version: 1,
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
    fs::write(seg_dir(&e.dir).join(name.to_string()), bytes).unwrap();
    hash
}

/// What a newer writer stored at `seq` after `parent`: a marker, one model version up with
/// this reader's floor when `newer`, plus an op and a key this reader does not know when
/// `unknown`.
fn record(seq: u64, parent: &str, newer: bool, unknown: bool) -> Vec<u8> {
    let intent = Tx {
        tx_id: format!("f{seq}"),
        author: "newer".into(),
        branch: MAIN.into(),
        base_rev: seq - 1,
        schema_version: S,
        args_hash: None,
        via: None,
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
fn chain(first: u64, parent: &str, count: u64) -> Vec<Vec<u8>> {
    let mut parent = parent.to_string();
    (first..first + count)
        .map(|seq| {
            let r = record(seq, &parent, false, false);
            parent = hash(&r);
            r
        })
        .collect()
}

fn markers(p: &Project) -> Vec<String> {
    p.timelines[0]
        .markers
        .iter()
        .map(|m| m.id.clone())
        .collect()
}

fn snapshot_seqs(s: &Store) -> Vec<u64> {
    let c = Connection::open(s.db_path()).unwrap();
    let mut stmt = c
        .prepare("SELECT seq FROM snapshots WHERE branch = ?1 ORDER BY seq")
        .unwrap();
    stmt.query_map([MAIN], |r| r.get::<_, i64>(0))
        .unwrap()
        .map(|r| r.unwrap() as u64)
        .collect()
}

fn record_bytes(s: &Store, seq: u64) -> Vec<u8> {
    Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT record_bytes FROM txs WHERE branch = ?1 AND seq = ?2",
            params![MAIN, seq as i64],
            |r| r.get(0),
        )
        .unwrap()
}

fn assert_update_needed(e: CoreError, since: u64) {
    assert_eq!(e.code, "NEWER_FORMAT", "{e:?}");
    assert_eq!(e.details["class"], "additive");
    assert_eq!(e.details["sinceSeq"], since);
    assert_eq!(e.details["schemaVersion"], S + 1);
    assert_eq!(e.details["supported"], S);
    assert!(e.fix.is_some());
}

/// Plan step 3.2: a follower imports a newer record holding an op and a key it does not know,
/// keeps following the records after it (past a snapshot boundary), applies what it knows, and
/// is read-only `NEWER_FORMAT {class: "additive"}` from that seq, also after a reopen. It writes
/// no snapshot at or after that seq, and keeps the record's bytes exactly.
#[test]
fn a_partial_branch_is_followed_and_never_written() {
    let e = env();
    let (mut a, mut b) = pair(&e);
    a.commit(tx(&a, "t1", vec![marker(1)])).unwrap();
    export(&mut a);
    let (seg1, tip) = first_segment(&e.dir);
    let newer = record(2, &tip, true, true);
    let seg2 = plant(&e, &b, &seg1, 2, std::slice::from_ref(&newer));
    let seg2 = segment::decode(
        &fs::read(
            seg_dir(&e.dir).join(
                SegmentName::new(seg1.header.epoch, 2, 2, hash12(&seg2).unwrap())
                    .unwrap()
                    .to_string(),
            ),
        )
        .unwrap(),
    )
    .unwrap();
    let later = chain(3, &hash(&newer), SNAPSHOT_EVERY);
    plant(&e, &b, &seg2, 3, &later);

    let r = b.import().unwrap();
    assert!(!r.newer, "{r:?}");
    assert_eq!(r.error, None);
    assert_eq!(b.head(MAIN), SNAPSHOT_EVERY + 2);
    let (_, state) = b.snapshot(MAIN).unwrap();
    let ids = markers(&state);
    assert!(
        ids.contains(&"m2".to_string()),
        "the known op applied: {ids:?}"
    );
    assert!(ids.contains(&format!("m{}", SNAPSHOT_EVERY + 2)), "{ids:?}");
    assert_eq!(
        record_bytes(&b, 2),
        newer,
        "the stored bytes are the folder's"
    );
    assert!(
        snapshot_seqs(&b).iter().all(|s| *s < 2),
        "no snapshot of a partial state: {:?}",
        snapshot_seqs(&b)
    );
    assert_eq!(
        b.read_only(),
        None,
        "the project is not newer: one branch is partial"
    );
    let warning = b
        .status()
        .warnings
        .into_iter()
        .find(|w| w.code == "NEWER_FORMAT");
    assert_eq!(warning.unwrap().details.unwrap()["sinceSeq"], 2);
    let err = b.commit(tx(&b, "b1", vec![marker(900)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);

    // Derived again at open.
    b.close().unwrap();
    let mut b = e.open("b");
    assert_eq!(b.snapshot(MAIN).unwrap().1, state);
    let err = b.commit(tx(&b, "b2", vec![marker(901)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}

/// Plan step 3.3: after a newer record that uses nothing this Finisher does not know, the
/// branch is not partial and a local commit at this version succeeds.
#[test]
fn a_newer_record_with_nothing_unknown_leaves_the_branch_writable() {
    let e = env();
    let (mut a, mut b) = pair(&e);
    a.commit(tx(&a, "t1", vec![marker(1)])).unwrap();
    export(&mut a);
    let (seg1, tip) = first_segment(&e.dir);
    plant(&e, &b, &seg1, 2, &[record(2, &tip, true, false)]);
    let r = b.import().unwrap();
    assert!(!r.newer && r.error.is_none(), "{r:?}");
    assert_eq!(b.head(MAIN), 2);
    assert!(b.status().warnings.iter().all(|w| w.code != "NEWER_FORMAT"));
    b.commit(tx(&b, "b1", vec![marker(3)])).unwrap();
    let mine: Value = serde_json::from_slice(&record_bytes(&b, 3)).unwrap();
    assert_eq!(
        mine["schemaVersion"], S,
        "older code writes at its own version"
    );
    assert!(mine.get("minSchemaVersion").is_none());
}

/// Inserts `project` as `main`'s DB snapshot at `seq`, one model version up with this reader's
/// floor, edited by `edit`.
fn plant_db_snapshot(s: &Store, seq: u64, project: &Project, edit: impl Fn(&mut Value)) {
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

/// Plan step 3.4 (store half): a newer DB snapshot with a field this Finisher does not know is
/// opened, and the branch is partial from its seq; one with an unknown enum member is passed
/// over and the state is rebuilt by replay, writable.
#[test]
fn newer_db_snapshots_are_read_leniently_or_passed_over() {
    let e = env();
    let (mut a, b) = pair(&e);
    drop(b);
    for n in 1..=3 {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let (_, state) = a.snapshot(MAIN).unwrap();
    let at2 = a.project_at(MAIN, 2).unwrap();
    let id = a.project_id().to_string();
    a.close().unwrap();

    // An unknown enum member: passed over, the records replay from the snapshot before it.
    let a = e.open("a");
    plant_db_snapshot(&a, 2, &at2, |v| {
        v["timelines"][0]["tracks"][0]["kind"] = json!("hologram");
    });
    drop(a);
    let mut a = e.open("a");
    assert_eq!(a.snapshot(MAIN).unwrap().1, state);
    a.commit(tx(&a, "t4", vec![marker(4)])).unwrap();
    let (_, state) = a.snapshot(MAIN).unwrap();
    a.close().unwrap();

    // An unknown field: read, and the branch is partial from its seq.
    let c = Connection::open(db_path(&e.data("a"), &id)).unwrap();
    c.execute("DELETE FROM snapshots WHERE seq = 2", [])
        .unwrap();
    drop(c);
    let a = e.open("a");
    plant_db_snapshot(&a, 2, &at2, |v| v["novel"] = json!({ "x": 1 }));
    drop(a);
    let mut a = e.open("a");
    assert_eq!(a.snapshot(MAIN).unwrap().1, state);
    let err = a.commit(tx(&a, "t5", vec![marker(5)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}
