//! `track.closeRange` in the rebase engine (#724, lane C §5): its `from` and `to` map by
//! anchors then shifts (`Assoc::After`), its items come from its own diff, and its re-run may
//! remove or edge-move only what it did in its own frame (`rerun::range_conflict`). Each
//! outcome lane C listed, both ways: a stale close over a concurrent edit, and a stale edit
//! over a committed close.

use crate::common;

use common::memlog::MemLog;
use common::moves::move_to;
use common::*;
use fin_core::rebase::reasons;
use fin_core::{
    CoreError, Edge, InsertMode, ItemSplit, Op, ParamSet, ParamValue, Project, Rational,
    TrackCloseRange,
};

fn close(from: i64, to: i64) -> Op {
    TrackCloseRange {
        track: "t1".into(),
        from: secs(from),
        to: secs(to),
    }
    .into()
}

fn ins(id: &str, at: i64, len: i64) -> Op {
    insert(id, "t1", secs(at), "a1", secs(50), secs(len))
}

fn opacity(item: &str) -> Op {
    ParamSet {
        item: item.into(),
        path: "opacity".into(),
        value: Some(ParamValue::Number(0.5)),
    }
    .into()
}

fn split(item: &str, offset: Rational) -> Op {
    ItemSplit {
        item: item.into(),
        offset,
        id: "$r".into(),
    }
    .into()
}

/// `t1`: c1 [0,2), c2 [2,4), c3 [4,6), c4 [6,8), each from 0 in `a1`.
fn four() -> Project {
    with_clips(&[2, 2, 2, 2])
}

/// `theirs` committed at the head (`tx-a`), then `ours` written at the base, stale.
fn stale(theirs: Vec<Op>, ours: Vec<Op>) -> Result<Project, CoreError> {
    let mut log = MemLog::new(four());
    log.commit("main", "tx-a", "bob", theirs);
    log.commit_at("main", "tx-b", "alice", 0, ours)?;
    Ok(log.state("main"))
}

/// `ops` applied to `p` in order, one transaction each.
fn after(p: &Project, txs: Vec<Vec<Op>>) -> Project {
    txs.into_iter()
        .fold(p.clone(), |p, ops| apply(&p, ops).project)
}

fn conflict(r: Result<Project, CoreError>) -> (String, Option<String>) {
    let e = r.unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    (
        e.details["reason"].as_str().unwrap().to_string(),
        e.details["againstTx"].as_str().map(str::to_string),
    )
}

fn against(reason: &str) -> (String, Option<String>) {
    (reason.to_string(), Some("tx-a".into()))
}

fn starts(p: &Project) -> Vec<(String, Rational)> {
    p.timelines[0].tracks[0]
        .items
        .iter()
        .map(|i| (i.id.clone(), i.start))
        .collect()
}

// ---- a stale close over a concurrent edit ----

/// The owner's risk (#724): an item another author put into the range since is never carved.
#[test]
fn a_concurrent_insert_into_the_range_is_same_edge_never_carved() {
    assert_eq!(
        conflict(stale(vec![ins("$n", 4, 1)], vec![close(2, 6)])),
        against(reasons::SAME_EDGE)
    );
}

#[test]
fn a_concurrent_insert_at_the_from_cut_lands_before_the_range() {
    let got = stale(vec![ins("$n", 2, 1)], vec![close(2, 6)]).unwrap();
    assert_eq!(
        starts(&got),
        [
            ("c1".into(), secs(0)),
            ("c5".into(), secs(2)),
            ("c4".into(), secs(3))
        ]
    );
}

/// At the `to` cut the item lies under the stretched range: a safe over-refusal (an end-biased
/// `to` would merge it, but amends `Assoc::After` everywhere; not taken).
#[test]
fn a_concurrent_insert_at_the_to_cut_is_same_edge() {
    assert_eq!(
        conflict(stale(vec![ins("$n", 6, 1)], vec![close(2, 6)])),
        against(reasons::SAME_EDGE)
    );
}

#[test]
fn a_concurrent_insert_or_edit_after_the_range_merges() {
    let p = four();
    let got = stale(vec![ins("$n", 8, 1)], vec![close(2, 6)]).unwrap();
    assert_eq!(
        got,
        after(&p, vec![vec![ins("$n", 8, 1)], vec![close(2, 6)]])
    );
    let got = stale(vec![opacity("c4")], vec![close(2, 6)]).unwrap();
    assert_eq!(got, after(&p, vec![vec![opacity("c4")], vec![close(2, 6)]]));
}

/// An edit of an item the close removes whole is no conflict (removing an entity someone else
/// edited, spec §4.3).
#[test]
fn a_concurrent_edit_of_an_item_wholly_inside_merges() {
    let got = stale(vec![opacity("c3")], vec![close(3, 7)]).unwrap();
    assert_eq!(got, after(&four(), vec![vec![close(3, 7)]]));
}

/// An item partly inside (c2's end, c4's start in [3, 7)): the same edge, a removal and a split
/// conflict; a parameter merges.
#[test]
fn a_concurrent_edit_of_an_item_partly_inside() {
    assert_eq!(
        conflict(stale(
            vec![trim("c2", Edge::End, secs(-1))],
            vec![close(3, 7)]
        )),
        against(reasons::SAME_EDGE)
    );
    assert_eq!(
        conflict(stale(vec![delete("c2")], vec![close(3, 7)])),
        against(reasons::REMOVED)
    );
    // Split at 6.5: c4 [6, 6.5) now lies wholly inside, which ours only trimmed.
    assert_eq!(
        conflict(stale(vec![split("c4", r("1/2"))], vec![close(3, 7)])),
        against(reasons::SAME_EDGE)
    );
    let got = stale(vec![opacity("c2")], vec![close(3, 7)]).unwrap();
    assert_eq!(
        got,
        after(&four(), vec![vec![opacity("c2")], vec![close(3, 7)]])
    );
}

/// Two closes that overlap both apply while ours still finds its items; one that collapses ours
/// to nothing is `INVALID_RANGE`.
#[test]
fn overlapping_closes() {
    // Theirs takes [4, 5) (c3's head); ours [3, 7) becomes [3, 6) and does what it did.
    let got = stale(vec![close(4, 5)], vec![close(3, 7)]).unwrap();
    assert_eq!(
        got,
        after(&four(), vec![vec![close(4, 5)], vec![close(3, 6)]])
    );
    // Theirs takes c2 away: ours, c2 exactly, has nothing left.
    let (reason, _) = conflict(stale(vec![delete("c2")], vec![close(2, 4)]));
    assert_eq!(reason, "INVALID_RANGE");
}

/// The stretch (lane C §5's new rule): `from` is anchored to c2's start; theirs moved c2 to the
/// front, so the range at the head reaches over c1, which nobody touched (it was only shifted).
/// The re-run would delete it silently; it is `SAME_EDGE`.
#[test]
fn a_range_stretched_over_an_item_merely_shifted_into_it_conflicts() {
    let theirs = vec![move_to("c2", "t1", secs(0), InsertMode::Ripple)];
    assert_eq!(
        starts(&after(&four(), vec![theirs.clone()])),
        [
            ("c2".into(), secs(0)),
            ("c1".into(), secs(2)),
            ("c3".into(), secs(4)),
            ("c4".into(), secs(6))
        ]
    );
    assert_eq!(
        conflict(stale(theirs, vec![close(2, 4)])),
        against(reasons::SAME_EDGE)
    );
}

/// Lane C's probe (#724 review): the stretch is blamed on the ripple that shifted the track (the
/// move, tx-m), not on an earlier edit that merely touched an item there (tx-p).
#[test]
fn a_stretch_is_blamed_on_the_record_that_shifted_the_track() {
    let mut log = MemLog::new(four());
    log.commit("main", "tx-p", "bob", vec![opacity("c4")]);
    log.commit(
        "main",
        "tx-m",
        "bob",
        vec![move_to("c2", "t1", secs(0), InsertMode::Ripple)],
    );
    let e = log
        .commit_at("main", "tx-b", "alice", 0, vec![close(2, 4)])
        .unwrap_err();
    assert_eq!(
        conflict(Err(e)),
        (reasons::SAME_EDGE.to_string(), Some("tx-m".into()))
    );
}

/// An undo of a close after another author's ripple before `from`: the range comes back where it
/// is now, his insert stays.
#[test]
fn an_undo_after_a_concurrent_ripple_before_the_range() {
    let alice = "agent:editor:alice";
    let mut log = MemLog::new(four());
    log.commit("main", "a1", alice, vec![close(2, 6)]);
    log.commit("main", "b1", BOB, vec![ins("$n", 0, 1)]);
    log.undo("main", alice, "a2").unwrap();
    let want = after(&four(), vec![vec![ins("$n", 0, 1)]]);
    assert_eq!(log.state("main").timelines, want.timelines);
}

// ---- a stale edit over a committed close ----

#[test]
fn a_stale_insert_strictly_inside_a_closed_range_is_removed() {
    assert_eq!(
        conflict(stale(vec![close(2, 6)], vec![ins("$n", 4, 1)])),
        against(reasons::REMOVED)
    );
}

#[test]
fn a_stale_insert_at_either_cut_or_after_lands_where_it_is_now() {
    let closed = after(&four(), vec![vec![close(2, 6)]]);
    for (at, now) in [(2, 2), (6, 2), (8, 4)] {
        let got = stale(vec![close(2, 6)], vec![ins("$n", at, 1)]).unwrap();
        assert_eq!(
            got,
            after(&closed, vec![vec![ins("$n", now, 1)]]),
            "at {at}"
        );
    }
}

#[test]
fn a_stale_edit_of_what_a_close_removed_or_trimmed() {
    assert_eq!(
        conflict(stale(vec![close(3, 7)], vec![opacity("c3")])),
        against(reasons::REMOVED)
    );
    assert_eq!(
        conflict(stale(
            vec![close(3, 7)],
            vec![trim("c4", Edge::Start, secs(-1))]
        )),
        against(reasons::SAME_EDGE)
    );
}

#[test]
fn a_stale_close_with_an_end_inside_a_closed_range_is_removed() {
    assert_eq!(
        conflict(stale(vec![close(2, 6)], vec![close(5, 7)])),
        against(reasons::REMOVED)
    );
}
