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
//!   the oracle's (`unshifted`), now skip such a pair of one record on one track. A rule
//!   counting only what a record changes overall was rejected as unsound (design judge,
//!   2026-11-25).
//! - **C, ours' author's own frame (placement 57, 198):** a record of bob's changes an item
//!   that ours meets only in alice's frame, after her own later ripple closed the range that
//!   lay between. A slide's neighbours were read by id in the branch's states, where they still
//!   saw the item she removed; an overwrite's span had its start mapped back through her
//!   shifts, not its end. Her write then meant something other than what she saw. The span's
//!   end is now a position of its own, mapped back with `Assoc::Before` through her records and
//!   ours' earlier ops; below a record of hers, or an earlier op of ours, the neighbour read
//!   passes over an item that record removed or moved off its place, unless a later one of
//!   hers put it back (`seen_frame`). A plain "skip what her later records took off the track"
//!   was rejected: it re-opens #714.

use super::*;
use crate::common::gen4c::frames;
use crate::common::gen4c::{G, Shape, base4c};
use crate::common::moves::link;
use crate::common::{r, secs};
use crate::seen_support::{named, since};
use fin_core::rebase::reasons;
use fin_core::{
    ChangeKind, DeleteMode, Edge, InsertMode, ItemBody, ItemDelete, ItemInsert, ItemMove,
    ItemSlide, ItemTrim, Op, TransitionRemove, TrimMode,
};

fn shape(lens: Vec<Vec<i64>>, linked: bool, transitions: bool) -> Shape {
    Shape {
        lens,
        linked,
        transitions,
        captions: 0,
        effects: false,
        pinned: false,
    }
}

fn tr_remove(id: &str) -> Op {
    TransitionRemove {
        transition: id.into(),
    }
    .into()
}

fn mv(item: &str, track: &str, at: &str, mode: InsertMode) -> Op {
    ItemMove {
        item: item.into(),
        track: track.into(),
        at: r(at),
        mode,
    }
    .into()
}

fn put(track: &str, at: &str, len: &str, mode: InsertMode) -> Op {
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
fn log_of(p: Project, records: Vec<(&str, Vec<Op>)>) -> Log {
    let mut log = Log::new(p);
    for (i, (author, ops)) in records.into_iter().enumerate() {
        log.commit(author, &format!("r{i}"), ops);
    }
    log
}

/// What the oracle says of `ours`, judged with `seen` and planned at `base`, asserting the
/// judge passes it.
fn passed(log: &Log, (seen, base): (usize, usize), ours: Vec<Op>) -> Result<Case, String> {
    assert_eq!(log.judge(seen as u64, base as u64, ours.clone()), None);
    commutes_ops(log, (seen, base), ours).map_err(|e| e.to_string())
}

/// Asserts the judge refuses `ours` (judged with `seen`, planned at `base`), and the oracle
/// finds it refused.
fn refused_case(log: &Log, (seen, base): (usize, usize), ours: Vec<Op>) {
    let got = commutes_ops(log, (seen, base), ours.clone()).map_err(|e| e.to_string());
    assert!(matches!(got, Ok(Case::Refused)), "{got:?}");
    assert!(log.judge(seen as u64, base as u64, ours).is_some());
}

// ---- A: a transition bob removed at the cut ours places at ----

/// `t2`: `c1|c2|c3` (`[0,2/5)`, `[2/5,4/5)`, `[4/5,6/5)`), `tr1` at `c1|c2`, `tr2` at
/// `c2|c3`.
fn three() -> Project {
    base4c(&shape(vec![vec![], vec![12, 12, 12], vec![]], false, true))
}

/// Mixed seed 152. `t2`: `c1|c2` with `tr1` at the cut. Bob removes `tr1`; ours (seen 0,
/// base 1) ripple-inserts at the cut, which in alice's frame prunes `tr1`. Below bob's record
/// ours prunes `tr1` and his removal no longer replays: refused, as for the item #702 ruled
/// on. The contrast: bob changes `tr1` instead; it is still there at the base, ours prunes
/// it, and the judge refuses by the entity.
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
    assert!(changed.judge(0, 1, ours.clone()).is_some());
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

fn lift(item: &str) -> Op {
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

fn trim(item: &str, edge: Edge, d: i64) -> Op {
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
fn row(which: usize, n: usize) -> Project {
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
