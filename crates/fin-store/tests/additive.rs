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

use fin_core::{CoreError, Link, Op, Project, Rational, Record, SCHEMA_VERSION, Tx, encode_record};
use fin_store::names::{SegmentName, hash12};
use fin_store::segment::{self, Header, Segment};
use fin_store::{BranchCreate, BranchSet, CherryPickReq, MergeReq, ReadOnlyReason};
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
    tx_on(s, MAIN, id, ops)
}

fn tx_on(s: &Store, branch: &str, id: &str, ops: Vec<Op>) -> Tx {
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

/// Writes a segment of `records` (seqs `first..`) chained after `prev`; returns it.
fn plant(e: &Env, s: &Store, prev: &Segment, first: u64, records: &[Vec<u8>]) -> Segment {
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
fn record(seq: u64, parent: &str, newer: bool, unknown: bool) -> Vec<u8> {
    record_on(MAIN, seq, parent, newer, unknown)
}

/// [`record`] on `branch`.
fn record_on(branch: &str, seq: u64, parent: &str, newer: bool, unknown: bool) -> Vec<u8> {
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

// ---------------------------------------------------------------------------------------------
// Review of batch 1 (Codex, 2026-11-23): blockers 2 to 8.

/// `a` commits and exports one record; returns the pair, `a`'s segment and its record's hash.
fn started(e: &Env) -> (Store, Store, Segment, String) {
    let (mut a, b) = pair(e);
    a.commit(tx(&a, "t1", vec![marker(1)])).unwrap();
    export(&mut a);
    let (seg1, tip) = first_segment(&e.dir);
    (a, b, seg1, tip)
}

/// A `branch` record on `main` at `seq` making `id` from `main` at `fork_seq` (`fork_hash`).
fn branch_record(seq: u64, parent: &str, id: &str, fork_seq: u64, fork_hash: &str) -> Vec<u8> {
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
    });
    encode_record(&r)
}

/// Writes `id`'s first segment, made by the `branch` record `made_by`.
fn plant_child(e: &Env, s: &Store, id: &str, made_by: &[u8], first: u64, records: &[Vec<u8>]) {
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

fn imported(s: &mut Store) {
    let r = s.import().unwrap();
    assert!(!r.newer && r.error.is_none(), "{r:?}");
}

fn rename(s: &mut Store, branch: &str, name: &str) -> Result<fin_core::CommittedTx, CoreError> {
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

/// Blocker 2: a branch whose `branch` record forks from a partial state is partial from the
/// parent's mark (its fork snapshot says so), also cold after a reopen.
#[test]
fn a_branch_forked_from_a_partial_state_is_partial() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let newer = record(2, &tip, true, true);
    let seg2 = plant(&e, &b, &seg1, 2, std::slice::from_ref(&newer));
    let made = branch_record(3, &hash(&newer), "br1", 2, &hash(&newer));
    plant(&e, &b, &seg2, 3, std::slice::from_ref(&made));
    imported(&mut b);
    assert_eq!(b.head("br1"), 2);
    let fork: Value = Connection::open(b.db_path())
        .unwrap()
        .query_row(
            "SELECT json FROM snapshots WHERE branch = 'br1' AND seq = 2",
            [],
            |r| r.get::<_, String>(0),
        )
        .map(|j| serde_json::from_str(&j).unwrap())
        .unwrap();
    assert_eq!(
        fork["partialSince"],
        json!({ "seq": 2, "schemaVersion": S + 1 })
    );
    let err = b
        .commit(tx_on(&b, "br1", "c1", vec![marker(50)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    b.close().unwrap();
    let mut b = e.open("b");
    assert_eq!(b.head("br1"), 2);
    let err = b
        .commit(tx_on(&b, "br1", "c2", vec![marker(51)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    // A branch made here from the partial state is refused up front too.
    let err = b
        .create_branch(BranchCreate {
            tx_id: "mk".into(),
            author: "test".into(),
            name: Some("mine".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}

/// `main` (fully known, writable) with branch `br1` forked at 1, whose own record at 2 holds
/// an op and a key this Finisher does not know: `br1` is partial from 2, `main` is not.
fn partial_child(e: &Env) -> Store {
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

/// Blocker 3: renaming or archiving a partial branch, and a commit to it whose op would fail,
/// are `NEWER_FORMAT` before anything is applied; `main` stays writable.
#[test]
fn every_write_to_a_partial_branch_is_refused_up_front() {
    let e = env();
    let mut b = partial_child(&e);
    assert_update_needed(rename(&mut b, "br1", "other").unwrap_err(), 2);
    let gone = serde_json::from_value(json!({ "op": "marker.remove", "marker": "m999" })).unwrap();
    let err = b.commit(tx_on(&b, "br1", "c1", vec![gone])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    b.commit(tx(&b, "c2", vec![marker(60)])).unwrap();
}

/// Blocker 4: a newer DB snapshot that appears under a warm store (another connection) at
/// the head it has cached still makes the branch partial there.
#[test]
fn a_newer_db_snapshot_reaches_a_warm_store() {
    let e = env();
    let (mut a, b) = pair(&e);
    drop(b);
    for n in 1..=2 {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let at2 = a.project_at(MAIN, 2).unwrap();
    assert_eq!(a.head(MAIN), 2);
    plant_db_snapshot(&a, 2, &at2, |v| v["novel"] = json!({ "x": 1 }));
    let err = a.commit(tx(&a, "t3", vec![marker(3)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    assert!(a.status().warnings.iter().any(|w| w.code == "NEWER_FORMAT"));
}

/// Blocker 5: a newer record whose ops all decode but one does not apply is kept, its branch
/// is partial from it, and the import goes on; the project is not newer.
#[test]
fn an_op_that_does_not_apply_marks_the_branch_and_import_goes_on() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let mut v: Value = serde_json::from_slice(&record(2, &tip, true, false)).unwrap();
    let gone = json!({ "op": "marker.remove", "marker": "m999" });
    for ptr in ["/intent/ops", "/resolved"] {
        v.pointer_mut(ptr)
            .unwrap()
            .as_array_mut()
            .unwrap()
            .push(gone.clone());
    }
    let rec2 = serde_json::to_vec(&v).unwrap();
    let seg2 = plant(&e, &b, &seg1, 2, std::slice::from_ref(&rec2));
    plant(&e, &b, &seg2, 3, &chain(3, &hash(&rec2), 2));
    imported(&mut b);
    assert_eq!(b.head(MAIN), 4);
    assert_eq!(b.read_only(), None);
    let err = b.commit(tx(&b, "c1", vec![marker(70)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    b.close().unwrap();
    let mut b = e.open("b");
    let err = b.commit(tx(&b, "c2", vec![marker(71)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}

/// Blocker 5: a record that stops the branch keeps its versions, floor and class in the
/// report.
#[test]
fn a_breaking_record_is_reported_with_its_versions() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let mut v: Value = serde_json::from_slice(&record(2, &tip, true, false)).unwrap();
    v["minSchemaVersion"] = json!(S + 1);
    let seg2 = plant(&e, &b, &seg1, 2, &[serde_json::to_vec(&v).unwrap()]);
    let r = b.import().unwrap();
    assert!(r.newer);
    let why = r.newer_error.expect("the refusal is kept");
    assert_eq!(why.code, "NEWER_FORMAT");
    assert_eq!(why.details["class"], "breaking");
    assert_eq!(why.details["schemaVersion"], S + 1);
    assert_eq!(why.details["minSchemaVersion"], S + 1);
    assert_eq!(why.details["supported"], S);
    assert_eq!(why.details["seq"], 2);
    assert_eq!(why.details["segment"], seg2.hash);
}

/// Blocker 6: a project created by an additive writer (its file one model version up, with
/// this Finisher's floor) opens writable; without the floor it is newer. The file this code
/// writes has no `minSchemaVersion`.
#[test]
fn a_project_made_by_an_additive_writer_opens_writable() {
    let e = env();
    let (a, b) = pair(&e);
    drop(b);
    a.close().unwrap();
    let path = fin_store::project_file(&e.dir);
    let mut file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(file.get("minSchemaVersion").is_none(), "{file}");
    file["schemaVersion"] = json!(S + 1);
    file["minSchemaVersion"] = json!(S);
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let mut c = e.open("c");
    assert_ne!(c.read_only(), Some(ReadOnlyReason::NewerFormat));
    c.commit(tx(&c, "c1", vec![marker(1)])).unwrap();
    c.close().unwrap();

    file.as_object_mut().unwrap().remove("minSchemaVersion");
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let d = e.open("d");
    assert_eq!(d.read_only(), Some(ReadOnlyReason::NewerFormat));
}

/// Blocker 7: a newer row whose stored diff names a change kind this Finisher does not know
/// is read: the entries it cannot decode are left out, never `INVALID_FORMAT`.
#[test]
fn a_newer_rows_diff_is_read_tolerantly() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    plant(&e, &b, &seg1, 2, &[record(2, &tip, true, false)]);
    imported(&mut b);
    let diff = json!({ "changes": [
        { "kind": "hologram", "id": "x1", "change": "added", "op": 0 },
        { "kind": "marker", "id": "m2", "change": "added", "op": 0 } ], "shifts": [] });
    Connection::open(b.db_path())
        .unwrap()
        .execute(
            "UPDATE txs SET diff = ?1 WHERE branch = ?2 AND seq = 2",
            params![diff.to_string(), MAIN],
        )
        .unwrap();
    let txs = b.ops_since(MAIN, 0).unwrap();
    assert_eq!(txs.len(), 2);
    assert_eq!(txs[1].diff.changes.len(), 1);
}

fn pick(s: &mut Store, origin: &str, into: &str) -> Result<(), CoreError> {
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

fn merge(s: &mut Store, id: &str, up_to: Option<u64>) -> Result<(), CoreError> {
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

/// Blocker 8: a newer tx this Finisher understood in full is copied (cherry-pick, merge) at
/// this version; a partial one is refused `NEWER_FORMAT {class: "additive"}`.
#[test]
fn understood_newer_txs_are_copied_and_partial_ones_refused() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    let understood = record(3, &hash(&made), true, false);
    let partial = record(4, &hash(&understood), true, true);
    plant(&e, &b, &seg1, 2, &[made, understood, partial]);
    imported(&mut b);
    assert_eq!(b.head(MAIN), 4);

    pick(&mut b, "fmain3", "br1").unwrap();
    let mine: Value = serde_json::from_slice(&record_bytes_on(&b, "br1", 2)).unwrap();
    assert_eq!(mine["schemaVersion"], S);
    assert_update_needed(pick(&mut b, "fmain4", "br1").unwrap_err(), 4);

    let e2 = env();
    let (_a, mut c, seg1, tip) = started(&e2);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    let understood = record(3, &hash(&made), true, false);
    let partial = record(4, &hash(&understood), true, true);
    plant(&e2, &c, &seg1, 2, &[made, understood, partial]);
    imported(&mut c);
    assert_update_needed(merge(&mut c, "mg1", None).unwrap_err(), 4);
    merge(&mut c, "mg2", Some(3)).unwrap();
    assert!(markers(&c.snapshot("br1").unwrap().1).contains(&"m3".to_string()));
}

fn record_bytes_on(s: &Store, branch: &str, seq: u64) -> Vec<u8> {
    Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT record_bytes FROM txs WHERE branch = ?1 AND seq = ?2",
            params![branch, seq as i64],
            |r| r.get(0),
        )
        .unwrap()
}

// ---------------------------------------------------------------------------------------------
// Second review of batch 1 (Codex, 2026-11-23).

/// `main` with markers 1 and 2 and branch `br` made here at 2 (its fork snapshot only),
/// closed; returns the branch id, `main`'s state at 1 and at 2.
fn forked_at_2(e: &Env) -> (String, Project, Project) {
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
fn replace_snapshot(e: &Env, branch: &str, seq: u64, v: &Value) {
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

/// Blocker 1 (and the earlier blocker 2 without the parent's record to find): a fork
/// snapshot marked `partialSince` a version above this one is trusted and marks the branch
/// partial on its own; one marked at a version this Finisher supports (written by older
/// code from a parent it read in part) is not trusted: the fork state is rebuilt from the
/// parent's records, and the branch is writable. Third review, blocker 1: also by a head that
/// stays warm while another connection replaces the row (same fork rev and hash).
#[test]
fn a_fork_snapshot_mark_is_honoured_only_above_this_version() {
    let e = env();
    let (br, at1, at2) = forked_at_2(&e);
    let seed = |version: u32| {
        let mut v = serde_json::to_value(&at1).unwrap();
        v["partialSince"] = json!({ "seq": 2, "schemaVersion": version });
        v
    };

    replace_snapshot(&e, &br, 2, &seed(S + 1));
    let mut a = e.open("a");
    assert_eq!(
        a.snapshot(&br).unwrap().1,
        at1,
        "what this Finisher could build"
    );
    let err = a
        .commit(tx_on(&a, &br, "c1", vec![marker(50)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);

    // Third review, blocker 1: the head stays warm while another connection replaces the
    // row by one marked at this version. The fork's rev and hash are unchanged, but the state
    // the head was built from is superseded: it is rebuilt from the parent, not kept.
    set_snapshot(a.db_path(), &br, 2, &seed(S));
    assert_eq!(
        a.snapshot(&br).unwrap(),
        (2, at2.clone()),
        "the warm head is rebuilt from the parent too"
    );
    a.commit(tx_on(&a, &br, "c2", vec![marker(51)])).unwrap();
    let warm = a.snapshot(&br).unwrap();
    a.close().unwrap();
    // Cold, the row marked at this version is passed over the same way.
    let mut a = e.open("a");
    assert_eq!(a.snapshot(&br).unwrap(), warm, "what a cold open builds");
    let ids = markers(&warm.1);
    assert_eq!(ids.len(), 3, "m1, m2 from the parent and c2's: {ids:?}");
    assert!(a.status().warnings.iter().all(|w| w.code != "NEWER_FORMAT"));
    a.commit(tx_on(&a, &br, "c3", vec![marker(52)])).unwrap();
}

/// Sets `branch`'s snapshot at `seq` in the database at `db` to `v`, through a connection of
/// its own.
fn set_snapshot(db: &Path, branch: &str, seq: u64, v: &Value) {
    let n = Connection::open(db)
        .unwrap()
        .execute(
            "UPDATE snapshots SET json = ?1 WHERE branch = ?2 AND seq = ?3",
            params![v.to_string(), branch, seq as i64],
        )
        .unwrap();
    assert_eq!(n, 1);
}

/// Blocker 3: a branch whose only state is a newer fork snapshot that does not decode (an
/// unknown enum member under a floor this Finisher meets) opens from its parent's history.
#[test]
fn an_unreadable_fork_snapshot_falls_back_to_the_parent() {
    let e = env();
    let (br, _, at2) = forked_at_2(&e);
    let mut v = serde_json::to_value(&at2).unwrap();
    v["schemaVersion"] = json!(S + 1);
    v["minModelSchemaVersion"] = json!(S);
    v["timelines"][0]["tracks"][0]["kind"] = json!("hologram");
    replace_snapshot(&e, &br, 2, &v);
    let mut a = e.open("a");
    assert_eq!(a.snapshot(&br).unwrap(), (2, at2));
    a.commit(tx_on(&a, &br, "c1", vec![marker(50)])).unwrap();
    assert_eq!(a.head(&br), 3);
}

/// Blocker 4: a fully understood newer tx after a partial one on the same branch is copied
/// (cherry-pick, a merge limited to it): the check is per tx, not the source branch's mark.
#[test]
fn an_understood_newer_tx_after_a_partial_one_is_copied() {
    let setup = |e: &Env| {
        let (_a, mut b, seg1, tip) = started(e);
        let made = branch_record(2, &tip, "br1", 1, &tip);
        let partial = record(3, &hash(&made), true, true);
        let understood = record(4, &hash(&partial), true, false);
        plant(e, &b, &seg1, 2, &[made, partial, understood]);
        imported(&mut b);
        assert_eq!(b.head(MAIN), 4);
        b
    };
    let e = env();
    let mut b = setup(&e);
    pick(&mut b, "fmain4", "br1").unwrap();
    assert!(markers(&b.snapshot("br1").unwrap().1).contains(&"m4".to_string()));
    assert_update_needed(pick(&mut b, "fmain3", "br1").unwrap_err(), 3);

    let e2 = env();
    let mut c = setup(&e2);
    c.merge(MergeReq {
        tx_id: "mg".into(),
        author: "test".into(),
        from: MAIN.into(),
        into: "br1".into(),
        skip_conflicting: false,
        include: Some(vec!["fmain4".into()]),
        source_up_to: None,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    let ids = markers(&c.snapshot("br1").unwrap().1);
    assert!(
        ids.contains(&"m4".to_string()) && !ids.contains(&"m3".to_string()),
        "{ids:?}"
    );
}

/// Blocker 6: a newer DB snapshot that does not decode is passed over by replay, so verify
/// lists it apart, not as a snapshot mismatch.
#[test]
fn verify_lists_a_passed_over_snapshot_apart() {
    let e = env();
    let (mut a, b) = pair(&e);
    drop(b);
    for n in 1..=3 {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let at2 = a.project_at(MAIN, 2).unwrap();
    plant_db_snapshot(&a, 2, &at2, |v| {
        v["timelines"][0]["tracks"][0]["kind"] = json!("hologram");
    });
    let report = a.verify();
    let replay = report
        .checks
        .iter()
        .find(|c| c.name == "replay_matches_live")
        .unwrap();
    assert!(replay.ok, "{:?}", replay.details);
    let main = &replay.details["branches"][0];
    assert_eq!(main["snapshotMismatches"], json!([]));
    assert_eq!(main["snapshotsPassedOver"], json!([2]));
}

// ---------------------------------------------------------------------------------------------
// Third review of batch 1 (Codex, 2026-11-23).

/// Blocker 2: copy planning judges each newer tx on the state before it from one forward
/// replay of the source, not a replay of its own from the last snapshot. A partial tx stops
/// periodic snapshots, so `N` understood newer txs after it would otherwise replay
/// `1 + 2 + … + N` rows. Merge and review planning both stay linear in `N`.
#[test]
fn copy_planning_replays_a_newer_range_once() {
    const N: u64 = 60;
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    let mut records = vec![made];
    for seq in 3..4 + N {
        let r = record(seq, &hash(records.last().unwrap()), true, seq == 3);
        records.push(r);
    }
    plant(&e, &b, &seg1, 2, &records);
    imported(&mut b);
    assert_eq!(b.head(MAIN), 3 + N);
    let include: Vec<String> = (4..4 + N).map(|s| format!("fmain{s}")).collect();

    let before = fin_store::replays_for_test();
    let plan = b
        .review_plan_including(MAIN, "br1", Some(&include))
        .unwrap();
    let planned = fin_store::replays_for_test() - before;
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    assert!(
        planned <= 2 * N,
        "review planning replayed {planned} rows for {N} txs"
    );

    let before = fin_store::replays_for_test();
    b.merge(MergeReq {
        tx_id: "mg".into(),
        author: "test".into(),
        from: MAIN.into(),
        into: "br1".into(),
        skip_conflicting: false,
        include: Some(include),
        source_up_to: None,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    let merged = fin_store::replays_for_test() - before;
    assert!(
        merged <= 2 * N,
        "the merge replayed {merged} rows for {N} txs"
    );
    let ids = markers(&b.snapshot("br1").unwrap().1);
    assert!(
        ids.contains(&format!("m{}", 3 + N)) && !ids.contains(&"m3".to_string()),
        "{ids:?}"
    );
}

/// [`record`] one model version up whose intent starts with an op this reader does not know:
/// the marker add sits at op index 1.
fn record_unknown_first(seq: u64, parent: &str) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(&record(seq, parent, true, false)).unwrap();
    let novel = json!({ "op": "future.op", "target": "tl1" });
    for ptr in ["/intent/ops", "/resolved"] {
        let ops = v.pointer_mut(ptr).unwrap().as_array_mut().unwrap();
        ops.insert(0, novel.clone());
    }
    serde_json::to_vec(&v).unwrap()
}

fn diff_json(s: &Store, branch: &str, seq: u64) -> Value {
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

/// Blocker 4: the ops of a newer record keep their stored indices. With an unknown op at
/// index 0 and a marker add at 1, this Finisher's tolerant replay names the marker's change
/// op 1, as the newer writer's diff does: the import stores it so, and verify finds the
/// newer writer's own diff (an entry of the unknown op, the marker's at op 1) matching.
#[test]
fn a_newer_diff_keeps_the_op_indices_of_its_record() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    plant(&e, &b, &seg1, 2, &[record_unknown_first(2, &tip)]);
    imported(&mut b);
    let mine = diff_json(&b, MAIN, 2);
    let changes = mine["changes"].as_array().unwrap();
    assert!(!changes.is_empty(), "{mine}");
    assert!(changes.iter().all(|c| c["op"] == 1), "{mine}");

    let mut theirs = mine.clone();
    theirs["changes"].as_array_mut().unwrap().insert(
        0,
        json!({ "kind": "futureThing", "id": "f1", "change": "added", "op": 0 }),
    );
    Connection::open(b.db_path())
        .unwrap()
        .execute(
            "UPDATE txs SET diff = ?1 WHERE branch = ?2 AND seq = 2",
            params![theirs.to_string(), MAIN],
        )
        .unwrap();
    let report = b.verify();
    let diffs = report
        .checks
        .iter()
        .find(|c| c.name == "diffs_match")
        .unwrap();
    assert!(diffs.ok, "{:?}", diffs.details);
    assert_eq!(diffs.details["mismatchCount"], 0);
}

/// Blocker 3 (plan point 6): `tx.get`, the log and the op pages serve a newer record's stored
/// `intent` and diff as written, so an op and a key this Finisher does not know reach clients;
/// Rust callers still read the decoded tx. A record of this version serves its decoded value.
#[test]
fn read_surfaces_serve_a_newer_records_stored_json() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let newer = record(2, &tip, true, true);
    plant(&e, &b, &seg1, 2, std::slice::from_ref(&newer));
    imported(&mut b);
    let intent = serde_json::from_slice::<Value>(&newer).unwrap()["intent"].clone();
    assert_eq!(intent["ops"].as_array().unwrap().len(), 2);
    let diff = diff_json(&b, MAIN, 2);
    let served = |v: Value| {
        assert_eq!(v["rev"], 2);
        assert_eq!(v["tx"], intent, "the stored intent");
        assert_eq!(v["diff"], diff, "the stored diff");
    };

    let fin_store::TxStatus::Committed(c) = b.tx_status("fmain2").unwrap() else {
        panic!("not committed");
    };
    assert_eq!(c.tx.ops.len(), 1, "decoded: the known op");
    served(serde_json::to_value(&c).unwrap());
    let log = serde_json::to_value(b.log(MAIN, None, 10).unwrap()).unwrap();
    served(log["records"][1].clone());
    let (_, page) = b.ops_page_at(MAIN, 1, 5).unwrap();
    served(serde_json::to_value(&page).unwrap()[0].clone());
    let (_, since) = b.ops_since_at(MAIN, 1).unwrap();
    served(serde_json::to_value(&since).unwrap()[0].clone());

    // A record of this version: its decoded value, as before.
    let fin_store::TxStatus::Committed(c) = b.tx_status("t1").unwrap() else {
        panic!("not committed");
    };
    assert_eq!(serde_json::to_value(&c).unwrap(), log["records"][0]);
    assert_eq!(
        log["records"][0]["tx"],
        serde_json::to_value(&c.tx).unwrap()
    );
}

/// Plan point 6, the follow stream: an import's applied newer record (`ImportReport.applied`,
/// `StoreEvent::Applied`, the engine's `applied` event) serves its stored `intent` and diff as
/// written, as the read surfaces do; Rust callers read the decoded tx through it.
#[test]
fn the_follow_stream_serves_a_newer_records_stored_json() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let newer = record(2, &tip, true, true);
    plant(&e, &b, &seg1, 2, std::slice::from_ref(&newer));
    let r = b.import().unwrap();
    assert!(!r.newer && r.error.is_none(), "{r:?}");
    let intent = serde_json::from_slice::<Value>(&newer).unwrap()["intent"].clone();
    let diff = diff_json(&b, MAIN, 2);
    // The import applies `a`'s record 1 (this version's) and the planted newer record 2.
    let revs: Vec<Value> = (r.applied.iter())
        .map(|a| serde_json::to_value(a).unwrap()["rev"].clone())
        .collect();
    assert_eq!(revs, [json!(1), json!(2)]);
    let (known, newer) = (&r.applied[0], &r.applied[1]);
    assert_eq!(
        serde_json::to_value(known).unwrap()["tx"],
        serde_json::to_value(&known.tx).unwrap(),
        "a record of this version: its decoded value"
    );
    assert_eq!(newer.tx.ops.len(), 1, "decoded: the known op");
    let event =
        fin_store::EngineEvent::from_store(&fin_store::StoreEvent::Applied(newer.clone()), None);
    let event = serde_json::to_value(&event).unwrap();
    assert_eq!(event["type"], "applied");
    for v in [serde_json::to_value(newer).unwrap(), event["tx"].clone()] {
        assert_eq!(v["rev"], 2);
        assert_eq!(v["tx"], intent, "the stored intent");
        assert_eq!(v["diff"], diff, "the stored diff");
    }
}

/// Blocker 4, the decoded side: a decoded tx pairs its diff with the ops it decoded, so the
/// stored indices of a record whose unknown op comes first are renumbered on read. A copy
/// past such a partial tx reads its diff as a path step and is not `INVALID_FORMAT`; the
/// partial tx itself is still refused `NEWER_FORMAT`.
#[test]
fn a_copy_past_a_partial_tx_with_its_unknown_op_first_reads_its_diff() {
    let setup = |e: &Env| {
        let (_a, mut b, seg1, tip) = started(e);
        let made = branch_record(2, &tip, "br1", 1, &tip);
        let partial = record_unknown_first(3, &hash(&made));
        let understood = record(4, &hash(&partial), true, false);
        plant(e, &b, &seg1, 2, &[made, partial, understood]);
        imported(&mut b);
        b
    };
    let e = env();
    let mut b = setup(&e);
    let fin_store::TxStatus::Committed(c) = b.tx_status("fmain3").unwrap() else {
        panic!("not committed");
    };
    assert_eq!(c.tx.ops.len(), 1);
    assert!(c.diff.changes.iter().all(|ch| ch.op == 0), "{:?}", c.diff);
    let log = b.log(MAIN, None, 10).unwrap();
    assert!(log.records[2].diff.changes.iter().all(|ch| ch.op == 0));

    let only = ["fmain4".to_string()];
    let plan = b.review_plan_including(MAIN, "br1", Some(&only)).unwrap();
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    let all = b.review_plan(MAIN, "br1").unwrap_err();
    assert_update_needed(CoreError::from(all), 3);
    pick(&mut b, "fmain4", "br1").unwrap();
    assert_update_needed(pick(&mut b, "fmain3", "br1").unwrap_err(), 3);

    let e2 = env();
    let mut c = setup(&e2);
    assert_update_needed(merge(&mut c, "mg", None).unwrap_err(), 3);
    c.merge(MergeReq {
        tx_id: "mg2".into(),
        author: "test".into(),
        from: MAIN.into(),
        into: "br1".into(),
        skip_conflicting: false,
        include: Some(vec!["fmain4".into()]),
        source_up_to: None,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    assert!(markers(&c.snapshot("br1").unwrap().1).contains(&"m4".to_string()));
}
