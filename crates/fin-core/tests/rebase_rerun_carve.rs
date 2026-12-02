//! CORE-1: a stale carving op (overwrite insert, move or trim, or a slide) re-run at the head
//! must not silently delete or trim an item another author added since. Its re-run diff is
//! judged too: removing or moving an edge of an entity an intervening record created or
//! changed, which the op did not do in its own frame, is `SAME_EDGE` blamed on that record.
//! Stale commits, merges and cherry-picks all rebase through the same engine.

use crate::common;

use common::memlog::MemLog;
use common::moves::{move_to, slide};
use common::*;
use fin_core::rebase::reasons;
use fin_core::{
    CommittedTx, CoreError, Edge, InsertMode, ItemBody, ItemInsert, ItemTrim, MemIds, Op, Project,
    Rational, TrimMode, apply_tx, rebase_tx,
};

fn overwrite(id: &str, at: i64, duration: i64) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(duration),
        mode: InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: "a1".into(),
            source_in: Rational::zero(),
            speed: secs(1),
        },
    }
    .into()
}

fn overwrite_trim(item: &str, delta: i64) -> Op {
    ItemTrim {
        item: item.into(),
        edge: Edge::End,
        delta: secs(delta),
        mode: TrimMode::Overwrite,
        alone: false,
    }
    .into()
}

fn commit(p: &Project, ops: Vec<Op>, tx_id: &str) -> (Project, CommittedTx) {
    let mut t = tx(ops);
    t.tx_id = tx_id.into();
    let a = apply_tx(p, &t, &mut MemIds::after(p)).unwrap_or_else(|e| panic!("{tx_id}: {e}"));
    let c = CommittedTx {
        min_schema_version: None,
        rev: 1,
        tx: t,
        diff: a.diff,
        bindings: a.bindings,
        link: None,
    };
    (a.project, c)
}

/// `ours`, written at `p`, committed stale over `theirs` (`tx-a`, committed at `p`).
fn stale(p: &Project, theirs: Vec<Op>, ours: Vec<Op>) -> Result<Project, CoreError> {
    let (head, a) = commit(p, theirs, "tx-a");
    let mut t = tx(ours);
    t.tx_id = "tx-b".into();
    rebase_tx(p, &head, &t, &[a], &mut MemIds::after(&head)).map(|r| r.applied.project)
}

fn conflict(e: &CoreError) -> (String, Option<String>) {
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    (
        e.details["reason"].as_str().unwrap().to_string(),
        e.details["againstTx"].as_str().map(str::to_string),
    )
}

fn same_edge(tx: &str) -> (String, Option<String>) {
    (reasons::SAME_EDGE.to_string(), Some(tx.to_string()))
}

fn spans(p: &Project) -> Vec<(String, Rational, Rational)> {
    p.timelines[0].tracks[0]
        .items
        .iter()
        .map(|c| (c.id.clone(), c.start, c.duration))
        .collect()
}

fn sp(id: &str, start: i64, duration: i64) -> (String, Rational, Rational) {
    (id.to_string(), secs(start), secs(duration))
}

/// `c1` [0, 5) on `t1`, nothing after it.
fn base() -> Project {
    with_clips(&[5])
}

/// Another author's clip `c2` at [10, 12), in the gap after `c1`.
fn theirs() -> Vec<Op> {
    vec![overwrite("$a", 10, 2)]
}

#[test]
fn stale_overwrite_insert_over_a_new_clip_conflicts() {
    // Covering it whole (a removal at the head) and covering its end (a trim).
    for ours in [overwrite("$x", 9, 6), overwrite("$x", 11, 4)] {
        let e = stale(&base(), theirs(), vec![ours.clone()]).unwrap_err();
        assert_eq!(conflict(&e), same_edge("tx-a"), "{ours:?}");
    }
}

#[test]
fn stale_overwrite_move_over_a_new_clip_conflicts() {
    let e = stale(
        &base(),
        theirs(),
        vec![move_to("c1", "t1", secs(8), InsertMode::Overwrite)],
    )
    .unwrap_err();
    assert_eq!(conflict(&e), same_edge("tx-a"));
}

#[test]
fn stale_overwrite_trim_over_a_new_clip_conflicts() {
    let e = stale(&base(), theirs(), vec![overwrite_trim("c1", 8)]).unwrap_err();
    assert_eq!(conflict(&e), same_edge("tx-a"));
}

#[test]
fn stale_slide_against_a_new_neighbour_conflicts() {
    // c1 [0, 5), c3 [8, 10): the slide back by 2 has room and trims nothing at its base. Their
    // clip fills the gap [5, 8) and so touches c3: at the head the slide would trim its end.
    let p = apply(&base(), vec![overwrite("$c", 8, 2)]).project;
    let e = stale(&p, vec![overwrite("$a", 5, 3)], vec![slide("c2", secs(-2))]).unwrap_err();
    assert_eq!(conflict(&e), same_edge("tx-a"));
}

#[test]
fn carving_ops_away_from_new_clips_still_rebase() {
    // Their clip far away: every stale carve lands as at its base.
    let far = vec![overwrite("$a", 50, 2)];
    let p = stale(&base(), far.clone(), vec![overwrite("$x", 9, 6)]).unwrap();
    assert_eq!(spans(&p), [sp("c1", 0, 5), sp("c3", 9, 6), sp("c2", 50, 2)]);
    let p = stale(&base(), far.clone(), vec![overwrite_trim("c1", 8)]).unwrap();
    assert_eq!(spans(&p), [sp("c1", 0, 13), sp("c2", 50, 2)]);
    // A carve of an item that was there at the base, as at the base.
    let p = stale(&with_clips(&[5, 5]), far, vec![overwrite("$x", 3, 4)]).unwrap();
    assert_eq!(
        spans(&p),
        [
            sp("c1", 0, 3),
            sp("c4", 3, 4),
            sp("c2", 7, 3),
            sp("c3", 50, 2)
        ]
    );
}

#[test]
fn merged_overwrite_over_the_targets_new_clip_conflicts() {
    let mut log = MemLog::new(base());
    log.fork("br1", "main", 0);
    log.commit("br1", "e1", "alice", vec![overwrite("$x", 9, 6)]);
    log.commit("main", "t1", "bob", theirs());
    let before = log.state("main");
    let e = log.merge("br1", "main", "carol", "m", false).unwrap_err();
    let c = &e.details["conflicts"][0];
    assert_eq!(
        (
            c["txId"].as_str(),
            c["reason"].as_str(),
            c["againstTx"].as_str()
        ),
        (Some("e1"), Some(reasons::SAME_EDGE), Some("t1"))
    );
    assert_eq!(log.state("main"), before);
}

#[test]
fn picked_overwrite_over_the_targets_new_clip_conflicts() {
    let mut log = MemLog::new(base());
    log.fork("br1", "main", 0);
    log.commit("br1", "e1", "alice", vec![overwrite_trim("c1", 8)]);
    log.commit("main", "t1", "bob", theirs());
    let e = log.pick("e1", "main", "carol", "k1").unwrap_err();
    assert_eq!(conflict(&e), same_edge("t1"));
}

// A re-run may do at the head what it did in its own frame, and no more: an entity it only
// trimmed there must not be removed, nor trimmed at another edge, because another author
// changed it since (the review repro of CORE-1).

/// `c1` [0, 5) and `c2` [10, 20) on `t1`.
fn wide() -> Project {
    apply(&base(), vec![overwrite("$c", 10, 10)]).project
}

/// Another author trims `c2`'s end to 13 (overwrite mode): `c2` [10, 13).
fn shorten() -> Vec<Op> {
    vec![overwrite_trim("c2", -7)]
}

/// Ops that trim `c2`'s start at the base (to 15 or 14) and cover it whole once it ends at 13.
fn start_trimmers() -> [Op; 3] {
    [
        overwrite("$x", 9, 6),
        move_to("c1", "t1", secs(9), InsertMode::Overwrite),
        overwrite_trim("c1", 10),
    ]
}

#[test]
fn a_carve_that_only_trimmed_does_not_remove_at_the_head() {
    for ours in start_trimmers() {
        // At the base each one only trims c2's start.
        let at_base = apply(&wide(), vec![ours.clone()]).project;
        assert!(
            spans(&at_base).iter().any(|(id, _, _)| id == "c2"),
            "{ours:?}"
        );
        let e = stale(&wide(), shorten(), vec![ours.clone()]).unwrap_err();
        assert_eq!(conflict(&e), same_edge("tx-a"), "{ours:?}");
    }
}

#[test]
fn a_carve_that_trimmed_one_edge_does_not_trim_the_other_at_the_head() {
    // Another author moves c2 to [5, 15): our insert over [9, 15) would trim its end.
    let theirs = vec![move_to("c2", "t1", secs(5), InsertMode::Overwrite)];
    let e = stale(&wide(), theirs, vec![overwrite("$x", 9, 6)]).unwrap_err();
    assert_eq!(conflict(&e), same_edge("tx-a"));
}

#[test]
fn a_carve_doing_what_it_did_in_its_frame_still_rebases() {
    // Another author trims c2's end to 17: our insert still trims only its start.
    let theirs = vec![overwrite_trim("c2", -3)];
    let p = stale(&wide(), theirs.clone(), vec![overwrite("$x", 9, 6)]).unwrap();
    assert_eq!(spans(&p), [sp("c1", 0, 5), sp("c3", 9, 6), sp("c2", 15, 2)]);
    let p = stale(&wide(), theirs.clone(), vec![overwrite_trim("c1", 10)]).unwrap();
    assert_eq!(spans(&p), [sp("c1", 0, 15), sp("c2", 15, 2)]);
    // A carve that removed an item in its frame may trim it at the head (it does less).
    let theirs = vec![move_to("c2", "t1", secs(12), InsertMode::Overwrite)];
    let p = stale(&wide(), theirs, vec![overwrite("$x", 9, 12)]).unwrap();
    assert_eq!(
        spans(&p),
        [sp("c1", 0, 5), sp("c3", 9, 12), sp("c2", 21, 1)]
    );
}

#[test]
fn a_slide_trimming_the_same_neighbour_edge_still_rebases() {
    // c1 [0, 5), c2 [5, 10): sliding c2 by 2 moves c1's end. Another author trims c1's start
    // (a different edge); at the head the slide still moves only c1's end.
    let p = with_clips(&[5, 5]);
    let theirs = vec![
        ItemTrim {
            item: "c1".into(),
            edge: Edge::Start,
            delta: secs(1),
            mode: TrimMode::Overwrite,
            alone: false,
        }
        .into(),
    ];
    let p = stale(&p, theirs, vec![slide("c2", secs(2))]).unwrap();
    assert_eq!(spans(&p), [sp("c1", 1, 6), sp("c2", 7, 5)]);
}

#[test]
fn merged_carve_that_only_trimmed_does_not_remove_on_the_target() {
    for ours in start_trimmers() {
        let mut log = MemLog::new(wide());
        log.fork("br1", "main", 0);
        log.commit("br1", "e1", "alice", vec![ours.clone()]);
        log.commit("main", "t1", "bob", shorten());
        let before = log.state("main");
        let e = log.merge("br1", "main", "carol", "m", false).unwrap_err();
        let c = &e.details["conflicts"][0];
        assert_eq!(
            (
                c["txId"].as_str(),
                c["reason"].as_str(),
                c["againstTx"].as_str()
            ),
            (Some("e1"), Some(reasons::SAME_EDGE), Some("t1")),
            "{ours:?}"
        );
        assert_eq!(log.state("main"), before);
    }
}

#[test]
fn picked_carve_that_only_trimmed_does_not_remove_on_the_target() {
    for ours in start_trimmers() {
        let mut log = MemLog::new(wide());
        log.fork("br1", "main", 0);
        log.commit("br1", "e1", "alice", vec![ours.clone()]);
        log.commit("main", "t1", "bob", shorten());
        let e = log.pick("e1", "main", "carol", "k1").unwrap_err();
        assert_eq!(conflict(&e), same_edge("t1"), "{ours:?}");
    }
}
