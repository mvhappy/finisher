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

use super::*;
use crate::common::gen4c::{G, Shape, base4c};
use crate::common::moves::link;
use crate::common::{r, secs};
use crate::seen_support::{named, since};
use fin_core::rebase::reasons;
use fin_core::{ChangeKind, InsertMode, ItemBody, ItemInsert, ItemMove, Op, TransitionRemove};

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
