//! Format 3 (sub-project 5 spec §8.3; plan 5E Decision 4, Review Focus 3): in a folder written
//! before U2 stage 2, a segment holding a `drop` record is format 3 / min reader 3 and every
//! other keeps its version, so a 4C reader meets `NEWER_FORMAT` only where a `drop` is (decoded
//! here from planted bytes: this code writes every file 4/4, `format_v4.rs`); database
//! migration 0004 adds the `drops` index; and a project the 4C store wrote opens, migrates and
//! rebuilds to identical state.

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{Link, Record, SCHEMA_VERSION, Tx, encode_record};
use fin_store::segment::{self, SegError};
use fin_store::{DB_VERSION, DropReq, MAIN, OpenOptions, Store};
use integration_support::diverge::all_segments;
use integration_support::*;
use rusqlite::{Connection, OpenFlags};

fn read_only(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .ok()
}

fn versions(s: &segment::Segment) -> (u32, u32) {
    (s.header.format_version, s.header.min_reader_version)
}

fn drop_req(id: &str, from: &str, into: &str, origin: &str) -> DropReq {
    DropReq {
        tx_id: id.into(),
        author: "test".into(),
        into: into.into(),
        from: from.into(),
        drops: vec![origin.into()],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: None,
    }
}

/// `(branch dir, versions)` of every segment file, in file order.
fn all_versions(dir: &Path) -> Vec<(String, (u32, u32))> {
    all_segments(dir)
        .iter()
        .map(|p| {
            let seg = segment::decode(&fs::read(p).unwrap()).unwrap();
            (seg.header.branch.clone(), versions(&seg))
        })
        .collect()
}

/// An old folder's segment holding a `drop` record is format 3 / min reader 3, on `main` and on
/// a branch, and decodes as such. U2 stage 2 re-bless: this code writes every file 4/4, drops
/// included (`format_v4.rs`), so this is decode-only over planted bytes.
#[test]
fn segment_with_drop_decodes_at_v3() {
    assert_eq!(segment::DROP_VERSION, 3, "kept for decoding old folders");
    let edit = encode_record(&record("e", 1, Link::Edit));
    let dropped = encode_record(&record(
        "d",
        2,
        Link::new_drop("br1", vec!["e1".into()], vec![]).unwrap(),
    ));
    let lines = [edit.as_slice(), &dropped];
    let mut on_main = header((3, 3));
    on_main.last_seq = 2;
    let mut on_branch = on_main.clone();
    on_branch.branch = "br2".into();
    on_branch.branch_record = Some(format!("blake3:{}", "1".repeat(64)));
    for h in [on_main, on_branch] {
        let (bytes, hash) = segment::encode(&h, &lines);
        let seg = segment::decode(&bytes).unwrap();
        assert_eq!((versions(&seg), seg.hash), ((3, 3), hash), "{}", h.branch);
        assert_eq!(seg.records, [edit.clone(), dropped.clone()]);
    }
}

/// In an old folder only the files holding a `drop` were format 3; the others kept their 4C
/// versions (1 on `main` with edits alone, 2 with a 4B kind or on a branch), and a pack was the
/// highest of what it held. Every one of them decodes at its label. U2 stage 2 re-bless:
/// decode-only over planted bytes (what is written now is `format_v4.rs`'s).
#[test]
fn segment_without_drop_decodes_at_its_version() {
    let edit = encode_record(&record("e", 1, Link::Edit));
    let cut = encode_record(&record(
        "k",
        1,
        Link::Checkpoint {
            name: "cut".into(),
            recovers: None,
        },
    ));
    let dropped = encode_record(&record(
        "d",
        1,
        Link::new_drop("br1", vec!["e1".into()], vec![]).unwrap(),
    ));
    let mut branch = header((2, 2));
    branch.branch = "br1".into();
    branch.branch_record = Some(format!("blake3:{}", "1".repeat(64)));
    let files = [
        (header((1, 1)), vec![edit.as_slice()]),
        (header((2, 2)), vec![cut.as_slice()]),
        (branch, vec![edit.as_slice()]),
        (header((3, 3)), vec![dropped.as_slice()]),
    ];
    for (h, lines) in &files {
        let (bytes, _) = segment::encode(h, lines);
        let seg = segment::decode(&bytes).unwrap();
        assert_eq!(
            versions(&seg),
            (h.format_version, h.min_reader_version),
            "{}",
            h.branch
        );
    }
    // A pack labelled 3 holding an edit, a 4B kind and a drop.
    let mut pack = header((3, 3));
    pack.last_seq = 3;
    pack.pack = true;
    pack.replaces = vec![segment::Replaced {
        hash: format!("blake3:{}", "01".repeat(32)),
        last_tx_hash: format!("blake3:{}", "02".repeat(32)),
    }];
    let (bytes, _) = segment::encode(&pack, &[&edit, &cut, &dropped]);
    assert_eq!(versions(&segment::decode(&bytes).unwrap()), (3, 3));
}

/// A record of kind `link` at `seq` on `main`, with no ops.
fn record(tx_id: &str, seq: u64, link: Link) -> Record {
    let intent = Tx {
        tx_id: tx_id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev: seq - 1,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![],
    };
    let mut r = Record::new_edit(
        tx_id.into(),
        seq,
        SCHEMA_VERSION,
        None,
        "test".into(),
        1_800_000_000_000,
        intent,
        vec![],
        vec![],
        Default::default(),
    );
    r.set_link(link);
    r
}

fn header(version: (u32, u32)) -> segment::Header {
    segment::Header {
        format_version: version.0,
        min_reader_version: version.1,
        project_id: "01jbz8k3x4y5z6a7b8c9d0e1f2".into(),
        branch: MAIN.into(),
        writer_id: "01JBZ8K3X4Y5Z6A7B8C9D0E1F3".into(),
        epoch: 1,
        first_seq: 1,
        last_seq: 1,
        prev_segment_hash: None,
        op_schema_versions: [2, 2],
        created_at: 1,
        genesis_hash: format!("blake3:{}", "0".repeat(64)),
        branch_record: None,
        pack: false,
        replaces: vec![],
    }
}

#[test]
fn v2_reader_gets_newer_format() {
    let drop = encode_record(&record(
        "d1",
        1,
        Link::new_drop("br1", vec!["e1".into()], vec![]).unwrap(),
    ));
    let lines = [drop.as_slice()];
    // An old folder's drop file (this code writes 4/4, `format_v4.rs`).
    let (bytes, hash) = segment::encode(&header((3, 3)), &lines);
    assert_eq!(segment::decode(&bytes).unwrap().hash, hash);
    // The 4C reader (version 2) and the 4A one: newer, never misread.
    for reader in [2, 1] {
        assert_eq!(
            segment::decode_with_reader(&bytes, reader),
            Err(SegError::Newer { min_reader: 3 })
        );
    }
    // A format 2 file stays readable by a 4C reader.
    let edit = encode_record(&record("e1", 1, Link::Edit));
    let (v2, _) = segment::encode(&header((2, 2)), &[&edit]);
    assert!(segment::decode_with_reader(&v2, 2).is_ok());
    // Above our reader version is newer for us too.
    let newer = segment::READER_VERSION + 1;
    let (bytes, _) = segment::encode(&header((newer, newer)), &[&drop]);
    assert_eq!(
        segment::decode(&bytes),
        Err(SegError::Newer { min_reader: newer })
    );
}

#[test]
fn drop_in_older_format_is_corrupt() {
    // A drop needs format 3: a segment labelled 1 or 2 that holds one is damaged (a 4C reader
    // would otherwise read it as if the drop were not there), on main and on a branch.
    let drop = encode_record(&record(
        "d1",
        1,
        Link::new_drop("br1", vec!["e1".into()], vec![]).unwrap(),
    ));
    let lines = [drop.as_slice()];
    for version in [(1, 1), (2, 2)] {
        let (bytes, _) = segment::encode(&header(version), &lines);
        assert!(
            matches!(segment::decode(&bytes), Err(SegError::Corrupt(ref w)) if w.contains("drop")),
            "{version:?}: {:?}",
            segment::decode(&bytes)
        );
    }
    let mut branch = header((2, 2));
    branch.branch = "br2".into();
    branch.branch_record = Some(format!("blake3:{}", "1".repeat(64)));
    let (bytes, _) = segment::encode(&branch, &lines);
    assert!(matches!(
        segment::decode(&bytes),
        Err(SegError::Corrupt(ref w)) if w.contains("drop")
    ));
}

fn expected_4c() -> serde_json::Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/4c/expected.json");
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}

fn assert_matches_4c(store: &Store, expected: &serde_json::Value, what: &str) {
    for (branch, want) in expected["branches"].as_object().unwrap() {
        let (rev, project) = store.snapshot(branch).unwrap();
        assert_eq!(rev, want["rev"].as_u64().unwrap(), "{what}: {branch} rev");
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            // The fixture stays as written; this Finisher reads it upcast (spec §5.12.2).
            serde_json::to_value(fin_core::upcast_snapshot(want["project"].clone()).unwrap())
                .unwrap(),
            "{what}: {branch} project"
        );
        let stacks = store
            .undo_stacks(branch, &fin_core::history::stack_key("fixture"))
            .unwrap();
        assert_eq!(
            serde_json::to_value(&stacks).unwrap(),
            expected["stacks"][branch],
            "{what}: {branch} stacks"
        );
    }
    assert_eq!(
        serde_json::to_value(store.branches(true).unwrap()).unwrap(),
        expected["views"],
        "{what}: branches"
    );
    let v = store.verify();
    assert!(v.ok, "{what}: {v:#?}");
}

fn bytes_of(files: &[PathBuf]) -> Vec<Vec<u8>> {
    files.iter().map(|p| fs::read(p).unwrap()).collect()
}

#[test]
fn fixture_4c_opens_identically() {
    let e = env();
    let (data, folder) = fixture_4c(&e.root);
    let expected = expected_4c();
    let id = expected["branches"]["main"]["project"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let db = fin_store::db_path(&data, &id);
    let v: i64 = read_only(&db)
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 3, "the fixture is a 4C database");
    let files = all_segments(&folder);
    let before = bytes_of(&files);
    assert_eq!(
        all_versions(&folder),
        [("br1".to_string(), (2, 2)), (MAIN.to_string(), (2, 2))]
    );

    let opts = OpenOptions {
        relocate: true,
        ..e.opts()
    };
    let file = fs::read(folder.join("finisher.project.json")).unwrap();
    let mut store = Store::open_with(&data, &folder, opts).unwrap();
    // An old layout (spec §4.9.5): read-only, its project file never rewritten.
    assert_eq!(
        store.read_only(),
        Some(fin_store::ReadOnlyReason::OldLayout)
    );
    assert_matches_4c(&store, &expected, "migrated");
    let conn = read_only(store.db_path());
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!((v, DB_VERSION), (18, 18));
    assert_eq!(meta(&conn, "formatVersion").as_deref(), Some("18"));
    assert_eq!(meta(&conn, "minReaderVersion").as_deref(), Some("18"));
    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM drops", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0);
    drop(conn);
    assert_eq!(bytes_of(&files), before, "no segment rewritten");

    // A manual rebuild is refused (U2 stage 1: an old layout's folder may not hold its
    // history, so `Store::rebuild` refuses every `OLD_LAYOUT` project); nothing changed.
    let err = fin_core::CoreError::from(store.rebuild().unwrap_err());
    assert_eq!(err.details["reason"], "OLD_LAYOUT", "{err:?}");
    assert_matches_4c(&store, &expected, "after the refused rebuild");
    assert_eq!(bytes_of(&files), before);

    // It takes no drop (U2 stage 1 re-bless: an old layout is never written; drops on a
    // current project are `format_v4.rs`'s), and nothing is exported.
    store.set_test_lease(2, true);
    let err = fin_core::CoreError::from(
        store
            .drop(drop_req("dz", "br1", MAIN, "01JC0000000000000000000013"))
            .unwrap_err(),
    );
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "OLD_LAYOUT");
    e.flush(&mut store);
    assert_eq!(bytes_of(&files), before);
    assert_eq!(all_segments(&folder).len(), files.len(), "no segment added");
    assert_eq!(
        fs::read(folder.join("finisher.project.json")).unwrap(),
        file
    );
    let v = store.verify();
    assert!(v.ok, "{v:#?}");
}
