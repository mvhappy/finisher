//! Export cuts a segment before a record that raises the chain's `minReaderVersion` (#59;
//! sub-project 4 spec §4.8 item 3): the records before it go out as their own lower-version
//! segment, so an older follower reads them and stops at the first file it cannot read. Each
//! version is cut for once: records after a raise that need no more stay in its segment, and a
//! chain already at a version is not cut for it again (no older reader gets that far).

mod integration_support;

use std::fs;

use fin_core::{SCHEMA_VERSION, Tx};
use fin_store::segment::{self, SegError};
use fin_store::{BranchCreate, CheckpointReq, DropReq, MAIN, Store};
use integration_support::diverge::{split, winner};
use integration_support::*;

fn checkpoint(s: &mut Store, id: &str) {
    s.checkpoint(CheckpointReq {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        name: id.into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
}

fn edits(s: &mut Store, prefix: &str, n: usize) {
    for i in 0..n {
        commit(
            s,
            &format!("{prefix}{i}"),
            vec![asset(&format!("/m/{prefix}{i}.mov"))],
        );
    }
}

/// `(versions, txIds)` of every segment on `main`, by first seq.
fn shape(dir: &std::path::Path) -> Vec<((u32, u32), Vec<String>)> {
    segments(dir)
        .iter()
        .map(|(_, _, seg)| {
            let ids = seg
                .records
                .iter()
                .map(|r| {
                    let v: serde_json::Value = serde_json::from_slice(r).unwrap();
                    v["txId"].as_str().unwrap().to_string()
                })
                .collect();
            (
                (seg.header.format_version, seg.header.min_reader_version),
                ids,
            )
        })
        .collect()
}

fn ids(prefix: &str, n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{prefix}{i}")).collect()
}

#[test]
fn export_cuts_before_the_first_raising_record() {
    let e = env();
    let mut a = e.create("a");
    edits(&mut a, "n", 3);
    checkpoint(&mut a, "k");
    edits(&mut a, "m", 2);
    e.flush(&mut a);
    let got = shape(&e.dir);
    let mut raised = vec!["k".to_string()];
    raised.extend(ids("m", 2));
    assert_eq!(got, [((1, 1), ids("n", 3)), ((2, 2), raised)]);

    // The chain holds: seqs follow on, the second names the first as its predecessor.
    let all = segments(&e.dir);
    let (first, second) = (&all[0].2, &all[1].2);
    assert_eq!((first.header.first_seq, first.header.last_seq), (1, 3));
    assert_eq!((second.header.first_seq, second.header.last_seq), (4, 6));
    assert_eq!(first.header.prev_segment_hash, None);
    assert_eq!(second.header.prev_segment_hash.as_ref(), Some(&first.hash));

    // A 4A reader (reader version 1) reads the edits and stops at the checkpoint's file.
    let v1 = segment::decode_with_reader(&fs::read(&all[0].0).unwrap(), 1).unwrap();
    assert_eq!(v1.records.len(), 3);
    assert_eq!(
        segment::decode_with_reader(&fs::read(&all[1].0).unwrap(), 1),
        Err(SegError::Newer { min_reader: 2 })
    );

    // A current follower applies every record.
    let mut f = e.open("f");
    f.import().unwrap();
    assert_eq!(f.head(MAIN), 6);
    assert_eq!(f.snapshot(MAIN).unwrap().1, a.snapshot(MAIN).unwrap().1);
}

#[test]
fn export_without_a_raise_is_one_segment() {
    let e = env();
    let mut a = e.create("a");
    edits(&mut a, "n", 4);
    assert_eq!(e.flush(&mut a), 1);
    assert_eq!(shape(&e.dir), [((1, 1), ids("n", 4))]);

    // Starting at a raise, the records after it (needing no more) stay in its segment.
    checkpoint(&mut a, "k");
    edits(&mut a, "m", 2);
    assert_eq!(e.flush(&mut a), 1);
    let mut raised = vec!["k".to_string()];
    raised.extend(ids("m", 2));
    assert_eq!(shape(&e.dir)[1], ((2, 2), raised));
}

#[test]
fn every_raise_in_a_batch_is_cut() {
    let e = env();
    let mut a = e.create("a");
    edits(&mut a, "n", 2);
    e.flush(&mut a);
    // One batch on `main`: edits, a `branch` record (format 2), an edit, a `drop` (format 3).
    edits(&mut a, "p", 2);
    let br = a
        .create_branch(BranchCreate {
            tx_id: "b".into(),
            author: "test".into(),
            name: Some("feature".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap()
        .branch
        .id;
    let head = a.head(&br);
    let a1 = tg(&a, "a1");
    a.commit(Tx {
        tx_id: "x".into(),
        author: "test".into(),
        branch: br.clone(),
        base_rev: head,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![insert(0, &a1)],
    })
    .unwrap();
    edits(&mut a, "q", 1);
    a.drop(DropReq {
        tx_id: "d".into(),
        author: "test".into(),
        into: MAIN.into(),
        from: br,
        drops: vec!["x".into()],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    edits(&mut a, "r", 2);
    e.flush(&mut a);
    let got = shape(&e.dir).split_off(1);
    let mut v2 = vec!["b".to_string()];
    v2.extend(ids("q", 1));
    let mut v3 = vec!["d".to_string()];
    v3.extend(ids("r", 2));
    assert_eq!(got, [((1, 1), ids("p", 2)), ((2, 2), v2), ((3, 3), v3)]);
}

#[test]
fn no_cut_once_the_chain_needs_that_version() {
    let e = env();
    let mut a = e.create("a");
    edits(&mut a, "n", 2);
    checkpoint(&mut a, "k1");
    e.flush(&mut a);
    assert_eq!(
        shape(&e.dir),
        [((1, 1), ids("n", 2)), ((2, 2), vec!["k1".to_string()])]
    );
    // An edit-only batch is format 1 again (its version follows its content)…
    edits(&mut a, "p", 1);
    assert_eq!(e.flush(&mut a), 1);
    assert_eq!(shape(&e.dir)[2], ((1, 1), ids("p", 1)));
    // …but a later checkpoint raises nothing: the chain already needs format 2, so an older
    // reader stopped at `k1`, and the batch is one segment.
    edits(&mut a, "q", 2);
    checkpoint(&mut a, "k2");
    edits(&mut a, "r", 1);
    assert_eq!(e.flush(&mut a), 1);
    let mut one = ids("q", 2);
    one.push("k2".into());
    one.extend(ids("r", 1));
    assert_eq!(shape(&e.dir)[3], ((2, 2), one));
    // Reopened (a cold cache), it cuts the same way.
    a.close().unwrap();
    let mut b = e.open("a");
    edits(&mut b, "s", 1);
    checkpoint(&mut b, "k3");
    e.flush(&mut b);
    let mut two = ids("s", 1);
    two.push("k3".into());
    assert_eq!(shape(&e.dir)[4], ((2, 2), two));
}

/// `(versions, txIds)` of every segment in `branch`'s directory, by first seq.
fn shape_of(dir: &std::path::Path, branch: &str) -> Vec<((u32, u32), Vec<String>)> {
    let d = dir.join(".finisher").join("segments").join(branch);
    let mut segs: Vec<segment::Segment> = fs::read_dir(d)
        .unwrap()
        .map(|f| segment::decode(&fs::read(f.unwrap().path()).unwrap()).unwrap())
        .collect();
    segs.sort_by_key(|s| s.header.first_seq);
    segs.iter()
        .map(|seg| {
            let ids = seg
                .records
                .iter()
                .map(|r| {
                    let v: serde_json::Value = serde_json::from_slice(r).unwrap();
                    v["txId"].as_str().unwrap().to_string()
                })
                .collect();
            let h = &seg.header;
            ((h.format_version, h.min_reader_version), ids)
        })
        .collect()
}

fn feature(s: &mut Store, id: &str, name: &str, from: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: id.into(),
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

fn edit_on(s: &mut Store, id: &str, branch: &str) {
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

#[test]
fn a_drop_on_a_branch_is_cut_at_the_branch_floor() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/a.mov")]);
    let br1 = feature(&mut a, "b1", "feature", MAIN);
    edit_on(&mut a, "x1", &br1);
    let br2 = feature(&mut a, "b2", "child", &br1);
    edit_on(&mut a, "y1", &br2);
    e.flush(&mut a);
    // One batch on br1 (format 2 so far): an edit, a drop (format 3), an edit.
    edit_on(&mut a, "x2", &br1);
    a.drop(DropReq {
        tx_id: "d".into(),
        author: "test".into(),
        into: br1.clone(),
        from: br2,
        drops: vec!["y1".into()],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    edit_on(&mut a, "x3", &br1);
    e.flush(&mut a);
    let got = shape_of(&e.dir, &br1);
    let (before, batch) = got.split_at(got.len() - 2);
    assert!(before.iter().all(|s| s.0 == (2, 2)), "{before:?}");
    assert_eq!(
        batch,
        [
            ((2, 2), vec!["x2".to_string()]),
            ((3, 3), vec!["d".to_string(), "x3".to_string()])
        ]
    );
}

/// The cached chain need is dropped once the record it was taken at is gone: A's exported
/// checkpoint loses to B's edit at its seq, and A's next checkpoint raises the chain again.
#[test]
fn a_rewound_chain_is_read_again() {
    let e = env();
    let mut s = split(
        &e,
        |_| {},
        |a| {
            checkpoint(a, "k1");
            e.flush(a);
            // Exported after the checkpoint: the cache now holds format 2 at `k1`.
            commit(a, "x1", vec![asset("/m/x1.mov")]);
        },
        winner,
    );
    s.a.set_test_lease(1, false);
    e.poll(&mut s.a);
    assert_eq!(
        s.a.quarantined_for_test().len(),
        2,
        "A's k1 and x1 are set aside"
    );
    assert_eq!(s.a.head(MAIN), 2, "t0 and B's u1");
    s.a.set_test_lease(3, true);
    edits(&mut s.a, "p", 1);
    checkpoint(&mut s.a, "k2");
    e.flush(&mut s.a);
    let at3: Vec<((u32, u32), Vec<String>)> = segments(&e.dir)
        .iter()
        .filter(|(_, _, seg)| seg.header.epoch == 3)
        .map(|(_, _, seg)| {
            let ids = seg
                .records
                .iter()
                .map(|r| {
                    let v: serde_json::Value = serde_json::from_slice(r).unwrap();
                    v["txId"].as_str().unwrap().to_string()
                })
                .collect();
            (
                (seg.header.format_version, seg.header.min_reader_version),
                ids,
            )
        })
        .collect();
    assert_eq!(
        at3,
        [((1, 1), ids("p", 1)), ((2, 2), vec!["k2".to_string()])]
    );
}
