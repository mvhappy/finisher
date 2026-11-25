//! #726: what a refusal names when another author changed a transition at a cut ours meets.
//!
//! - **Through an item's cut transitions:** an item ours writes reads the transitions at its
//!   cuts with it (`seen_reads::entity`). Bob removes one; ours ripple-deletes, or carves, the
//!   item: `CHANGED_SINCE_SEEN` (owner ruling, 2026-11-25: the refusal stands at either end of
//!   the transition), whose `since.changes` name bob's change of the transition, not nothing.
//! - **Every position that differs:** an op names several positions (a move: where it lands
//!   and where its own shifts start, on other tracks). `since.changes` and `since.shifts` name
//!   what of the record met each of them, not the first one's track only.
//! - **The gaps the #723 review listed:** a mid-item position and a track-end position with a
//!   transition removed nearby.

use super::cases_723::{log_of, mv, passed, put, refused_case, shape, three, tr_remove};
use super::*;
use crate::common::gen4c::base4c;
use crate::seen_support::{named, since};
use fin_core::rebase::reasons;
use fin_core::{ChangeKind, DeleteMode, InsertMode, ItemDelete, Op, ParamSet, ParamValue};

fn delete(item: &str) -> Op {
    ItemDelete {
        item: item.into(),
        mode: DeleteMode::Ripple,
    }
    .into()
}

fn removed(id: &str) -> Vec<(String, ChangeKind)> {
    vec![(id.to_string(), ChangeKind::Removed)]
}

/// Bob removes `tr1` (`c1|c2`); ours ripple-deletes `c1`, then (another case) `c2`: each
/// prunes `tr1` below his record, so his removal no longer replays. Refused, naming it.
#[test]
fn a_transition_removed_at_a_deleted_items_cut_is_named() {
    let log = log_of(three(), vec![("bob", vec![tr_remove("tr1")])]);
    for item in ["c1", "c2"] {
        refused_case(&log, (0, 1), vec![delete(item)]);
        assert_eq!(
            named(
                log.judge(0, 1, vec![delete(item)]),
                reasons::CHANGED_SINCE_SEEN,
                "r0"
            ),
            removed("tr1"),
            "{item}"
        );
    }
}

/// A mid-item position: ours overwrites `[3/5, 4/5)`, inside `c2` to its end. Bob removed
/// `tr1`, at `c2`'s other cut. Ours carves `c2`, whose value holds the transitions at both its
/// cuts: refused by the entity (the owner's ruling covers either end), naming `tr1`. A
/// transition removed at a cut of no item ours writes (`tr2`, as ours carves `c1`'s tail
/// `[1/5, 2/5)`) passes.
#[test]
fn a_transition_removed_beside_a_mid_item_position() {
    let log = log_of(three(), vec![("bob", vec![tr_remove("tr1")])]);
    let ours = vec![put("t2", "3/5", "1/5", InsertMode::Overwrite)];
    refused_case(&log, (0, 1), ours.clone());
    assert_eq!(
        named(log.judge(0, 1, ours), reasons::CHANGED_SINCE_SEEN, "r0"),
        removed("tr1")
    );
    let other = log_of(three(), vec![("bob", vec![tr_remove("tr2")])]);
    let got = passed(
        &other,
        (0, 1),
        vec![put("t2", "1/5", "1/5", InsertMode::Overwrite)],
    );
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

/// A track-end position: bob removes `tr2` (`c2|c3`, the last cut). Ours ripple-inserts at the
/// track's end (`6/5`): nothing there changed, and it passes. Ours overwrites `[1, 7/5)`,
/// carving `c3`'s tail past the end: the transition at `c3`'s other cut changed, refused by
/// the entity, naming `tr2`.
#[test]
fn a_transition_removed_near_a_track_end_position() {
    let log = log_of(three(), vec![("bob", vec![tr_remove("tr2")])]);
    let got = passed(
        &log,
        (0, 1),
        vec![put("t2", "6/5", "1/5", InsertMode::Ripple)],
    );
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
    let ours = vec![put("t2", "1", "2/5", InsertMode::Overwrite)];
    refused_case(&log, (0, 1), ours.clone());
    assert_eq!(
        named(log.judge(0, 1, ours), reasons::CHANGED_SINCE_SEEN, "r0"),
        removed("tr2")
    );
}

/// `t1`: `c1|c2` with `tr1`; `t4`: `c3|c4` with `tr2`.
fn two_tracks() -> Project {
    base4c(&shape(
        vec![vec![12, 12], vec![], vec![12, 12]],
        false,
        true,
    ))
}

/// The ids and kinds a refusal's `since.changes` name, and the tracks of its `since.shifts`.
fn met(log: &Log, ours: Vec<Op>) -> (Vec<(String, ChangeKind)>, Vec<String>) {
    let all = log.judge(0, 1, ours).expect("a conflict");
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].reason, reasons::MOVED_SINCE_SEEN, "{all:?}");
    let s = since(&all[0]);
    let changes = s.changes.into_iter().map(|ch| (ch.id, ch.change)).collect();
    (changes, s.shifts.into_iter().map(|x| x.track).collect())
}

/// Ours ripple-moves `c1` from `t1` to the end of `t4`: it names where it lands on `t4`, then
/// where its shift on `t1` starts (`c1`'s end, the cut of `tr1`). Bob's one record ripple-
/// inserts `c5` at 0 on `t4` and removes `tr1`. The first position (on `t4`) moved by his
/// insert; the later one (on `t1`) lost its cut's transition: both are named.
#[test]
fn a_later_positions_changed_cut_is_named() {
    let log = log_of(
        two_tracks(),
        vec![(
            "bob",
            vec![tr_remove("tr1"), put("t4", "0", "1/5", InsertMode::Ripple)],
        )],
    );
    let ours = vec![mv("c1", "t4", "1", InsertMode::Ripple)];
    refused_case(&log, (0, 1), ours.clone());
    let (changes, shifts) = met(&log, ours);
    assert_eq!(
        changes,
        [
            ("tr1".to_string(), ChangeKind::Removed),
            ("c5".to_string(), ChangeKind::Added)
        ]
    );
    assert_eq!(shifts, ["t4"]);
}

/// The other way round: ours ripple-moves `c1` to the cut of `tr2` on `t4`, which bob removed,
/// and his one record also ripple-inserts `c5` at 0 on `t1`, which moved `c1` and where its
/// shift on `t1` starts. The later position's item change and shift are named too.
#[test]
fn a_later_positions_item_change_is_named() {
    let log = log_of(
        two_tracks(),
        vec![(
            "bob",
            vec![tr_remove("tr2"), put("t1", "0", "1/5", InsertMode::Ripple)],
        )],
    );
    let ours = vec![mv("c1", "t4", "2/5", InsertMode::Ripple)];
    refused_case(&log, (0, 1), ours.clone());
    let (changes, shifts) = met(&log, ours);
    assert_eq!(
        changes,
        [
            ("tr2".to_string(), ChangeKind::Removed),
            ("c5".to_string(), ChangeKind::Added)
        ]
    );
    assert_eq!(shifts, ["t1"]);
}

/// Review of #726: an op that only uses an item (an effect's param set) reads its existence,
/// not the transitions at its cuts. Bob removes `tr1` at `c1`'s cut; ours sets a param of
/// `c1`'s effect: passes, as before #726.
#[test]
fn a_use_of_an_item_does_not_read_its_cut_transitions() {
    let mut s = shape(vec![vec![12, 12], vec![], vec![]], false, true);
    s.effects = true;
    let log = log_of(base4c(&s), vec![("bob", vec![tr_remove("tr1")])]);
    let ours: Vec<Op> = vec![
        ParamSet {
            item: "c1".into(),
            path: "effects.fx2.exposure".into(),
            value: Some(ParamValue::Number(0.5)),
        }
        .into(),
    ];
    passed(&log, (0, 1), ours).expect("commutes");
}

/// #726's issue: a ripple move to the cut whose transition bob removed. His removal after the
/// base, which ours' footprint names at the base, is `REMOVED`; before it, `MOVED_SINCE_SEEN`.
#[test]
fn a_ripple_move_to_a_cut_whose_transition_was_removed() {
    let log = log_of(three(), vec![("bob", vec![tr_remove("tr1")])]);
    let ours = vec![mv("c3", "t2", "2/5", InsertMode::Ripple)];
    let after = log.judge(0, 0, ours.clone()).expect("a conflict");
    assert_eq!(after[0].reason, reasons::REMOVED, "{after:?}");
    let before = log.judge(0, 1, ours).expect("a conflict");
    assert_eq!(before[0].reason, reasons::MOVED_SINCE_SEEN, "{before:?}");
}
