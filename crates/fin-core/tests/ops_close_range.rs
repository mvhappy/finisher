//! `track.closeRange` and its internal inverse `track.openRange` (schema 11, #724): the range is
//! carved, then later items move back by its length, recorded as one shift; the inverse opens
//! the range again and puts back what was in it.

use crate::common;

use common::moves::link;
use common::*;
use fin_core::{
    ApplyMode, Change, ChangeKind, CoreError, Curve, DeleteMode, Edge, EntityKind, ItemRestore,
    ItemTrim, MemIds, Op, Project, Rational, Shift, TrackCloseRange, TrackOpenRange,
    TransitionKind, TransitionSet, TrimMode, apply_internal, apply_tx_mode,
};

fn close(from: i64, to: i64) -> Op {
    close_r(secs(from), secs(to))
}

fn close_r(from: Rational, to: Rational) -> Op {
    TrackCloseRange {
        track: "t1".into(),
        from,
        to,
    }
    .into()
}

fn open(at: i64, duration: i64) -> Op {
    TrackOpenRange {
        track: "t1".into(),
        at: secs(at),
        duration: secs(duration),
    }
    .into()
}

fn in_mode(p: &Project, ops: Vec<Op>, mode: ApplyMode) -> Result<fin_core::Applied, CoreError> {
    apply_tx_mode(p, &tx(ops), &mut MemIds::after(p), mode)
}

fn code(r: Result<fin_core::Applied, CoreError>) -> String {
    r.map(|_| ()).unwrap_err().code
}

/// `(id, start, duration, sourceIn)` of every item on `t1`.
fn spans(p: &Project) -> Vec<(String, Rational, Rational, Option<Rational>)> {
    p.timelines[0].tracks[0]
        .items
        .iter()
        .map(|c| (c.id.clone(), c.start, c.duration, c.source_in()))
        .collect()
}

fn sp(
    id: &str,
    start: i64,
    duration: i64,
    source_in: i64,
) -> (String, Rational, Rational, Option<Rational>) {
    (
        id.into(),
        secs(start),
        secs(duration),
        Some(secs(source_in)),
    )
}

/// `t1`: c1 [0,2), c2 [2,4), c3 [4,6), c4 [6,8), each from 0 in its asset.
fn four() -> Project {
    with_clips(&[2, 2, 2, 2])
}

fn change(id: &str, change: ChangeKind, edge: Option<Edge>, by: Option<Rational>) -> Change {
    Change {
        kind: EntityKind::Item,
        id: id.into(),
        change,
        op: 0,
        track: Some("t1".into()),
        edge,
        path: None,
        by,
        timeline: None,
    }
}

#[test]
fn close_carves_then_shifts_later_items_by_one_shift() {
    let a = apply(&four(), vec![close(3, 7)]);
    // c2 keeps [2,3); c3 is gone; c4 keeps [7,8), its content where it was, then moves to 3.
    assert_eq!(
        spans(&a.project),
        [sp("c1", 0, 2, 0), sp("c2", 2, 1, 0), sp("c4", 3, 1, 1)]
    );
    assert_eq!(
        a.diff.changes,
        [
            change("c2", ChangeKind::Updated, Some(Edge::End), None),
            change("c3", ChangeKind::Removed, None, None),
            change("c4", ChangeKind::Updated, Some(Edge::Start), Some(secs(-1))),
        ]
    );
    // One shift, recorded after the carve: what lay at `to` moved back by the range's length.
    assert_eq!(
        a.diff.shifts,
        [Shift {
            track: "t1".into(),
            from: secs(7),
            by: secs(-4),
            op: 0,
        }]
    );
}

#[test]
fn the_inverse_opens_the_range_then_puts_back_what_was_there() {
    let p = four();
    let a = apply(&p, vec![close(3, 7)]);
    let c3 = p.timelines[0].tracks[0].items[2].clone();
    let strict = |item: &str, edge, delta| -> Op {
        ItemTrim {
            item: item.into(),
            edge,
            delta: secs(delta),
            mode: TrimMode::Strict,
            alone: false,
        }
        .into()
    };
    assert_eq!(
        a.inverse,
        [
            open(3, 4),
            strict("c2", Edge::End, 1),
            strict("c4", Edge::Start, -1),
            ItemRestore {
                item: c3,
                track: "t1".into(),
                mode: DeleteMode::Lift,
            }
            .into(),
        ]
    );
    assert_eq!(undo(&a), p);
}

/// The inverse round trip holds for every range on the grid of a track with a gap, a range
/// over the gap, one past the end, and the cuts.
#[test]
fn every_range_round_trips() {
    // c1 [0,2), c2 [2,4), gap [4,6), c3 [6,8).
    let p = apply(
        &four(),
        vec![
            fin_core::ItemDelete {
                item: "c3".into(),
                mode: DeleteMode::Lift,
            }
            .into(),
        ],
    )
    .project;
    for from in 0..10 {
        for to in from + 1..11 {
            let Ok(a) = try_apply(&p, vec![close(from, to)]) else {
                continue;
            };
            assert_well_formed(&a.project);
            assert_eq!(undo(&a), p, "[{from}, {to})");
            // The one shift: from `to`, by the range's length.
            assert_eq!(a.diff.shifts.len(), 1);
            assert_eq!(
                (a.diff.shifts[0].from, a.diff.shifts[0].by),
                (secs(to), secs(from - to))
            );
        }
    }
}

#[test]
fn a_range_in_a_gap_or_past_the_end_only_shifts() {
    let p = apply(
        &four(),
        vec![
            fin_core::ItemDelete {
                item: "c3".into(),
                mode: DeleteMode::Lift,
            }
            .into(),
        ],
    )
    .project;
    let a = apply(&p, vec![close(4, 6)]);
    assert!(a.diff.changes.is_empty());
    assert_eq!(spans(&a.project)[2], sp("c4", 4, 2, 0));
    let end = apply(&p, vec![close(9, 12)]);
    assert!(end.diff.changes.is_empty());
    assert_eq!(end.project, p);
    assert_eq!(end.diff.shifts.len(), 1);
    assert_eq!(end.inverse, [open(9, 3)]);
}

#[test]
fn an_item_strictly_containing_the_range_is_refused_in_every_mode() {
    for mode in [ApplyMode::Client, ApplyMode::Internal, ApplyMode::Replay] {
        let e = in_mode(&four(), vec![close_r(r("5/2"), r("7/2"))], mode).unwrap_err();
        assert_eq!(e.code, "OVERWRITE_SPLITS_ITEM", "{mode:?}");
        assert_eq!(e.details["item"], "c2");
    }
}

#[test]
fn an_empty_or_inverted_range_is_invalid_in_every_mode() {
    for mode in [ApplyMode::Client, ApplyMode::Internal, ApplyMode::Replay] {
        for (from, to) in [(3, 3), (5, 3)] {
            assert_eq!(
                code(in_mode(&four(), vec![close(from, to)], mode)),
                "INVALID_RANGE"
            );
        }
    }
}

#[test]
fn policy_bounds_the_range_and_what_it_trims() {
    // Before 0, shorter than a frame, or leaving a trimmed item shorter than a frame.
    for ops in [
        vec![close(-1, 1)],
        vec![close_r(secs(4), r("4001/1000"))],
        vec![close_r(r("1/100"), secs(4))],
    ] {
        assert_eq!(
            code(try_apply(&four(), ops.clone())),
            "INVALID_RANGE",
            "{ops:?}"
        );
        // Replay applies whatever was committed, but for the range itself.
        if ops != vec![close(-1, 1)] {
            in_mode(&four(), ops, ApplyMode::Replay).unwrap();
        }
    }
}

#[test]
fn a_locked_track_is_refused_first() {
    let locked = apply(
        &four(),
        vec![
            fin_core::TrackSet {
                track: "t1".into(),
                path: "lock".into(),
                value: Some(fin_core::ParamValue::Bool(true)),
            }
            .into(),
        ],
    )
    .project;
    // Even with a range it would refuse for its own reasons.
    for ops in [vec![close(3, 7)], vec![close(5, 3)]] {
        assert_eq!(code(try_apply(&locked, ops)), "TRACK_LOCKED");
    }
    let internal = apply_internal(&locked, &tx(vec![open(2, 1)]), &mut MemIds::after(&locked));
    assert_eq!(code(internal), "TRACK_LOCKED");
}

#[test]
fn open_range_is_internal_and_refuses_inside_an_item() {
    let p = four();
    assert_eq!(code(try_apply(&p, vec![open(2, 1)])), "INVALID_OP");
    let internal = |ops| apply_internal(&p, &tx(ops), &mut MemIds::after(&p));
    let a = internal(vec![open(2, 3)]).unwrap();
    assert_eq!(spans(&a.project)[1], sp("c2", 5, 2, 0));
    assert_eq!(a.inverse, [close(2, 5)]);
    assert_eq!(code(internal(vec![open(3, 1)])), "INSERT_INSIDE_CLIP");
    assert_eq!(code(internal(vec![open(2, 0)])), "INVALID_RANGE");
}

fn dissolve(id: &str, a: &str, b: &str) -> Op {
    TransitionSet {
        id: id.into(),
        track: "t1".into(),
        between: [a.into(), b.into()],
        kind: TransitionKind::Dissolve.into(),
        duration: r("1/2"),
        curve: Curve::Linear,
        params: Default::default(),
    }
    .into()
}

/// A transition at each of the three cuts a range meets (at `from`, inside it, at `to`) is
/// pruned with its item, and put back by the undo; one at a cut the range leaves alone stays.
#[test]
fn transitions_at_its_cuts_are_pruned_and_restored() {
    // c1 [0,4) c2 [4,8) c3 [8,12) c4 [12,16), each from 10 s into the asset (handles).
    let p = with_sourced(&[(4, 10), (4, 10), (4, 10), (4, 10)]);
    let p = apply(
        &p,
        vec![
            dissolve("$a", "c1", "c2"),
            dissolve("$b", "c2", "c3"),
            dissolve("$c", "c3", "c4"),
        ],
    )
    .project;
    let ids = |p: &Project| -> Vec<String> {
        p.timelines[0].tracks[0]
            .transitions
            .iter()
            .map(|t| t.id.clone())
            .collect()
    };
    assert_eq!(ids(&p), ["tr1", "tr2", "tr3"]);
    // [4, 12): c2 and c3 go; tr1 (at `from`), tr2 (inside) and tr3 (at `to`) go with them.
    let a = apply(&p, vec![close(4, 12)]);
    assert!(ids(&a.project).is_empty());
    assert_eq!(undo(&a), p);
    // [5, 11): c2 and c3 are trimmed and touch again at 5, so tr2 survives (as after a ripple
    // trim; its handles are not re-checked), as do tr1 and tr3.
    let a = apply(&p, vec![close(5, 11)]);
    assert_eq!(ids(&a.project), ["tr1", "tr2", "tr3"]);
    assert_eq!(undo(&a), p);
    // [4, 9): c2 goes and c3 is trimmed: tr1 (at `from`) and tr2 (inside) go, tr3 stays.
    let a = apply(&p, vec![close(4, 9)]);
    assert_eq!(ids(&a.project), ["tr3"]);
    assert_eq!(undo(&a), p);
    // [9, 12): c3 is trimmed at its end and c4 follows it: tr3 (at `to`) survives too.
    let a = apply(&p, vec![close(9, 12)]);
    assert_eq!(ids(&a.project), ["tr1", "tr2", "tr3"]);
}

/// A member a close removes leaves its link group (the link pass), and the undo puts the
/// group back; the member on another track does not follow (one track per op).
#[test]
fn a_removed_member_leaves_its_group_and_the_undo_relinks() {
    let p = apply(
        &four(),
        vec![
            insert("$s", "t2", secs(4), "a1", secs(0), secs(2)),
            link(&["c3", "$s"], "$g"),
        ],
    )
    .project;
    let a = apply(&p, vec![close(4, 6)]);
    let t2 = &a.project.timelines[0].tracks[1].items;
    assert_eq!((t2[0].start, t2[0].common.link.clone()), (secs(4), None));
    assert_eq!(undo(&a), p);
}
