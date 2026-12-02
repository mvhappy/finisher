//! A copy of an undo, redo or revert re-runs as an inverse at every hop (owner decision
//! 2026-11-18): the replay mode comes from the origin root's kind, so a second-hop merge or
//! pick of a copied inverse whose ops carry inverse-only fields (`item.slide`'s `sides`) is
//! not refused as a client edit.

use crate::common;

use common::memlog::MemLog;
use common::moves::slide;
use common::*;
use fin_core::history::LogView;
use fin_core::{Project, RecordKind};

/// `c1` [0,10), `c2` [10,20), `c3` [20,30) on `t1`, asset `a1` (100 s).
fn genesis() -> Project {
    with_clips(&[10, 10, 10])
}

/// `main`, with `br` and `x` forked from it before anything was written.
fn log() -> MemLog {
    let mut log = MemLog::new(genesis());
    log.fork("br", "main", 0);
    log.fork("x", "main", 0);
    log
}

/// The kind of the record `tx` and of its origin's record.
fn kinds(log: &MemLog, tx: &str) -> (RecordKind, RecordKind) {
    let r = log.find(tx).unwrap().unwrap();
    let o = r.record.origin.clone().unwrap();
    (r.record.kind, log.find(&o).unwrap().unwrap().record.kind)
}

/// The inverse `tx` holds carries `sides` (what a client may not send).
fn has_sides(log: &MemLog, tx: &str) -> bool {
    let r = log.find(tx).unwrap().unwrap();
    serde_json::to_value(&r.record.intent.ops).unwrap()[0]
        .get("sides")
        .is_some_and(|s| !s.is_null())
}

/// Merges `br` into `x`: both branches end where `main` is.
fn second_hop(log: &mut MemLog, want: &[&str]) {
    let plan = log
        .merge("br", "x", "alice", "mx", false)
        .unwrap_or_else(|e| panic!("second hop: {e:?}"));
    assert_eq!(plan.merged, want);
    assert_eq!(log.state("x"), log.state("main"));
    assert_eq!(log.state("x"), log.state("br"));
}

#[test]
fn merge_then_merge_of_an_undo_replays_as_an_undo() {
    let mut log = log();
    log.commit("main", "s1", "bob", vec![slide("c2", secs(1))]);
    log.undo("main", "bob", "u1").unwrap();
    assert!(has_sides(&log, "u1"));
    let plan = log.merge("main", "br", "alice", "mb", false).unwrap();
    assert_eq!(plan.merged, ["s1", "u1"]);
    assert_eq!(kinds(&log, "mb-2"), (RecordKind::Merge, RecordKind::Undo));
    assert!(has_sides(&log, "mb-2"));
    second_hop(&mut log, &["mb-1", "mb-2"]);
    assert_eq!(log.state("x"), genesis());
}

#[test]
fn merge_then_pick_of_an_undo_replays_as_an_undo() {
    let mut log = log();
    log.commit("main", "s1", "bob", vec![slide("c2", secs(1))]);
    log.undo("main", "bob", "u1").unwrap();
    log.merge("main", "br", "alice", "mb", false).unwrap();
    assert_eq!(kinds(&log, "mb-2"), (RecordKind::Merge, RecordKind::Undo));
    assert!(has_sides(&log, "mb-2"));
    log.pick("mb-1", "x", "alice", "q1").unwrap().unwrap();
    log.pick("mb-2", "x", "alice", "q2")
        .unwrap_or_else(|e| panic!("second hop: {e:?}"))
        .unwrap();
    assert_eq!(log.state("x"), genesis());
}

#[test]
fn pick_then_pick_of_an_undo_replays_as_an_undo() {
    let mut log = log();
    log.commit("main", "s1", "bob", vec![slide("c2", secs(1))]);
    log.undo("main", "bob", "u1").unwrap();
    log.pick("s1", "br", "alice", "p1").unwrap().unwrap();
    log.pick("u1", "br", "alice", "p2").unwrap().unwrap();
    assert!(has_sides(&log, "p2"));
    log.pick("p1", "x", "alice", "q1").unwrap().unwrap();
    log.pick("p2", "x", "alice", "q2")
        .unwrap_or_else(|e| panic!("second hop: {e:?}"))
        .unwrap();
    assert_eq!(log.state("x"), genesis());
}

#[test]
fn pick_then_merge_of_an_undo_replays_as_an_undo() {
    let mut log = log();
    log.commit("main", "s1", "bob", vec![slide("c2", secs(1))]);
    log.undo("main", "bob", "u1").unwrap();
    log.pick("s1", "br", "alice", "p1").unwrap().unwrap();
    log.pick("u1", "br", "alice", "p2").unwrap().unwrap();
    assert_eq!(
        kinds(&log, "p2"),
        (RecordKind::CherryPick, RecordKind::Undo)
    );
    assert!(has_sides(&log, "p2"));
    second_hop(&mut log, &["p1", "p2"]);
    assert_eq!(log.state("x"), genesis());
}

#[test]
fn merge_then_merge_of_a_redo_replays_as_a_redo() {
    let mut log = log();
    log.commit("main", "s1", "bob", vec![slide("c2", secs(1))]);
    log.undo("main", "bob", "u1").unwrap();
    log.redo("main", "bob", "r1").unwrap();
    assert!(has_sides(&log, "r1"));
    log.merge("main", "br", "alice", "mb", false).unwrap();
    assert_eq!(kinds(&log, "mb-3"), (RecordKind::Merge, RecordKind::Redo));
    assert!(has_sides(&log, "mb-3"));
    second_hop(&mut log, &["mb-1", "mb-2", "mb-3"]);
}

#[test]
fn merge_then_merge_of_a_revert_replays_as_a_revert() {
    let mut log = MemLog::new(genesis());
    log.fork("f", "main", 0);
    log.fork("br", "main", 0);
    log.fork("x", "main", 0);
    log.commit("f", "s1", "bob", vec![slide("c2", secs(1))]);
    log.merge("f", "main", "bob", "mf", false).unwrap();
    log.revert("mf", "main", "bob", "rv").unwrap().unwrap();
    assert!(has_sides(&log, "rv"));
    log.merge("main", "br", "alice", "mb", false).unwrap();
    assert_eq!(kinds(&log, "mb-2"), (RecordKind::Merge, RecordKind::Revert));
    assert!(has_sides(&log, "mb-2"));
    second_hop(&mut log, &["mb-1", "mb-2"]);
    assert_eq!(log.state("x"), genesis());
}
