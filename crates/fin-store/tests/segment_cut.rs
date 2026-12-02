//! Export cuts a segment before a record that raises the chain's `minReaderVersion` (#59;
//! sub-project 4 spec §4.8 item 3), so a segment's label is never below what a record in it
//! needs and an older follower reads the records before a raise. Under one format (U2 stage 2,
//! spec 4 §4.9.2, decision C) every record needs format 4 and every segment is labelled 4/4,
//! so the label always covers its records, export's chain need equals it, and nothing is cut:
//! a batch of any kinds, on any branch, is one segment, and compaction packs across what used
//! to be a raise. These are #59's cases re-blessed to that.

use crate::integration_support;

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

fn versions(s: &segment::Segment) -> (u32, u32) {
    (s.header.format_version, s.header.min_reader_version)
}

fn ids(prefix: &str, n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{prefix}{i}")).collect()
}

#[test]
fn a_checkpoint_after_edits_stays_in_their_segment() {
    let e = env();
    let mut a = e.create("a");
    edits(&mut a, "n", 3);
    checkpoint(&mut a, "k");
    edits(&mut a, "m", 2);
    assert_eq!(e.flush(&mut a), 1);
    let mut all_ids = ids("n", 3);
    all_ids.push("k".into());
    all_ids.extend(ids("m", 2));
    assert_eq!(shape(&e.dir), [((4, 4), all_ids)]);

    // A reader before format 4 meets the file as newer; a current follower applies it all.
    let all = segments(&e.dir);
    assert_eq!(
        segment::decode_with_reader(&fs::read(&all[0].0).unwrap(), 3),
        Err(SegError::Newer { min_reader: 4 })
    );
    let mut f = e.open("f");
    f.import().unwrap();
    assert_eq!(f.head(MAIN), 6);
    assert_eq!(f.snapshot(MAIN).unwrap().1, a.snapshot(MAIN).unwrap().1);
}

#[test]
fn every_flush_is_one_format_4_segment_after_a_reopen_too() {
    let e = env();
    let mut a = e.create("a");
    edits(&mut a, "n", 2);
    assert_eq!(e.flush(&mut a), 1);
    checkpoint(&mut a, "k1");
    edits(&mut a, "p", 1);
    assert_eq!(e.flush(&mut a), 1);
    // Reopened (a cold chain-need cache), it is the same.
    a.close().unwrap();
    let mut b = e.open("a");
    edits(&mut b, "s", 1);
    checkpoint(&mut b, "k2");
    assert_eq!(e.flush(&mut b), 1);
    let got = shape(&e.dir);
    assert!(got.iter().all(|s| s.0 == (4, 4)), "{got:?}");
    let mut second = vec!["k1".to_string()];
    second.extend(ids("p", 1));
    let mut third = ids("s", 1);
    third.push("k2".into());
    assert_eq!(
        got.into_iter().map(|s| s.1).collect::<Vec<_>>(),
        [ids("n", 2), second, third]
    );
}

#[test]
fn a_batch_of_every_kind_on_main_is_one_segment() {
    let e = env();
    let mut a = e.create("a");
    edits(&mut a, "n", 2);
    e.flush(&mut a);
    // One batch on `main`: edits, a branch (its `branch` record is on the child's log), an
    // edit, a `drop` (what was format 3), edits.
    edits(&mut a, "p", 2);
    let br = feature(&mut a, "b", "feature", MAIN);
    edit_on(&mut a, "x", &br);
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
    let mut batch = ids("p", 2);
    batch.extend(ids("q", 1));
    batch.push("d".into());
    batch.extend(ids("r", 2));
    assert_eq!(shape(&e.dir).split_off(1), [((4, 4), batch)]);
}

/// Every pack's versions, by first seq, after one segment per step: `e` an edit, `k` a
/// checkpoint; `|` compacts.
fn pack_versions(steps: &str) -> Vec<(u32, u32)> {
    let e = env();
    let mut a = e.create("a");
    a.set_compaction_grace_for_test(std::time::Duration::ZERO);
    let mut written = 0;
    for (i, step) in format!("{steps}|").chars().enumerate() {
        match step {
            '|' => {
                // Phase 1, then (no grace) phase 2, which a next phase 1 waits for.
                for _ in 0..2 {
                    written += a.compact(true).unwrap().packs_written as usize;
                }
            }
            'k' => checkpoint(&mut a, &format!("k{i}")),
            _ => edits(&mut a, &format!("t{i}_"), 1),
        }
        if step != '|' {
            assert_eq!(e.flush(&mut a), 1);
        }
    }
    let packs: Vec<(u32, u32)> = segments(&e.dir)
        .iter()
        .filter(|s| s.2.header.pack)
        .map(|s| versions(&s.2))
        .collect();
    assert_eq!(written, packs.len());
    packs
}

/// #59's pack cases: with one format no segment raises the chain, so a run never stops
/// before a checkpoint and nothing is stranded before or after a pack.
#[test]
fn compaction_packs_across_what_was_a_raise() {
    assert_eq!(pack_versions("ee"), [(4, 4)]);
    assert_eq!(pack_versions("eek"), [(4, 4)]);
    assert_eq!(pack_versions("ekeek"), [(4, 4)]);
    assert_eq!(pack_versions("ekee|ek"), [(4, 4), (4, 4)]);
    assert_eq!(pack_versions("ee|ek"), [(4, 4), (4, 4)]);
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
fn a_drop_on_a_branch_stays_in_its_batch() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/a.mov")]);
    let br1 = feature(&mut a, "b1", "feature", MAIN);
    edit_on(&mut a, "x1", &br1);
    let br2 = feature(&mut a, "b2", "child", &br1);
    edit_on(&mut a, "y1", &br2);
    e.flush(&mut a);
    // One batch on br1: an edit, a drop (what was format 3), an edit.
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
    assert!(got.iter().all(|s| s.0 == (4, 4)), "{got:?}");
    assert_eq!(
        got.last().unwrap().1,
        ["x2".to_string(), "d".to_string(), "x3".to_string()]
    );
}

/// The cached chain need is dropped once the record it was taken at is gone: A's exported
/// checkpoint loses to B's edit at its seq. Under one format the re-read need is 4 again, so
/// A's next edit and checkpoint are one segment.
#[test]
fn a_rewound_chain_is_read_again() {
    let e = env();
    let mut s = split(
        &e,
        |_| {},
        |a| {
            checkpoint(a, "k1");
            e.flush(a);
            // Exported after the checkpoint: the cache now holds the need at `k1`.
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
    let mut one = ids("p", 1);
    one.push("k2".into());
    assert_eq!(at3, [((4, 4), one)]);
}
