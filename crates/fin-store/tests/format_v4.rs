//! Format 4 (U2 stage 2, owner decision C; sub-project 4 spec §4.9.2): one format. Every
//! segment and pack this code writes is 4/4, `main` included, whatever its records hold (the
//! version no longer follows content; old folders' formats 1 to 3 are decoded only, in
//! `format_v2.rs` and `format_v3.rs`). A reader at 3 meets a 4/4 file as `NEWER_FORMAT`, and a
//! format 4 record in a file labelled below 4 is damage, as a `drop` below 3 is.

use crate::integration_support;

use std::fs;

use fin_core::{Link, LogPos, Record, SCHEMA_VERSION, Tx, encode_record};
use fin_store::segment::{self, SegError};
use fin_store::{BranchCreate, BranchSet, CheckpointReq, DropReq, MAIN, Store};
use integration_support::diverge::all_segments;
use integration_support::*;

fn versions(s: &segment::Segment) -> (u32, u32) {
    (s.header.format_version, s.header.min_reader_version)
}

fn feature(s: &mut Store, key: &str, name: &str, from: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: key.into(),
        author: "test".into(),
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

fn on(s: &mut Store, id: &str, branch: &str) {
    let base = s.head(branch);
    let a1 = tg(s, "a1");
    s.commit(Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: base,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![insert(0, &a1)],
    })
    .unwrap();
}

/// Every segment file of the folder, decoded.
fn decoded(dir: &std::path::Path) -> Vec<segment::Segment> {
    all_segments(dir)
        .iter()
        .map(|p| segment::decode(&fs::read(p).unwrap()).unwrap())
        .collect()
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

/// A one-record header labelled `version`, on `branch` (naming a branch record off `main`).
fn header(version: (u32, u32), branch: &str) -> segment::Header {
    segment::Header {
        format_version: version.0,
        min_reader_version: version.1,
        project_id: "01jbz8k3x4y5z6a7b8c9d0e1f2".into(),
        branch: branch.into(),
        writer_id: "01JBZ8K3X4Y5Z6A7B8C9D0E1F3".into(),
        epoch: 1,
        first_seq: 1,
        last_seq: 1,
        prev_segment_hash: None,
        op_schema_versions: [2, 2],
        created_at: 1,
        genesis_hash: format!("blake3:{}", "0".repeat(64)),
        branch_record: (branch != MAIN).then(|| format!("blake3:{}", "1".repeat(64))),
        pack: false,
        replaces: vec![],
    }
}

/// A `branch` record of the format 4 shape (`parent` and `appender` set) or the old one.
fn branch_link(new_shape: bool) -> Link {
    Link::Branch {
        branch_id: "br1".into(),
        name: "alt".into(),
        fork_seq: 0,
        fork_hash: None,
        epoch: 1,
        recovers: None,
        parent: new_shape.then(|| MAIN.to_string()),
        appender: new_shape.then(|| "ab".repeat(32)),
    }
}

/// A `merge` record with `sourceAt` (format 4) or without (the old shape).
fn merge_link(new_shape: bool) -> Link {
    Link::Merge {
        merge_id: "m".into(),
        from: "br1".into(),
        origin: "e1".into(),
        source_at: new_shape.then(|| LogPos {
            seq: 2,
            hash: format!("blake3:{}", "2".repeat(64)),
        }),
    }
}

#[test]
fn every_segment_and_pack_written_is_v4() {
    assert_eq!(
        (
            segment::FORMAT_VERSION,
            segment::MIN_READER_VERSION,
            segment::DROP_VERSION,
            segment::READER_VERSION
        ),
        (4, 4, 3, 5),
        "DROP_VERSION stays for decoding old folders only; 5 reads a present mark's file (#639)"
    );
    let e = env();
    let mut a = e.create("a");
    // Edits alone on main (an old folder's format 1).
    commit(&mut a, "t0", vec![asset("/m/a.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    let first = &segments(&e.dir)[0];
    assert!(
        String::from_utf8(fs::read(&first.0).unwrap())
            .unwrap()
            .starts_with(
                "{\"magic\":\"finisher-segment\",\"formatVersion\":4,\"minReaderVersion\":4,"
            )
    );
    // A branch, an edit and a rename on it (format 2 before), a checkpoint on main, then a
    // drop on main (format 3 before), and an edit-only main segment after it.
    let br1 = feature(&mut a, "b1", "feature", MAIN);
    on(&mut a, "e1", &br1);
    a.set_branch(BranchSet {
        tx_id: "s1".into(),
        author: "test".into(),
        branch: br1.clone(),
        name: Some("renamed".into()),
        archived: None,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .unwrap();
    a.checkpoint(CheckpointReq {
        tx_id: "k1".into(),
        author: "test".into(),
        branch: MAIN.into(),
        name: "cut".into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    e.flush(&mut a);
    a.drop(DropReq {
        tx_id: "d1".into(),
        author: "test".into(),
        into: MAIN.into(),
        from: br1.clone(),
        drops: vec!["e1".into()],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    e.flush(&mut a);
    on(&mut a, "m1", MAIN);
    e.flush(&mut a);
    let segs = decoded(&e.dir);
    let kinds: Vec<String> = segs
        .iter()
        .flat_map(|s| &s.records)
        .map(|r| {
            let v: serde_json::Value = serde_json::from_slice(r).unwrap();
            v["kind"].as_str().unwrap().to_string()
        })
        .collect();
    for kind in ["edit", "branch", "branchSet", "checkpoint", "drop"] {
        assert!(kinds.iter().any(|k| k == kind), "{kind} in {kinds:?}");
    }
    for s in &segs {
        assert_eq!(
            versions(s),
            (4, 4),
            "{} {}",
            s.header.branch,
            s.header.first_seq
        );
        let lines: Vec<&[u8]> = s.records.iter().map(Vec::as_slice).collect();
        assert_eq!(segment::version_for(&lines), (4, 4));
        assert_eq!(
            segment::version_for_branch(&s.header.branch, &lines),
            (4, 4)
        );
    }
    assert!(segs.iter().any(|s| s.header.branch == br1));
    assert!(segs.iter().filter(|s| s.header.branch == MAIN).count() >= 3);
    // A pack is 4/4 too, whatever it holds.
    let r = a.compact(true).unwrap();
    assert!(r.packs_written >= 1, "{r:?}");
    let packs: Vec<(u32, u32)> = decoded(&e.dir)
        .iter()
        .filter(|s| s.header.pack)
        .map(versions)
        .collect();
    assert!(!packs.is_empty());
    assert!(packs.iter().all(|v| *v == (4, 4)), "{packs:?}");
}

#[test]
fn v4_file_is_newer_for_a_v3_reader() {
    // A file this code wrote: a 4C/5E reader (version 3) and older ones meet it as newer.
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/a.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    let bytes = fs::read(&segments(&e.dir)[0].0).unwrap();
    assert!(segment::decode_with_reader(&bytes, segment::READER_VERSION).is_ok());
    for reader in [3, 2, 1] {
        assert_eq!(
            segment::decode_with_reader(&bytes, reader),
            Err(SegError::Newer { min_reader: 4 }),
            "reader {reader}"
        );
    }
    // The same for planted format 4 records of every new shape.
    for (branch, link) in [(MAIN, merge_link(true)), ("br1", branch_link(true))] {
        let line = encode_record(&record("x", 1, link));
        let (bytes, hash) = segment::encode(&header((4, 4), branch), &[&line]);
        assert_eq!(segment::decode(&bytes).unwrap().hash, hash);
        assert_eq!(
            segment::decode_with_reader(&bytes, 3),
            Err(SegError::Newer { min_reader: 4 })
        );
    }
}

#[test]
fn format_4_record_in_an_older_file_is_corrupt() {
    // A format 4 field in a file labelled 1 to 3 is damage: an older reader would read the
    // record without it (as a `drop` below 3 is, `format_v3.rs`).
    for (branch, link) in [(MAIN, merge_link(true)), ("br1", branch_link(true))] {
        let line = encode_record(&record("x", 1, link));
        for version in [(2, 2), (3, 3)] {
            let (bytes, _) = segment::encode(&header(version, branch), &[&line]);
            assert!(
                matches!(
                    segment::decode(&bytes),
                    Err(SegError::Corrupt(ref w)) if w.contains("format 4 fields")
                ),
                "{branch} {version:?}: {:?}",
                segment::decode(&bytes)
            );
        }
    }
    // The old shapes decode below 4…
    for (branch, link) in [(MAIN, merge_link(false)), ("br1", branch_link(false))] {
        let line = encode_record(&record("x", 1, link));
        let (bytes, _) = segment::encode(&header((2, 2), branch), &[&line]);
        assert!(segment::decode(&bytes).is_ok(), "{branch}");
        // …but a format 4 segment's records are format 4: an old shape there is damage…
        let (bytes, _) = segment::encode(&header((4, 4), branch), &[&line]);
        assert!(
            matches!(segment::decode(&bytes), Err(SegError::Corrupt(_))),
            "{branch}: {:?}",
            segment::decode(&bytes)
        );
        // …except in a pack, which carries a compacted old folder's records verbatim.
        let mut pack = header((4, 4), branch);
        pack.pack = true;
        pack.replaces = vec![segment::Replaced {
            hash: format!("blake3:{}", "01".repeat(32)),
            last_tx_hash: format!("blake3:{}", "02".repeat(32)),
        }];
        let (bytes, _) = segment::encode(&pack, &[&line]);
        assert!(segment::decode(&bytes).is_ok(), "{branch} pack");
    }
}
