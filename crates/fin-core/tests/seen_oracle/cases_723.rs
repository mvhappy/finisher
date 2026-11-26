//! The seeds of #723 (4096 cases), each minimised by hand to a fixed history, with what it
//! gives now its cause is fixed.
//!
//! - **A, a transition at a cut (mixed 145, 152, 184; put-back 103):** bob removes the
//!   transition at a cut; ours ripple-inserts or ripple-moves an item to that cut. In alice's
//!   frame her write separates the cut and prunes the transition; at the base it is gone, so
//!   ours' footprint does not name it. A position read the items there, not the transition at
//!   the cut, and the judge passed; below bob's record ours prunes it and his removal no
//!   longer replays. #702 ruled the item form of this shape a loss to refuse
//!   (`reads::an_overwrite_wholly_covering_an_item_bob_lifted`). A position now reads the
//!   transition at its cut too (`seen_reads::At::cut`): `MOVED_SINCE_SEEN`, whose
//!   `since.changes` name the record's transition changes on that track. No edit is lost: the
//!   refusal is for consistency, and costs one re-read.
//! - **B, a read-back artefact (placement 105):** bob moves a linked item and undoes the
//!   move: a removal and a put-back of `c2` at 0 on `t2` in each record, which net to
//!   nothing. Read back through them one shift at a time (`Assoc::After`), ours' place at 0
//!   lands at 2/5, the `c2|c3` cut, not at 0: an insertion at 0 maps 0 after itself. Below
//!   bob's records the oracle then placed ours at that cut, where it prunes `tr1`, and his
//!   undo's `transition.remove` failed. Both read-backs, the judge's (`seen_pos::back`) and
//!   the oracle's (`ripple::below`), now skip such a pair of one record on one track. A rule
//!   counting only what a record changes overall was rejected as unsound (design judge,
//!   2026-11-25).
//! - **C, ours' author's own frame (placement 57, 198):** a record of bob's changes an item
//!   that ours meets only in alice's frame, after her own later ripple closed the range that
//!   lay between. A slide's neighbours were read by id in the branch's states, where they still
//!   saw the item she removed; an overwrite's span had its start mapped back through her
//!   shifts, not its end. Her write then meant something other than what she saw. The span's
//!   end is now a position of its own, mapped back with `Assoc::Before` through her records and
//!   ours' earlier ops. Below a record of hers, or an earlier op of ours, the neighbour read
//!   passes over an item on one side of ours' item only when that record removed or moved
//!   it, it lay beside ours' item on that side before it (past only items already passed
//!   over), and it is not ours' item's neighbour there in her frame (`seen_frame`, design
//!   judge 2026-11-25). A plain "skip what her later records took off the track" re-opens
//!   #714, and "off its place, not put back" missed an own slide, an undo of one, and a move
//!   away and back.

use super::*;
use crate::common::gen4c::frames;
use crate::common::gen4c::{G, Shape, base4c};
use crate::common::moves::link;
use crate::common::{r, secs};
use crate::seen_support::{named, one, since};
use fin_core::rebase::reasons;
use fin_core::{
    ChangeKind, DeleteMode, Edge, InsertMode, ItemBody, ItemDelete, ItemInsert, ItemMove,
    ItemSlide, ItemTrim, Op, TransitionRemove, TrimMode,
};

pub(super) fn shape(lens: Vec<Vec<i64>>, linked: bool, transitions: bool) -> Shape {
    Shape {
        lens,
        linked,
        transitions,
        captions: 0,
        effects: false,
        pinned: false,
    }
}

pub(super) fn tr_remove(id: &str) -> Op {
    TransitionRemove {
        transition: id.into(),
    }
    .into()
}

pub(super) fn mv(item: &str, track: &str, at: &str, mode: InsertMode) -> Op {
    ItemMove {
        item: item.into(),
        track: track.into(),
        at: r(at),
        mode,
    }
    .into()
}

pub(super) fn put(track: &str, at: &str, len: &str, mode: InsertMode) -> Op {
    ItemInsert {
        id: "$i1".into(),
        track: track.into(),
        at: r(at),
        duration: r(len),
        mode,
        body: ItemBody::Clip {
            asset: "a1".into(),
            source_in: secs(10),
            speed: secs(1),
        },
    }
    .into()
}

/// The log of `p` with `records` (author, ops) committed in order.
pub(super) fn log_of(p: Project, records: Vec<(&str, Vec<Op>)>) -> Log {
    let mut log = Log::new(p);
    for (i, (author, ops)) in records.into_iter().enumerate() {
        log.commit(author, &format!("r{i}"), ops);
    }
    log
}

/// What the oracle says of `ours`, judged with `seen` and planned at `base`, asserting the
/// judge passes it.
pub(super) fn passed(
    log: &Log,
    (seen, base): (usize, usize),
    ours: Vec<Op>,
) -> Result<Case, String> {
    assert_eq!(log.judge(seen as u64, base as u64, ours.clone()), None);
    commutes_ops(log, (seen, base), ours).map_err(|e| e.to_string())
}

/// Asserts the judge refuses `ours` (judged with `seen`, planned at `base`), and the oracle
/// finds it refused.
pub(super) fn refused_case(log: &Log, (seen, base): (usize, usize), ours: Vec<Op>) {
    let got = commutes_ops(log, (seen, base), ours.clone()).map_err(|e| e.to_string());
    assert!(matches!(got, Ok(Case::Refused)), "{got:?}");
    assert!(log.judge(seen as u64, base as u64, ours).is_some());
}

// ---- A: a transition bob removed at the cut ours places at ----

/// `t2`: `c1|c2|c3` (`[0,2/5)`, `[2/5,4/5)`, `[4/5,6/5)`), `tr1` at `c1|c2`, `tr2` at
/// `c2|c3`.
pub(super) fn three() -> Project {
    base4c(&shape(vec![vec![], vec![12, 12, 12], vec![]], false, true))
}

/// Mixed seed 152. `t2`: `c1|c2` with `tr1` at the cut. Bob removes `tr1`; ours (seen 0,
/// base 1) ripple-inserts at the cut, which in alice's frame prunes `tr1`. Below bob's record
/// ours prunes `tr1` and his removal no longer replays: refused, as for the item #702 ruled
/// on. The contrast: bob changes `tr1` instead; it is still there at the base, ours prunes
/// it, and the judge refuses by the entity: `CHANGED_SINCE_SEEN`, naming his change of `tr1`.
#[test]
fn a_transition_bob_removed_at_ours_insert_refuses_it() {
    let base = || base4c(&shape(vec![vec![], vec![12, 12], vec![]], false, true));
    let ours = vec![put("t2", "2/5", "1/5", InsertMode::Ripple)];
    let changed = mixed(
        &base(),
        &[G::TrSet { t: 1, k: 0, n: 2 }],
        &[false],
        &[false],
    );
    assert_eq!(changed.records.len(), 1);
    assert_eq!(
        named(
            changed.judge(0, 1, ours.clone()),
            reasons::CHANGED_SINCE_SEEN,
            "r0"
        ),
        [("tr1".to_string(), ChangeKind::Updated)]
    );
    let log = log_of(base(), vec![("bob", vec![tr_remove("tr1")])]);
    refused_case(&log, (0, 1), ours);
}

/// Mixed seed 145 (put-back seed 103 the same, with alice's delete and undo around it). Bob
/// removes `tr2`; ours ripple-moves `c1` to `c2|c3`, which at the base prunes `tr1` and in
/// alice's frame `tr2` too: refused.
#[test]
fn a_transition_bob_removed_at_ours_move_refuses_it() {
    let log = log_of(three(), vec![("bob", vec![tr_remove("tr2")])]);
    refused_case(
        &log,
        (0, 1),
        vec![mv("c1", "t2", "4/5", InsertMode::Ripple)],
    );
}

/// Mixed seed 184: as above, ours moving an item from another track (`c1` from `t1`) to the
/// cut on `t4` whose transition bob removed: refused.
#[test]
fn a_transition_bob_removed_at_ours_move_from_another_track_refuses_it() {
    let log = log_of(
        base4c(&shape(vec![vec![12], vec![], vec![12, 12]], false, true)),
        vec![("bob", vec![tr_remove("tr1")])],
    );
    refused_case(
        &log,
        (0, 1),
        vec![mv("c1", "t4", "2/5", InsertMode::Ripple)],
    );
}

/// Put-back seed 103 as the runner builds it: bob removes `tr2` (`c2|c3` on `t1`), alice
/// deletes `c1` and undoes it (a transparent run the oracle skips), ours moves the linked
/// `c1` to `c2|c3`: refused.
#[test]
fn a_transition_bob_removed_under_alices_put_back_refuses_it() {
    use G::*;
    let a = Delete {
        t: 0,
        k: 0,
        lift: false,
    };
    let log = mixed(
        &base4c(&shape(vec![vec![12, 46, 12], vec![12], vec![]], true, true)),
        &[TrRemove { t: 0, k: 1 }, a.clone(), a],
        &[false, true, true],
        &[false, false, true],
    );
    assert_eq!(log.records.len(), 3);
    refused_case(
        &log,
        (0, 3),
        vec![mv("c1", "t1", "29/15", InsertMode::Ripple)],
    );
}

/// The refusal names what changed at the cut: `MOVED_SINCE_SEEN`, with bob's removal of `tr1`
/// in `since.changes` (no item of his changed there). The control: his removal after the
/// base, which ours' footprint names at the base, is `REMOVED`.
#[test]
fn a_transition_removed_at_the_cut_is_named() {
    let ours = vec![put("t2", "2/5", "1/5", InsertMode::Ripple)];
    let log = log_of(three(), vec![("bob", vec![tr_remove("tr1")])]);
    assert_eq!(
        named(
            log.judge(0, 1, ours.clone()),
            reasons::MOVED_SINCE_SEEN,
            "r0"
        ),
        [("tr1".to_string(), ChangeKind::Removed)]
    );
    let after = log.judge(0, 0, ours).expect("a conflict");
    assert_eq!(after[0].reason, reasons::REMOVED, "{after:?}");
    assert!(
        since(&after[0]).changes.iter().any(|ch| ch.id == "tr1"),
        "{after:?}"
    );
}

/// Bob removes `tr2`, at another cut than ours' (`c1|c2`): nothing ours meets changed, and it
/// passes.
#[test]
fn a_transition_removed_at_another_cut_passes() {
    let log = log_of(three(), vec![("bob", vec![tr_remove("tr2")])]);
    let got = passed(
        &log,
        (0, 1),
        vec![put("t2", "2/5", "1/5", InsertMode::Ripple)],
    );
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

/// Bob re-parameterises `tr1`; ours ripple-inserts at its cut. The transition at the cut is
/// the same one before and after his record, so the position is unhit; the entity ours prunes
/// at the base is changed: `CHANGED_SINCE_SEEN`, as before.
#[test]
fn a_transition_reparameterised_at_the_cut_stays_changed() {
    let log = mixed(
        &three(),
        &[G::TrSet { t: 1, k: 0, n: 2 }],
        &[false],
        &[false],
    );
    assert_eq!(log.records.len(), 1);
    let all = log.judge(0, 1, vec![put("t2", "2/5", "1/5", InsertMode::Ripple)]);
    let all = all.expect("a conflict");
    assert_eq!(all[0].reason, reasons::CHANGED_SINCE_SEEN, "{all:?}");
}

/// `t1`: `c1`; `t2`: `c2|c3|c4`, `c1` linked with `c3` before alice read. Bob removes `tr1`
/// (`c2|c3`), then moves `c1` to `t4`, which puts `c3` back where it was (a removal and
/// put-back on `t2`). Ours ripple-inserts at `c2|c3`. Read back through bob's move, ours'
/// place stays at the cut (cause B's fix; else it would land at `c3|c4`, where `tr2` is
/// intact), and his removal of `tr1` there refuses it. The control: the same without his
/// move.
#[test]
fn a_linked_move_hides_no_transition_removed_at_the_cut() {
    let ours = vec![put("t2", "2/5", "1/5", InsertMode::Ripple)];
    let start = || {
        log_of(
            base4c(&shape(
                vec![vec![12], vec![12, 12, 12], vec![]],
                false,
                true,
            )),
            vec![("alice", vec![link(&["c1", "c3"], "$g")])],
        )
    };
    let mut log = start();
    log.commit("bob", "b1", vec![tr_remove("tr1")]);
    log.commit("bob", "b2", vec![mv("c1", "t4", "0", InsertMode::Ripple)]);
    refused_case(&log, (1, 3), ours.clone());
    let mut control = start();
    control.commit("bob", "b1", vec![tr_remove("tr1")]);
    refused_case(&control, (1, 2), ours);
}

// ---- B: ours read back through a removal and put-back of bob's ----

/// Placement seed 105. `c1` (`t1`) and `c2` (`t2`) linked, `t2`: `c2|c3` with `tr1`. Bob
/// moves `c1` to `t4` (`c2` is removed and put back at 0), then undoes it (`item.remove`
/// and `item.restore`: the same pair over two ops). Ours (seen 0, base 2) ripple-inserts at
/// 0 on `t2`, before `c2`. Alice saw `c2` at 0, and nothing there changed: the judge passes,
/// and ours, placed at 0 below bob's records, commutes with them.
#[test]
fn ours_read_back_through_bobs_move_and_undo_stays_put() {
    let mut log = log_of(
        base4c(&shape(vec![vec![12], vec![12, 12], vec![]], true, true)),
        vec![("bob", vec![mv("c1", "t4", "0", InsertMode::Ripple)])],
    );
    let undo = log.inverses[0].clone();
    log.commit("bob", "u1", undo);
    assert_eq!(log.states[0], log.states[2]);
    let got = passed(
        &log,
        (0, 2),
        vec![put("t2", "0", "1/10", InsertMode::Ripple)],
    );
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

// ---- C: bob's change behind a ripple of alice's own, after his record ----

fn ripple_delete(item: &str) -> Op {
    ItemDelete {
        item: item.into(),
        mode: DeleteMode::Ripple,
    }
    .into()
}

pub(super) fn lift(item: &str) -> Op {
    ItemDelete {
        item: item.into(),
        mode: DeleteMode::Lift,
    }
    .into()
}

fn slide(item: &str, d: i64) -> Op {
    ItemSlide {
        item: item.into(),
        delta: frames(d),
        sides: None,
    }
    .into()
}

pub(super) fn trim(item: &str, edge: Edge, d: i64) -> Op {
    ItemTrim {
        item: item.into(),
        edge,
        delta: frames(d),
        mode: TrimMode::Overwrite,
        alone: false,
    }
    .into()
}

/// One track of `n` 12-frame items: `t2` (`which` 1) or `t4` (2).
pub(super) fn row(which: usize, n: usize) -> Project {
    let mut lens = vec![vec![], vec![], vec![]];
    lens[which] = vec![12; n];
    base4c(&shape(lens, false, false))
}

/// Placement seed 57. `t2`: `c1|c2|c3`. Bob moves `c1` to `t1` (lifted: `t2` keeps the gap);
/// then alice ripple-deletes `c2`, so in her frame `c3` follows `c1` directly. Ours (seen 0,
/// base 2) slides `c3` 2 frames left: in her frame it trims `c1`, at the base it moves `c3`
/// into the gap. Read past `c2`, which her record removed, `c3`'s neighbour below it is `c1`,
/// which bob moved: refused.
#[test]
fn a_neighbour_bob_moved_behind_our_own_ripple_refuses_a_slide() {
    let log = log_of(
        row(1, 3),
        vec![
            ("bob", vec![mv("c1", "t1", "0", InsertMode::Overwrite)]),
            ("alice", vec![ripple_delete("c2")]),
        ],
    );
    refused_case(&log, (0, 2), vec![slide("c3", -2)]);
    // A trim of `c3`'s start meets the same neighbour.
    refused_case(&log, (0, 2), vec![trim("c3", Edge::Start, -2)]);
}

/// Placement seed 198. `t4`: `c1|c2|c3`. Bob moves `c3` to `t1` (lifted); then alice
/// ripple-deletes `c2`, so in her frame `c3` follows `c1` at 2/5. Ours (seen 0, base 2)
/// overwrites 1/2 from 0 on `t4`: in her frame it covers `c1` and `c3`'s head, at the base
/// `c1` only. The span's end read back through her ripple is 9/10, so below it the span
/// reaches `c3`, which bob moved: refused. An overwrite ending exactly where her ripple closed
/// (`[0,2/5)`, its end read back before her removed range) covers `c1` only: it passes.
#[test]
fn an_item_bob_moved_behind_our_own_ripple_refuses_an_overwrite() {
    let log = log_of(
        row(2, 3),
        vec![
            ("bob", vec![mv("c3", "t1", "0", InsertMode::Overwrite)]),
            ("alice", vec![ripple_delete("c2")]),
        ],
    );
    refused_case(
        &log,
        (0, 2),
        vec![put("t4", "0", "1/2", InsertMode::Overwrite)],
    );
    let got = passed(
        &log,
        (0, 2),
        vec![put("t4", "0", "2/5", InsertMode::Overwrite)],
    );
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

/// Both in one transaction of ours: its earlier op's ripple is her frame for its later op.
#[test]
fn bobs_change_behind_an_earlier_op_of_ours_refuses_it() {
    let bob = |item: &str| vec![("bob", vec![mv(item, "t1", "0", InsertMode::Overwrite)])];
    let log = log_of(row(2, 3), bob("c3"));
    refused_case(
        &log,
        (0, 1),
        vec![
            ripple_delete("c2"),
            put("t4", "0", "1/2", InsertMode::Overwrite),
        ],
    );
    let log = log_of(row(1, 3), bob("c1"));
    refused_case(&log, (0, 1), vec![ripple_delete("c2"), slide("c3", -2)]);
}

/// `t2`: `c1|c2|c3|c4`. Bob lifts `c1` (to `t1`); alice ripple-moves `c2` past `c4`, so in
/// her frame `c3` follows `c1`. Ours slides `c3` left: refused, as for her ripple delete.
#[test]
fn a_neighbour_bob_moved_behind_our_own_same_track_move_refuses_a_slide() {
    let log = log_of(
        row(1, 4),
        vec![
            ("bob", vec![mv("c1", "t1", "0", InsertMode::Overwrite)]),
            ("alice", vec![mv("c2", "t2", "8/5", InsertMode::Ripple)]),
        ],
    );
    refused_case(&log, (0, 2), vec![slide("c3", -2)]);
}

/// Bob trims `c2`'s end; alice lifts `c2` and undoes it, so in her frame `c2` is back where
/// bob left it. Ours slides `c3` left, which meets `c2`'s end: refused, as without her
/// records (the control). Her lift took `c2` off, but her undo put it back: the neighbour
/// read does not pass over it.
#[test]
fn an_own_lift_and_undo_of_the_neighbour_hides_no_change() {
    let mut log = log_of(row(1, 3), vec![("bob", vec![trim("c2", Edge::End, -3)])]);
    refused_case(&log, (0, 1), vec![slide("c3", -2)]);
    log.commit("alice", "a1", vec![lift("c2")]);
    let undo = log.inverses[1].clone();
    log.commit("alice", "u2", undo);
    assert_eq!(log.states[3], log.states[1]);
    refused_case(&log, (0, 3), vec![slide("c3", -2)]);
}

/// The C cases are reachable as the runner reaches them: the oracle hoists alice's record
/// below bob's (it commutes, and passes the judge at `seen`, #702).
#[test]
fn cause_c_hoists_alices_record() {
    for (which, item) in [(1, ("c1", "c2")), (2, ("c3", "c2"))] {
        let log = log_of(
            row(which, 3),
            vec![
                ("bob", vec![mv(item.0, "t1", "0", InsertMode::Overwrite)]),
                ("alice", vec![ripple_delete(item.1)]),
            ],
        );
        take_gated();
        take_hoisted();
        take_linked();
        // A write the judge passes, past the end bob appended to on `t1`, drives the hoist.
        let ours = vec![put("t1", "5", "1/10", InsertMode::Ripple)];
        let _ = commutes_ops(&log, (0, 2), ours);
        assert_eq!((take_gated(), take_hoisted()), (0, 1), "{item:?}");
    }
}

// ---- C: the neighbour read's three conditions (design judge, 2026-11-25) ----

/// Asserts the oracle fails on `ours` were the judge to pass it.
fn oracle_fails(log: &Log, window: (usize, usize), ours: Vec<Op>) {
    let got = passed_commutes(log, window, ours).map_err(|e| e.to_string());
    assert!(got.as_ref().is_err_and(|e| e.contains(ORACLE)), "{got:?}");
}

/// Alice's record `undo` of her record `r`, committed by her.
fn undo_of(log: &mut Log, r: usize, tx_id: &str) {
    let undo = log.inverses[r].clone();
    log.commit("alice", tx_id, undo);
}

/// `t2`: `c1|c2|c3`. Bob trims `c2`'s end (a gap before `c3`); alice slides `c2` right, or
/// moves it within its place. In her frame `c2` is still `c3`'s neighbour, so ours, which
/// meets `c2`'s end, is refused (condition 3).
#[test]
fn an_own_slide_or_move_in_place_of_the_neighbour_hides_no_change() {
    for theirs in [
        slide("c2", 1),
        mv("c2", "t2", "13/30", InsertMode::Overwrite),
    ] {
        let log = log_of(
            row(1, 3),
            vec![
                ("bob", vec![trim("c2", Edge::End, -3)]),
                ("alice", vec![theirs.clone()]),
            ],
        );
        for ours in [trim("c3", Edge::Start, -2), slide("c3", -2)] {
            refused_case(&log, (0, 2), vec![ours]);
        }
    }
}

/// Alice trims `c2`'s end and slides it; bob trims its end; alice undoes her slide (internal
/// mode). Ours (seen 2, base 4) carves into `c2`: refused, and the oracle fails were it
/// passed.
#[test]
fn an_undo_of_an_own_slide_hides_no_change() {
    let mut log = log_of(
        row(1, 3),
        vec![
            ("alice", vec![trim("c2", Edge::End, -4)]),
            ("alice", vec![slide("c2", 1)]),
            ("bob", vec![trim("c2", Edge::End, -3)]),
        ],
    );
    let undo = log.inverses[1].clone();
    log.commit_in("alice", "u3", undo, fin_core::ApplyMode::Internal);
    let ours = vec![trim("c3", Edge::Start, -5)];
    refused_case(&log, (2, 4), ours.clone());
    oracle_fails(&log, (2, 4), ours);
}

/// `t2`: `c1|c2|c3|c4`. Bob trims `c2`'s end; alice slides `c2`, then ripple-deletes `c3`. In
/// her frame `c4` follows `c2`: ours, trimming `c4`'s start into it, is refused.
#[test]
fn an_own_slide_then_removal_between_hides_no_change() {
    let log = log_of(
        row(1, 4),
        vec![
            ("bob", vec![trim("c2", Edge::End, -3)]),
            ("alice", vec![slide("c2", 1)]),
            ("alice", vec![ripple_delete("c3")]),
        ],
    );
    refused_case(&log, (0, 3), vec![trim("c4", Edge::Start, -2)]);
}

/// Bob trims `c2`'s end; alice moves `c2` to `t1` and back to where it was. Ours meets `c2`:
/// refused, and the oracle fails were it passed.
#[test]
fn an_own_move_away_and_back_hides_no_change() {
    let log = log_of(
        row(1, 3),
        vec![
            ("bob", vec![trim("c2", Edge::End, -3)]),
            ("alice", vec![mv("c2", "t1", "5", InsertMode::Overwrite)]),
            ("alice", vec![mv("c2", "t2", "2/5", InsertMode::Overwrite)]),
        ],
    );
    let ours = vec![trim("c3", Edge::Start, -2)];
    refused_case(&log, (0, 3), ours.clone());
    oracle_fails(&log, (0, 3), ours);
}

/// `t2`: `c1|c2|c3|c4`. Bob moves `c2` to `t1`; alice ripple-moves `c3` to 0, so in her
/// frame (`c3|c1|c2|c4`) `c4` follows `c2`, which bob moved. Below her record the read
/// passes over `c3`, no longer beside `c4`, and meets his change. Ours slides `c4`: refused.
#[test]
fn an_own_move_away_from_beside_the_item_is_passed_over() {
    let log = log_of(
        row(1, 4),
        vec![
            ("bob", vec![mv("c2", "t1", "0", InsertMode::Overwrite)]),
            ("alice", vec![mv("c3", "t2", "0", InsertMode::Ripple)]),
        ],
    );
    refused_case(&log, (0, 2), vec![slide("c4", -2)]);
}

/// Bob moves `c1` to `t1`; alice ripple-moves `c2` past `c3`. In her frame `c3` starts the
/// track: ours slides it, refused.
#[test]
fn an_own_move_across_the_item_is_passed_over() {
    let log = log_of(
        row(1, 3),
        vec![
            ("bob", vec![mv("c1", "t1", "0", InsertMode::Overwrite)]),
            ("alice", vec![mv("c2", "t2", "6/5", InsertMode::Ripple)]),
        ],
    );
    refused_case(&log, (0, 2), vec![slide("c3", -2)]);
}

/// Alice moves `c2` to `t1`. Bob's trim of `c2`, which left `t2` in her frame, does not meet
/// ours' slide of `c3`: the judge passes it (her move does not commute with his trim, so the
/// oracle skips it). His move of `c1`, now `c3`'s neighbour in her frame, does: refused.
#[test]
fn an_own_move_to_another_track_is_passed_over() {
    let alice = ("alice", vec![mv("c2", "t1", "5", InsertMode::Overwrite)]);
    let ours = vec![slide("c3", -2)];
    let log = log_of(
        row(1, 3),
        vec![("bob", vec![trim("c2", Edge::End, -3)]), alice.clone()],
    );
    let got = passed(&log, (0, 2), ours.clone());
    assert!(got.is_ok(), "{got:?}");
    let log = log_of(
        row(1, 3),
        vec![
            ("bob", vec![mv("c1", "t1", "0", InsertMode::Overwrite)]),
            alice,
        ],
    );
    refused_case(&log, (0, 2), ours);
}

/// Bob moves `c2` off its place; alice removes it there and undoes that, so in her frame it is
/// `c3`'s neighbour again: ours meets it, refused. The same on four items, bob moving `c2`
/// along `t2` and alice lifting it and undoing.
#[test]
fn an_own_removal_and_undo_of_the_neighbour_hides_no_change() {
    let mut log = log_of(
        row(1, 3),
        vec![
            ("bob", vec![mv("c2", "t1", "0", InsertMode::Overwrite)]),
            ("alice", vec![ripple_delete("c2")]),
        ],
    );
    undo_of(&mut log, 1, "u2");
    refused_case(&log, (0, 3), vec![trim("c3", Edge::Start, -1)]);
    let mut log = log_of(
        row(1, 4),
        vec![
            ("bob", vec![mv("c2", "t2", "3", InsertMode::Overwrite)]),
            ("alice", vec![lift("c2")]),
        ],
    );
    undo_of(&mut log, 1, "u2");
    refused_case(&log, (0, 3), vec![trim("c3", Edge::Start, -1)]);
}

/// `t2`: `c1|c2|c3|c4`. Bob moves `c1` to `t1`; alice ripple-deletes `c2` and `c3`, in one
/// record and in two. In her frame `c4` follows `c1`: ours slides `c4`, refused.
#[test]
fn own_removals_beside_one_another_are_passed_over() {
    let bob = ("bob", vec![mv("c1", "t1", "0", InsertMode::Overwrite)]);
    let log = log_of(
        row(1, 4),
        vec![
            bob.clone(),
            ("alice", vec![ripple_delete("c2"), ripple_delete("c3")]),
        ],
    );
    refused_case(&log, (0, 2), vec![slide("c4", -2)]);
    let log = log_of(
        row(1, 4),
        vec![
            bob,
            ("alice", vec![ripple_delete("c2")]),
            ("alice", vec![ripple_delete("c3")]),
        ],
    );
    refused_case(&log, (0, 3), vec![slide("c4", -2)]);
}

/// Alice trims `c2`'s end, bob trims it again, alice lifts `c2` and undoes it, then puts an
/// item of hers between `c2` and `c3`. In her frame `c3`'s neighbour is her item, not `c2`:
/// ours' trim of `c3` meets nothing bob changed. It passed under the #723 rule; her undo is
/// never judged and lies above bob's record, so it is compared as his (#746): `c3`'s
/// neighbour differs across it, and ours is refused, naming the undo.
#[test]
fn an_own_item_between_hides_the_put_back_neighbour() {
    let mut log = log_of(
        row(1, 3),
        vec![
            ("alice", vec![trim("c2", Edge::End, -6)]),
            ("bob", vec![trim("c2", Edge::End, -3)]),
            ("alice", vec![lift("c2")]),
        ],
    );
    undo_of(&mut log, 2, "u3");
    log.commit(
        "alice",
        "a4",
        vec![put("t2", "7/10", "1/15", InsertMode::Overwrite)],
    );
    let all = log.judge(1, 5, vec![trim("c3", Edge::Start, -1)]);
    assert_eq!(one(all).2.as_deref(), Some("u3"));
    refused_case(&log, (1, 5), vec![trim("c3", Edge::Start, -1)]);
}

/// Bob trims `c2`'s end; ours slides `c2` and then trims `c3`'s start into it. Its earlier op
/// slid `c2` in place, so its later op still meets bob's change: both ops are named.
#[test]
fn an_earlier_op_sliding_the_neighbour_names_the_later_op_too() {
    let log = log_of(row(1, 3), vec![("bob", vec![trim("c2", Edge::End, -3)])]);
    let ours = vec![slide("c2", 1), trim("c3", Edge::Start, -2)];
    let all = log.judge(0, 1, ours).expect("a conflict");
    let ops: Vec<usize> = all.iter().map(|c| c.op_index).collect();
    assert_eq!(ops, [0, 1], "{all:?}");
}

/// An insert of ours' with id `id` (`put`, any id).
fn put_as(id: &str, track: &str, at: &str, len: &str, mode: InsertMode) -> Op {
    let Op::ItemInsert(mut i) = put(track, at, len, mode) else {
        unreachable!()
    };
    i.id = id.into();
    (*i).into()
}

/// `t2`: `c1|c2|c3|c4`. Bob (seen) trims `c3`'s start and end; bob (unseen) lifts `c3`. Ours
/// ripple-deletes `c2`, ripple-inserts `$z` at 4/5, then overwrites from 1/5 to 5/6, an end
/// inside `$z`. Read back through `$z`'s insert, the end collapses to its start (4/5), so the
/// span reaches `c3`, which bob lifted: op 2 is refused, not read as start plus length.
#[test]
fn a_span_end_inside_an_earlier_insert_of_ours_reads_its_edge() {
    let log = log_of(
        row(1, 4),
        vec![
            (
                "bob",
                vec![trim("c3", Edge::Start, 6), trim("c3", Edge::End, -3)],
            ),
            ("bob", vec![lift("c3")]),
        ],
    );
    let ours = vec![
        ripple_delete("c2"),
        put_as("$z", "t2", "4/5", "1/15", InsertMode::Ripple),
        put_as("$o", "t2", "1/5", "19/30", InsertMode::Overwrite),
    ];
    refused_case(&log, (1, 2), ours.clone());
    let all = log.judge(1, 2, ours).expect("a conflict");
    let op2 = all.iter().find(|c| c.op_index == 2).expect("op 2 refused");
    assert_eq!(
        (op2.reason.as_str(), op2.against_tx.as_deref()),
        (reasons::MOVED_SINCE_SEEN, Some("r1")),
        "{all:?}"
    );
}

/// `t2`: `c1|c2|c3`. Alice lifts `c1`; bob trims `c3`'s start; alice moves `c3` into the gap
/// at 0, before `c2`. In her frame `c3` is `c2`'s prev neighbour, so ours' trim of `c2`'s
/// start into `c3`'s end meets bob's trim (the judge before #723 refused it, reading `c3` on
/// the next side). Below her move `c3` lies on `c2`'s next side, where the read passes over it
/// and never meets it on the prev side; her-frame neighbour `c3` is read by its length there,
/// so bob's trim refuses ours. (Her move does not commute with his trim: the oracle skips it,
/// so the judge's verdict is asserted.)
#[test]
fn an_own_move_from_the_other_side_beside_the_item_is_read() {
    let log = log_of(
        row(1, 3),
        vec![
            ("alice", vec![lift("c1")]),
            ("bob", vec![trim("c3", Edge::Start, 3)]),
            ("alice", vec![mv("c3", "t2", "0", InsertMode::Overwrite)]),
        ],
    );
    assert_eq!(
        one(log.judge(1, 3, vec![trim("c2", Edge::Start, -3)])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("r1".into()))
    );
}

/// The wider form: `t2`: `c1|c2|c3|c4`. Alice lifts `c1`; bob trims `c4`'s start; alice moves
/// `c4`, two items away, into the gap before `c2`. Below her move nothing she took lies beside
/// `c2` (`c3` stays its next neighbour), so no item is passed over, yet in her frame `c4` is
/// `c2`'s prev neighbour: read by its extent wherever it lies, bob's trim of it refuses ours'
/// trim of `c2`'s start into it.
#[test]
fn an_own_move_from_far_away_beside_the_item_is_read() {
    let log = log_of(
        row(1, 4),
        vec![
            ("alice", vec![lift("c1")]),
            ("bob", vec![trim("c4", Edge::Start, 3)]),
            ("alice", vec![mv("c4", "t2", "0", InsertMode::Overwrite)]),
        ],
    );
    assert_eq!(
        one(log.judge(1, 3, vec![trim("c2", Edge::Start, -3)])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("r1".into()))
    );
}

/// The her-frame neighbours' lengths are read only where the read by position does not meet
/// them on that side: another author's change to a neighbour's far edge, which ours does not
/// meet, refuses nothing. `t2`: `c1|c2|c3`, no record of alice's. Bob trims `c1`'s start; ours
/// trims `c2`'s start (before the base, and after it, where the oracle has nothing before the
/// base to replay and skips). Bob trims `c3`'s end; ours trims `c2`'s end. Each passes.
#[test]
fn a_change_to_a_neighbours_far_edge_refuses_nothing() {
    let checked = |log: &Log, window: (usize, usize), ours: Op| {
        let got = passed(log, window, vec![ours]);
        assert!(matches!(got, Ok(Case::Checked)), "{window:?}: {got:?}");
    };
    let log = log_of(row(1, 3), vec![("bob", vec![trim("c1", Edge::Start, 3)])]);
    checked(&log, (0, 1), trim("c2", Edge::Start, 3));
    let got = passed(&log, (0, 0), vec![trim("c2", Edge::Start, 3)]);
    assert!(matches!(got, Ok(Case::Skipped)), "{got:?}");
    let log = log_of(row(1, 3), vec![("bob", vec![trim("c3", Edge::End, -3)])]);
    checked(&log, (0, 1), trim("c2", Edge::End, -3));
}

/// An item ours' earlier op makes is a her-frame neighbour by its placeholder, never by the id
/// its replay at the base takes, which an item of a lower state may hold. `t2`: `c1|c2|c3|c4`.
/// Alice lifts `c1`; bob trims `c4`'s end, then lifts `c4`, the highest id, so a new item at
/// the base takes `c4` again. Ours puts `$n` in the gap at 0, then trims `c2`'s start: `$n` is
/// `c2`'s prev neighbour in her frame, and bob's `c4`, at the far end, is nothing ours meets
/// (named `c4`, its trim would read as a length change of `$n`). It passes.
#[test]
fn a_new_item_of_ours_is_no_older_item_by_its_id() {
    let log = log_of(
        row(1, 4),
        vec![
            ("alice", vec![lift("c1")]),
            ("bob", vec![trim("c4", Edge::End, -3)]),
            ("bob", vec![lift("c4")]),
        ],
    );
    let ours = vec![
        put_as("$n", "t2", "0", "1/15", InsertMode::Overwrite),
        trim("c2", Edge::Start, -1),
    ];
    let got = passed(&log, (1, 3), ours);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

/// Below the record of alice's that made ours' item, the item does not exist, so its
/// neighbours are read there by position: the range ours sweeps and what abuts it
/// (`seen_sweep`, #789). `t2`: `c1|c2|c3`. Bob puts `$b` in a gap alice lifted and trims its
/// start; alice then puts `$a` right after it. Ours trims `$a`'s start, away from `$b`: bob's
/// `$b` now abuts it, where alice saw a gap. Refused, naming his put, as the neighbour read
/// refuses a new prev neighbour where the item exists (before #789 the judge passed it; her
/// `$a` does not commute with his trim, so the oracle skips it).
#[test]
fn below_the_record_that_made_ours_item_its_range_is_read() {
    let mut log = log_of(row(1, 3), vec![("alice", vec![lift("c2")])]);
    log.commit(
        "bob",
        "b1",
        vec![put_as("$b", "t2", "2/5", "1/5", InsertMode::Overwrite)],
    );
    let b = log.records[1].bindings["$b"].clone();
    log.commit("bob", "b2", vec![trim(&b, Edge::Start, 1)]);
    log.commit(
        "alice",
        "a2",
        vec![put_as("$a", "t2", "3/5", "1/5", InsertMode::Overwrite)],
    );
    let new = log.records[3].bindings["$a"].clone();
    assert_eq!(
        one(log.judge(1, 4, vec![trim(&new, Edge::Start, 2)])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// A her-frame neighbour's length is compared only where it exists on both sides of a record:
/// one another author's record makes is no length her move carries. `t2`: `c1|c2|c3`. Bob puts
/// `$b` at 0 on `t1`; alice moves `c3` right after it. Ours trims `c3`'s start, away from
/// `$b`: in her frame `$b` is `c3`'s prev neighbour, but below bob's record it does not exist.
/// It passes.
#[test]
fn a_neighbour_another_author_made_is_no_length_change() {
    let log = log_of(
        row(1, 3),
        vec![
            (
                "bob",
                vec![put_as("$b", "t1", "0", "2/5", InsertMode::Overwrite)],
            ),
            ("alice", vec![mv("c3", "t1", "2/5", InsertMode::Overwrite)]),
        ],
    );
    let got = passed(&log, (0, 2), vec![trim("c3", Edge::Start, 1)]);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

/// A neighbour alice moved, even back within its own place, carries another author's length
/// change on the prev side, where its facing end is its start plus its length. `t2`:
/// `c1|c2|c3`. Bob trims `c1`'s start; alice moves `c1` to 0, its own place, so in her frame
/// it is `[0, 2/5)` and ours' trim of `c2`'s start cuts into it; at the base it cuts nothing.
/// Below her record `c1` is still `c2`'s prev neighbour by position, but her move carried it:
/// its length is read, and bob's trim refuses ours. (The oracle skips it.)
#[test]
fn an_own_move_of_a_neighbour_in_its_place_carries_its_length() {
    let log = log_of(
        row(1, 3),
        vec![
            ("bob", vec![trim("c1", Edge::Start, 3)]),
            ("alice", vec![mv("c1", "t2", "0", InsertMode::Overwrite)]),
        ],
    );
    assert_eq!(
        one(log.judge(0, 2, vec![trim("c2", Edge::Start, -3)])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("r0".into()))
    );
}

/// The next-side mirror: bob trims `c3`'s end; alice moves `c3` to 9/10, a frame right of its
/// place. Her move sets its facing start, so bob's change to its length is nothing ours
/// meets: ours' trim of `c2`'s end passes.
#[test]
fn an_own_move_of_a_next_neighbour_carries_no_length() {
    let log = log_of(
        row(1, 3),
        vec![
            ("bob", vec![trim("c3", Edge::End, -3)]),
            ("alice", vec![mv("c3", "t2", "9/10", InsertMode::Overwrite)]),
        ],
    );
    assert_eq!(log.judge(0, 2, vec![trim("c2", Edge::End, 3)]), None);
}

/// A remove and put-back of another author's, the put-back shorter, is a length change of the
/// her-frame neighbour though no one record has it on both sides. `t2`: `c1|c2|c3|c4`. Alice
/// lifts `c1`; bob lifts `c4` and restores it at 3/10 long; alice moves `c4` to 0, before
/// `c2`. Ours trims `c2`'s start into it: refused.
#[test]
fn a_shorter_put_back_of_the_neighbour_is_a_length_change() {
    let mut log = log_of(
        row(1, 4),
        vec![("alice", vec![lift("c1")]), ("bob", vec![lift("c4")])],
    );
    let mut c4 = log.states[0].timelines[0]
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .find(|i| i.id == "c4")
        .unwrap()
        .clone();
    c4.duration = r("3/10");
    log.commit(
        "bob",
        "r2",
        vec![
            fin_core::ItemRestore {
                item: c4,
                track: "t2".into(),
                mode: DeleteMode::Lift,
            }
            .into(),
        ],
    );
    log.commit(
        "alice",
        "r3",
        vec![mv("c4", "t2", "0", InsertMode::Overwrite)],
    );
    assert!(
        log.judge(1, 4, vec![trim("c2", Edge::Start, -3)]).is_some(),
        "the judge passed it"
    );
}

/// The her-frame neighbours' lengths are read before the base only: after it the engine
/// rebases ours. `t2`: `c1|c2|c3|c4`; bob trims `c4`'s end after the base. Ours moves `c2`
/// after `c4`, then trims `c2`'s start, away from it: it passes.
#[test]
fn after_the_base_no_neighbour_length_is_read() {
    let log = log_of(row(1, 4), vec![("bob", vec![trim("c4", Edge::End, -3)])]);
    let ours = vec![
        mv("c2", "t2", "8/5", InsertMode::Overwrite),
        trim("c2", Edge::Start, 1),
    ];
    assert_eq!(log.judge(0, 0, ours), None);
}

/// An item ours makes and then moves beside ours' item is named by its placeholder: bob's trim
/// of `c3`, `c2`'s next neighbour, at its far edge refuses nothing. `t2`: `c1|c2|c3|c4`.
#[test]
fn a_new_item_of_ours_moved_beside_the_item_is_its_placeholder() {
    let log = log_of(
        row(1, 4),
        vec![
            ("alice", vec![lift("c1")]),
            ("bob", vec![trim("c3", Edge::End, -3)]),
        ],
    );
    let ours = vec![
        put_as("$n", "t2", "8/5", "1/15", InsertMode::Overwrite),
        mv("$n", "t2", "0", InsertMode::Overwrite),
        trim("c2", Edge::Start, -1),
    ];
    let got = passed(&log, (1, 2), ours);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

/// Only her `item.move` naming the neighbour sets its start; a lift and undo, or a slide, puts
/// it back or shifts it, so its facing end is where the read by position meets it, and
/// another author's change to its far edge refuses nothing. `t2`: `c1|c2|c3`. Bob trims `c2`'s
/// start; alice lifts `c2` and undoes it, or slides it left a frame. Ours trims `c3`'s start,
/// away from `c2`: after her slide it passes. Her undo is never judged and lies above bob's
/// record, so it is compared as his (#746): it puts `c2` back beside `c3`, and ours is
/// refused, naming it.
#[test]
fn a_neighbour_she_put_back_or_slid_carries_no_length() {
    for theirs in [vec![lift("c2")], vec![slide("c2", -1)]] {
        let mut log = log_of(
            row(1, 3),
            vec![
                ("bob", vec![trim("c2", Edge::Start, 3)]),
                ("alice", theirs.clone()),
            ],
        );
        if theirs.len() == 1 && matches!(theirs[0], Op::ItemDelete(_)) {
            undo_of(&mut log, 1, "u2");
        }
        let n = log.records.len();
        if n == 3 {
            let all = log.judge(0, n as u64, vec![trim("c3", Edge::Start, 1)]);
            assert_eq!(one(all).2.as_deref(), Some("u2"));
            continue;
        }
        let got = passed(&log, (0, n), vec![trim("c3", Edge::Start, 1)]);
        assert!(got.is_ok(), "{theirs:?}: {got:?}");
    }
}

/// `item.restore` of `id` as it was in `log`'s first state, `len` long, on `track` (lift).
fn restore_as(log: &Log, id: &str, track: &str, len: &str) -> Op {
    let mut item = log.states[0].timelines[0]
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .find(|i| i.id == id)
        .unwrap()
        .clone();
    item.duration = r(len);
    fin_core::ItemRestore {
        item,
        track: track.into(),
        mode: DeleteMode::Lift,
    }
    .into()
}

/// An `item.move` of any member of the neighbour's link group moves it by the named item's
/// delta, which another author's change to the group sets. `t1`: `c1`, linked with `c2` on
/// `t2`: `c2|c3|c4`. Bob trims `c2`'s start (the group with it); alice moves `c1` to 0, by
/// overwrite or by ripple, so `c2` is `[0, 2/5)` in her frame and `[0, 3/10)` at the base. Ours
/// trims `c3`'s start into `c2`: refused.
#[test]
fn a_move_of_the_neighbours_link_group_carries_its_length() {
    for mode in [InsertMode::Overwrite, InsertMode::Ripple] {
        let log = log_of(
            base4c(&shape(
                vec![vec![12], vec![12, 12, 12], vec![]],
                true,
                false,
            )),
            vec![
                ("bob", vec![trim("c2", Edge::Start, 3)]),
                ("alice", vec![mv("c1", "t1", "0", mode)]),
            ],
        );
        assert!(
            log.judge(0, 2, vec![trim("c3", Edge::Start, -3)]).is_some(),
            "{mode:?}: the judge passed it"
        );
    }
}

/// A shorter put-back of the neighbour by bob, as `a_shorter_put_back_…`, with an unrelated
/// record of alice's between his lift and his put-back: her record does not touch `c4`, so
/// what was read above it still stands below it. Refused.
#[test]
fn a_shorter_put_back_across_an_unrelated_record_of_hers_is_a_length_change() {
    let mut log = log_of(
        row(1, 4),
        vec![("alice", vec![lift("c1")]), ("bob", vec![lift("c4")])],
    );
    log.commit(
        "alice",
        "r2",
        vec![put_as("$a", "t1", "0", "1/5", InsertMode::Overwrite)],
    );
    let c4 = restore_as(&log, "c4", "t2", "3/10");
    log.commit("bob", "r3", vec![c4]);
    log.commit(
        "alice",
        "r4",
        vec![mv("c4", "t2", "0", InsertMode::Overwrite)],
    );
    assert!(
        log.judge(1, 5, vec![trim("c2", Edge::Start, -3)]).is_some(),
        "the judge passed it"
    );
}

/// What was read above a record of hers that names the neighbour is no reference below it: she
/// put `c4` back herself, at her own length, after bob lifted it. `t2`: `c1|c2|c3|c4`. Alice
/// lifts `c1`; bob lifts `c4`; alice restores `c4` 3/10 long; bob trims `c3`'s end (unrelated);
/// alice moves `c4` to 0. Ours trims `c2`'s start to meet `c4`'s end: in her frame and at the
/// base alike `c4` is her put-back. It passed under the #723 rule; a restore is an internal
/// apply, never judged, and lies above bob's lift, so it is compared as his (#746): ours then
/// meets his lift of `c4` and is refused. The reset still holds below a judged record of hers
/// (her move, which names `c4`).
#[test]
fn a_put_back_of_hers_resets_the_neighbours_length() {
    let mut log = log_of(
        row(1, 4),
        vec![("alice", vec![lift("c1")]), ("bob", vec![lift("c4")])],
    );
    let c4 = restore_as(&log, "c4", "t2", "3/10");
    log.commit("alice", "r2", vec![c4]);
    log.commit("bob", "r3", vec![trim("c3", Edge::End, -3)]);
    log.commit(
        "alice",
        "r4",
        vec![mv("c4", "t2", "0", InsertMode::Overwrite)],
    );
    let all = log.judge(1, 5, vec![trim("c2", Edge::Start, -3)]);
    assert_eq!(one(all).2.as_deref(), Some("r1"));
}
