//! #753: the placement seeds (1-200 at 4096 cases) the her-frame neighbour length read
//! refused needlessly, and the cases that must stay refused.
//!
//! Below a record of alice's, or an earlier op of ours, that put a neighbour beside ours' item
//! (moving either one), the judge reads that neighbour by its length where the read by position
//! does not meet it (`seen_frame::lengths`). Bob changed only the neighbour's far edge: its
//! length changed, its facing edge (its end on the prev side, its start on the next) did not,
//! and ours, which meets only the facing edge, commutes. A length change now counts there only
//! where the facing edge changed too, except where her move set the neighbour's start on the
//! prev side, or took it off ours' item's own track (whose ripple shifts ours' item by its
//! length): there the length alone still counts.

use super::cases_723::{lift, log_of, mv, passed, row, trim};
use super::*;
use crate::common::gen4c::{G, Shape, World, base4c};
use crate::seen_support::one;
use fin_core::rebase::reasons;
use fin_core::{Edge, InsertMode, MemIds};

/// A runner case (`run_places`): its log from `mixed`, ours planned at `base` by the runner's
/// world.
fn runner_case(
    s: &Shape,
    gs: &[G],
    (alice, undo): (&[bool], &[bool]),
    ours: &[G],
    base: usize,
) -> (Log, Vec<Op>) {
    let log = mixed(&base4c(s), gs, alice, undo);
    let frame = &log.states[base];
    let ops = World::new(frame, MemIds::after(frame), true).run(ours);
    assert!(!ops.is_empty());
    (log, ops)
}

fn shape(lens: Vec<Vec<i64>>, linked: bool, transitions: bool, captions: usize) -> Shape {
    Shape {
        lens,
        linked,
        transitions,
        captions,
        effects: false,
        pinned: true,
    }
}

/// Asserts the judge passes `ours` and the oracle checks it as commuting.
fn checked(log: &Log, window: (usize, usize), ours: Vec<Op>) {
    let got = passed(log, window, ours);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

/// Placement case A. `t1`: `c1`; `t2`: `c2|c3`. Bob trims `c2`'s end (`r2`); alice
/// ripple-moves `c2` to `t1` at 4/3, after `c1`; bob trims `c2`'s end back. Ours slides `c1`
/// (it reads its neighbours) and lifts it. `c2` is `c1`'s next neighbour in her frame; bob
/// changed its end, not the start that faces `c1`. Was refused against `r2`.
#[test]
fn a_far_end_trim_of_a_next_neighbour_she_moved_from_another_track_passes() {
    let s = Shape {
        effects: true,
        pinned: false,
        ..shape(vec![vec![24], vec![45, 28], vec![]], false, false, 3)
    };
    let gs = [
        G::Delete {
            t: 1,
            k: 0,
            lift: true,
        },
        G::Insert {
            t: 3,
            k: None,
            off: 26,
            len: 8,
            overwrite: false,
            kind: 0,
        },
        G::Trim {
            t: 1,
            k: 0,
            start: false,
            n: -12,
            mode: 2,
        },
        G::Trim {
            t: 0,
            k: 1,
            start: false,
            n: 1,
            mode: 1,
        },
        G::Move {
            t: 1,
            k: 0,
            to: 0,
            at: None,
            off: 16,
            overwrite: false,
        },
        G::Move {
            t: 1,
            k: 0,
            to: 0,
            at: Some(0),
            off: -10,
            overwrite: false,
        },
    ];
    let ours = [
        G::Slide { t: 0, k: 0, n: 2 },
        G::Delete {
            t: 0,
            k: 2,
            lift: true,
        },
    ];
    let flags: (&[bool], &[bool]) = (&[false, false, false, true, true], &[false, true]);
    let (log, ops) = runner_case(&s, &gs, flags, &ours, 5);
    checked(&log, (2, 5), ops);
}

/// Placement case B. `t1`: `c1`, linked with `t2`'s `c2`; `t4`: `c5|c6`. Bob's overwrite insert
/// at 0 on `t4` trims `c6`'s start, then he lifts what he inserted. Ours ripple-moves `c1`, and
/// `c2` with it, beside `c6`, then ripple-trims `c2`'s start: `c6` is its prev neighbour in her
/// frame (ours' earlier op moved ours' item, not `c6`), and bob changed `c6`'s start, not the
/// end that faces `c2`. Was refused against `r0`.
#[test]
fn a_far_start_trim_of_a_neighbour_ours_moved_its_item_beside_passes() {
    let s = shape(
        vec![vec![53], vec![32, 16, 16], vec![18, 12]],
        true,
        false,
        1,
    );
    let gs = [
        G::Insert {
            t: 3,
            k: Some(2),
            off: -2,
            len: 24,
            overwrite: true,
            kind: 0,
        },
        G::Remove {
            t: 3,
            k: 0,
            lift: true,
        },
    ];
    let ours = [
        G::Move {
            t: 0,
            k: 0,
            to: 3,
            at: Some(2),
            off: 24,
            overwrite: false,
        },
        G::Trim {
            t: 1,
            k: 1,
            start: true,
            n: -7,
            mode: 0,
        },
    ];
    let (log, ops) = runner_case(&s, &gs, (&[false], &[false]), &ours, 2);
    checked(&log, (0, 2), ops);
}

/// Placement case C. `t2`: `c2`; `t4`: `c3|c4`. Bob slides `c4` left, which trims `c3`'s end
/// (`r0`); alice ripple-moves `c3` to `t2`, after `c2`; bob lifts `t1`'s `c1`. Ours
/// ripple-trims `c2`'s start and lifts it: `c3` is `c2`'s next neighbour in her frame, and bob
/// changed its end, not its facing start. Was refused against `r0`.
#[test]
fn a_far_end_trim_by_a_slide_of_a_neighbour_she_moved_passes() {
    let s = shape(vec![vec![33], vec![54], vec![52, 42]], false, true, 2);
    let gs = [
        G::Slide { t: 3, k: 1, n: -6 },
        G::Move {
            t: 3,
            k: 2,
            to: 1,
            at: None,
            off: 13,
            overwrite: false,
        },
        G::Delete {
            t: 0,
            k: 0,
            lift: true,
        },
        G::Restore {
            k: 2,
            fresh: false,
            lift: false,
        },
        G::MoveLinked {
            k: 0,
            to: 3,
            at: None,
        },
    ];
    let ours = [
        G::Trim {
            t: 1,
            k: 2,
            start: true,
            n: 5,
            mode: 0,
        },
        G::Delete {
            t: 1,
            k: 2,
            lift: true,
        },
    ];
    let flags: (&[bool], &[bool]) = (&[false, true, false, false, true], &[false]);
    let (log, ops) = runner_case(&s, &gs, flags, &ours, 3);
    checked(&log, (0, 3), ops);
}

/// The hand-made form of case B. `t2`: `c1|c2|c3|c4`. Alice lifts `c2`; bob trims `c1`
/// (`r1`); alice moves `c4`, ours' item, to 2/5, right after `c1`'s end as she saw it. Ours
/// trims `c4`'s start 3 frames right, which reads its neighbours: `c1` is its prev neighbour
/// in her frame, which the read by position below her move never meets. Bob's trim of `c1`'s
/// start (its far edge) leaves its end, which faces `c4`, where it was: passes, checked. His
/// trim of `c1`'s end moves that edge: refused, naming his record.
#[test]
fn ours_moved_beside_a_neighbour_meets_its_facing_edge_only() {
    let log_with = |edge: Edge, d: i64| {
        log_of(
            row(1, 4),
            vec![
                ("alice", vec![lift("c2")]),
                ("bob", vec![trim("c1", edge, d)]),
                ("alice", vec![mv("c4", "t2", "2/5", InsertMode::Overwrite)]),
            ],
        )
    };
    let ours = || vec![trim("c4", Edge::Start, 3)];
    checked(&log_with(Edge::Start, 3), (1, 3), ours());
    assert_eq!(
        one(log_with(Edge::End, -3).judge(1, 3, ours())),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("r1".into()))
    );
}

/// The counter-case: she moved the neighbour, which sets its start, and bob trimmed its far
/// edge. `t1`: `c1`; `t2`: `c2|c3|c4`. Alice lifts `c2`; bob trims `c1`'s start (`r1`), its
/// far edge in her frame; alice moves `c1` to 0 on `t2`, before `c3`. Below her move `c1` lies
/// on `t1`, where the read by position never meets it. In her frame its end, which faces `c3`,
/// is her start plus its length, so bob's trim moved what ours' trim of `c3`'s start meets:
/// refused, naming his record.
#[test]
fn a_far_edge_trim_of_a_prev_neighbour_she_moved_is_read() {
    let mut p = row(1, 3);
    p.timelines[0].tracks[0].items = p.timelines[0].tracks[1].items[..1].to_vec();
    p.timelines[0].tracks[0].items[0].id = "c0".into();
    let log = log_of(
        p,
        vec![
            ("alice", vec![lift("c1")]),
            ("bob", vec![trim("c0", Edge::Start, 3)]),
            ("alice", vec![mv("c0", "t2", "0", InsertMode::Overwrite)]),
        ],
    );
    assert_eq!(
        one(log.judge(1, 3, vec![trim("c2", Edge::Start, -3)])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("r1".into()))
    );
}

/// The counter-case on the next side: she ripple-moved the neighbour off ours' item's own
/// track side. `t2`: `c1|c2`. Bob trims `c1`'s end (`r0`), its far edge in her frame; alice
/// ripple-moves `c1` to 4/5, after `c2`. Her move's removal shifts `c2` by `c1`'s length, so
/// the length is still read there: ours' trim of `c2`'s end into `c1` is refused, naming his
/// record. (Her move does not commute with his trim: the oracle skips it.)
#[test]
fn a_neighbour_she_moved_along_ours_track_carries_its_length() {
    let log = log_of(
        row(1, 2),
        vec![
            ("bob", vec![trim("c1", Edge::End, -3)]),
            ("alice", vec![mv("c1", "t2", "4/5", InsertMode::Ripple)]),
        ],
    );
    assert_eq!(
        one(log.judge(0, 2, vec![trim("c2", Edge::End, 3)])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("r0".into()))
    );
}

/// Rule 2, pinned (#753 review): she ripple-moves the next-side neighbour of ours' item off
/// ours' track, so her move's removal shifts ours' item by the length bob changed. `t2`:
/// `c1|c2|c3`. Bob trims `c1`'s end (`r0`); alice ripple-moves `c1` to 6/5, after `c3`. Her move
/// shifts `c3` back by `c1`'s length: in her frame (without his trim) to frames 12-24, in fact
/// to 15-27. Ours trims `c3`: refused, naming his record. Without rule
/// 2 the judge passed these (her move does not commute with his trim: the oracle skips them).
#[test]
fn a_neighbour_she_moved_shifts_ours_by_its_length() {
    let log = log_of(
        row(1, 3),
        vec![
            ("bob", vec![trim("c1", Edge::End, -3)]),
            ("alice", vec![mv("c1", "t2", "6/5", InsertMode::Ripple)]),
        ],
    );
    for (edge, by) in [(Edge::Start, -2), (Edge::End, -2), (Edge::Start, 2)] {
        assert_eq!(
            one(log.judge(0, 2, vec![trim("c3", edge, by)])),
            (0, reasons::CHANGED_SINCE_SEEN.into(), Some("r0".into())),
            "{edge:?} {by}"
        );
    }
}
