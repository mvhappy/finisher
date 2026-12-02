//! The merge's `present` mark (#639, owner decision 2026-11-26): what a merge leaves out as
//! already present (the target's own records hold its file facts) and the undos excluded
//! because of it are written as a mark, which counts as the merge. The merged state, which
//! reads records only, then sees nothing left; later merges read the marked records as present.
//! A branch stuck before the mark existed recovers on its next merge.

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::history::{LogView, left_to_merge};
use fin_core::{Asset, AssetHash, AssetLocation, AssetUpdate, Link, Op, Project, RecordKind};

/// The only asset of `p`.
fn the_asset(p: &Project) -> Asset {
    assert_eq!(p.assets.len(), 1);
    p.assets.values().next().unwrap().clone()
}

fn hash(a: &Asset, c: char) -> Op {
    AssetHash {
        id: a.id.clone(),
        fingerprint: a.fingerprint.clone(),
        content_hash: Some(blake3(c)),
    }
    .into()
}

fn relink(base: &Asset, path: &str, c: char) -> Op {
    AssetUpdate {
        id: base.id.clone(),
        kind: base.kind,
        location: AssetLocation::project(path),
        fingerprint: fp(c),
        content_hash: None,
        duration: base.duration,
        video: base.video.clone(),
        audio: base.audio.clone(),
        image: None,
        lottie: None,
        font: None,
        lut: None,
        pins: Default::default(),
    }
    .into()
}

/// The server hashed the same file on `main` and on `br`.
fn hashed_on_both() -> MemLog {
    let genesis = with_clips(&[4]);
    let a = the_asset(&genesis);
    let mut log = MemLog::new(genesis);
    log.fork("br", "main", 0);
    log.commit("main", "h-main", "system:media", vec![hash(&a, 'b')]);
    log.commit("br", "h-br", "system:media", vec![hash(&a, 'b')]);
    log
}

fn left(log: &MemLog, b: &str, into: &str) -> Vec<String> {
    left_to_merge(log, b, into).unwrap()
}

/// The `present` record at the head of `b`: `(txId, mergeId, from, present)`.
fn head_mark(log: &MemLog, b: &str) -> (String, String, String, Vec<String>) {
    let seq = log.head_seq(b);
    let rec = log.records(b, seq - 1, seq).unwrap().remove(0);
    let Link::Present {
        merge_id,
        from,
        present,
        ..
    } = rec.record.link().unwrap()
    else {
        panic!("not a present mark: {:?}", rec.record.kind);
    };
    (rec.record.tx_id, merge_id, from, present)
}

/// A merge that copies nothing but leaves a record out as present writes the mark (one
/// record, no ops, the state as it was), and the source then has nothing left to merge.
#[test]
fn a_present_only_merge_writes_a_mark_and_leaves_nothing() {
    let mut log = hashed_on_both();
    assert_eq!(left(&log, "br", "main"), ["h-br"], "stuck before the merge");
    let (seq, state) = (log.head_seq("main"), log.state("main"));
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    assert!(plan.planned.is_empty(), "{plan:?}");
    assert_eq!(
        (plan.present.clone(), plan.marked.clone()),
        (vec!["h-br".to_string()], vec!["h-br".to_string()])
    );
    assert_eq!(log.head_seq("main"), seq + 1);
    assert_eq!(log.state("main"), state);
    assert_eq!(
        head_mark(&log, "main"),
        ("m1-1".into(), "m1".into(), "br".into(), vec!["h-br".into()])
    );
    assert!(left(&log, "br", "main").is_empty());
    // A second merge finds nothing to copy or mark, and writes nothing.
    let plan = log.merge("br", "main", "bob", "m2", false).unwrap();
    assert!(
        plan.planned.is_empty() && plan.marked.is_empty(),
        "{plan:?}"
    );
    assert_eq!(log.head_seq("main"), seq + 1);
}

/// The mark counts as the merge for the source's undo stacks: the marked record's unit is
/// dropped as a merged one's is (Decision 22).
#[test]
fn the_mark_drops_the_sources_undo_stack() {
    let mut log = hashed_on_both();
    assert_eq!(log.stacks("br", "system:media").undo.len(), 1);
    log.merge("br", "main", "bob", "m1", false).unwrap();
    assert!(log.stacks("br", "system:media").undo.is_empty());
}

/// A branch stuck before marks existed (a merge copied its other records and left the hash out,
/// writing nothing for it) recovers on its next merge, though that merge copies nothing new.
#[test]
fn a_branch_stuck_before_the_mark_recovers_on_its_next_merge() {
    let mut log = hashed_on_both();
    let a = the_asset(&log.state("br"));
    let clip = insert("$c", "t1", secs(0), &a.id, secs(0), secs(4));
    log.commit("br", "e-br", "ann", vec![clip]);
    // The pre-fix merge: its copies only.
    let plan = fin_core::history::plan_merge(&log, "br", "main", "bob", "m0", false).unwrap();
    assert_eq!(plan.merged, ["e-br"]);
    for p in plan.planned {
        log.append("main", p);
    }
    assert_eq!(left(&log, "br", "main"), ["h-br"], "stuck");
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    assert!(plan.planned.is_empty(), "{plan:?}");
    assert_eq!(plan.marked, ["h-br"]);
    assert!(left(&log, "br", "main").is_empty());
}

/// The same hash on both branches, the source's undone on `br`.
fn hash_undone_on_source() -> MemLog {
    let mut log = hashed_on_both();
    log.undo("br", "system:media", "u-br").unwrap();
    log
}

/// The undo excluded because of a present record is marked with it, and both count as merged
/// away: the source's redo stack is dropped with its undo stack.
#[test]
fn undos_tied_to_a_present_record_are_marked() {
    let mut log = hash_undone_on_source();
    assert_eq!(left(&log, "br", "main"), ["h-br", "u-br"]);
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    assert_eq!(plan.marked, ["h-br", "u-br"]);
    assert_eq!(head_mark(&log, "main").3, ["h-br", "u-br"]);
    assert!(left(&log, "br", "main").is_empty());
    assert_eq!(
        the_asset(&log.state("main")).content_hash,
        Some(blake3('b'))
    );
    let e = log.redo("br", "system:media", "rd-br").unwrap_err();
    assert_eq!(e.code, "NOTHING_TO_REDO");
}

/// A redo tied to a marked undo is excluded and left out of what is left to merge, as the
/// merge planner excludes it: a redo written before the mark is marked with it.
#[test]
fn a_redo_of_a_tied_undo_is_marked_too() {
    let mut log = hash_undone_on_source();
    log.redo("br", "system:media", "rd-br").unwrap();
    assert_eq!(left(&log, "br", "main"), ["h-br", "u-br", "rd-br"]);
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    let excluded: Vec<_> = plan
        .excluded
        .iter()
        .map(|c| (c.tx_id.as_str(), c.reason.as_str()))
        .collect();
    assert_eq!(
        excluded,
        [
            ("u-br", "UNDOES_TARGET_RECORDS"),
            ("rd-br", "UNDOES_TARGET_RECORDS")
        ]
    );
    assert_eq!(plan.marked, ["h-br", "u-br", "rd-br"]);
    assert!(left(&log, "br", "main").is_empty());
}

/// A new edit on the source after the mark is left to merge (the branch is active again) and
/// merges clean: the marked record stands for the target's own edit, as in the merge that
/// marked it.
#[test]
fn a_later_edit_after_the_mark_merges_against_the_targets_own() {
    let genesis = with_clips(&[4]);
    let base = the_asset(&genesis);
    let mut log = MemLog::new(genesis);
    log.fork("br", "main", 0);
    let conv = relink(&base, "media/a.mov", '9');
    log.commit("main", "c-main", "system:media", vec![conv.clone()]);
    log.commit("br", "c-br", "system:media", vec![conv]);
    log.merge("br", "main", "bob", "m1", false).unwrap();
    assert!(left(&log, "br", "main").is_empty());
    log.commit(
        "br",
        "c-br2",
        "ann",
        vec![relink(&base, "media/b.mov", '8')],
    );
    assert_eq!(left(&log, "br", "main"), ["c-br2"]);
    let plan = log.merge("br", "main", "bob", "m2", false).unwrap();
    assert_eq!(
        (plan.merged.clone(), plan.marked.clone()),
        (vec!["c-br2".to_string()], vec![])
    );
    assert_eq!(
        the_asset(&log.state("main")).location,
        AssetLocation::project("media/b.mov")
    );
    assert!(left(&log, "br", "main").is_empty());
}

/// A branch forked from the target after the mark inherits it, as it inherits a `drop`: the
/// marked record is present there too.
#[test]
fn a_branch_forked_after_the_mark_inherits_it() {
    let mut log = hashed_on_both();
    log.merge("br", "main", "bob", "m1", false).unwrap();
    let at = log.head_seq("main");
    log.fork("c", "main", at);
    assert!(left(&log, "br", "c").is_empty());
    let mut log = hashed_on_both();
    log.fork("c", "main", 1);
    log.merge("br", "main", "bob", "m1", false).unwrap();
    assert_eq!(left(&log, "br", "c"), ["h-br"], "forked before the mark");
}

/// The mark is a record of its own kind: no ops, one per 4096 ids at most.
#[test]
fn marks_split_at_the_id_limit() {
    let ids: Vec<String> = (0..fin_core::MAX_PRESENT_IDS + 1)
        .map(|i| format!("t{i:05}"))
        .collect();
    let marks = Link::present_marks("m1", "br", ids.into_iter().rev().collect());
    assert_eq!(marks.len(), 2);
    let Link::Present { present, .. } = &marks[0] else {
        panic!()
    };
    assert_eq!(
        (present.len(), present[0].as_str()),
        (fin_core::MAX_PRESENT_IDS, "t00000")
    );
    assert_eq!(marks[0].kind(), RecordKind::Present);
    assert!(!RecordKind::Present.has_ops() && !RecordKind::Present.is_content());
    assert!(Link::present_marks("m1", "br", vec![]).is_empty());
}

/// A review merge names what it copies (`include`) and never lists a record the target already
/// holds; the planner still marks such a record (and an undo tied to it) within `sourceUpTo`,
/// as marking copies nothing (#639 review B1). Past `sourceUpTo` it is left for a later merge.
#[test]
fn a_merge_limited_by_include_still_marks_what_is_present() {
    use fin_core::history::{MergeLimits, plan_merge_limited};
    use std::collections::BTreeSet;
    let log = hash_undone_on_source();
    let none = BTreeSet::new();
    let plan = |up_to: Option<u64>| {
        let limits = MergeLimits {
            include: Some(&none),
            source_up_to: up_to,
        };
        plan_merge_limited(&log, "br", "main", "bob", "m1", false, limits, None).unwrap()
    };
    let all = plan(None);
    assert!(all.planned.is_empty(), "{all:?}");
    assert_eq!(all.marked, ["h-br", "u-br"]);
    assert_eq!(all.present, ["h-br"]);
    assert!(all.not_included.is_empty(), "{all:?}");
    // `sourceUpTo` below the undo: the hash is marked, the undo is not included.
    let h = log.records("br", 0, u64::MAX >> 1).unwrap()[0].seq;
    let bounded = plan(Some(h));
    assert_eq!(bounded.marked, ["h-br"]);
    assert_eq!(bounded.not_included, ["u-br"]);
}
