//! The seen-rev judgment's addresses (arch D41, #303; `rebase::seen`): before the base the
//! positions, the track end and the list slots a write names are read in each op's own frame;
//! after the base the engine's rebase is the oracle (`remap_conflict`, in `seen_rev.rs`).

use crate::common;
use crate::seen_support;

use common::moves::{link, move_to, slide, with_v2};
use common::*;
use fin_core::rebase::{Conflict, reasons, remap_conflict};
use fin_core::{
    ApplyMode, ChangeKind, Edge, InsertMode, ItemMove, ItemSplit, MemIds, Op, Shift, TrackAdd,
    TrackKind, TrackMove, apply_tx, apply_tx_mode, rebase_tx,
};
use seen_support::*;

// ---- positions before the base ----

/// #350: alice read the branch at rev 0 and writes at 5 s planned at rev 1, after bob's 3 s
/// ripple insert at 0: what she saw at 5 s is at 8 s now.
#[test]
fn overwrite_at_5s_after_a_ripple_insert_is_moved() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 0, 3)]);
    let all = log.judge(0, 1, vec![overwrite("$x", 5, 8)]);
    let c = &all.clone().unwrap()[0];
    assert_eq!(
        one(all),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
    let s = since(c);
    assert_eq!((s.rev, s.author.as_str()), (1, "bob"));
    assert_eq!(
        s.shifts,
        [Shift {
            track: "t1".into(),
            from: secs(0),
            by: secs(3),
            op: 0,
        }]
    );
}

/// After the base the engine is the oracle for positions: the judgment reads none there, and
/// the rebased ops differ from the sent ones, which `remap_conflict` refuses whoever moved
/// them. The item the overwrite cuts is an entity it writes, which bob's ripple moved: the
/// judgment names that (its `since.shifts`: the ripple).
#[test]
fn shift_after_base_is_moved_too() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 0, 3)]);
    let ops = vec![overwrite("$x", 5, 5)];
    let all = log.judge(0, 0, ops.clone());
    let s = since(&all.clone().expect("a conflict")[0]);
    assert_eq!(
        one(all),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
    assert_eq!(s.shifts.len(), 1, "{s:?}");
    let t = mine("alice", "tx-mine", 0, ops);
    let (base, head) = (&log.states[0], log.head());
    let rb = rebase_tx(base, head, &t, &log.records, &mut MemIds::after(head)).unwrap();
    let all = remap_conflict(&t.tx_id, &t.ops, &rb.tx.ops, &log.records).unwrap();
    let c = all.first();
    assert_eq!(
        (c.op_index, c.reason.as_str(), c.against_tx.as_deref()),
        (0, reasons::MOVED_SINCE_SEEN, Some("b1"))
    );
    assert_eq!(since(c).author, "bob");
    // The same ops unmoved are no remap.
    assert!(remap_conflict(&t.tx_id, &t.ops, &t.ops, &log.records).is_none());
    // `Rebased.own` is the tx's diff at its base.
    let at_base = apply_tx(base, &t, &mut MemIds::after(base)).unwrap();
    assert_eq!(rb.own, at_base.diff);
}

#[test]
fn shift_behind_the_position_passes() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![trim("c2", Edge::End, secs(-2))]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 10, 2)]), None);
}

#[test]
fn append_after_another_append_passes() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 10, 5)]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 15, 5)]), None);
    log.commit("carol", "k1", vec![ins("$z", 15, 5)]);
    assert_eq!(log.judge(0, 2, vec![ins("$x", 20, 5)]), None);
    // An append with no shift (an overwrite at the end) passes too.
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![overwrite("$y", 10, 5)]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 15, 5)]), None);
}

/// A ripple earlier on the track moves the end an append was written for (decided: a
/// relative address resolved at the head is refused then, one read and a retry).
#[test]
fn ripple_before_an_append_is_moved() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 0, 3)]);
    assert_eq!(
        one(log.judge(0, 1, vec![ins("$x", 13, 5)])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// `rebase_anchors.rs`' `end_anchor_follows_a_shiftless_slide` before the base: the end alice
/// saw (30) is 28 now, with no shift.
#[test]
fn shiftless_slide_before_base_changes_the_anchor() {
    let mut log = Log::new(with_v2(with_clips(&[10, 10, 10])));
    log.commit("bob", "b1", vec![slide("c3", secs(-2))]);
    assert_eq!(
        one(log.judge(0, 1, vec![ins("$x", 28, 1)])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// Op 1 names a position after op 0's ripple insert: it is read back through op 0 first.
#[test]
fn second_op_position_is_read_in_its_own_frame() {
    // c1 [0,5) c2 [5,10) c3 [10,20); bob inserts 3 s at 10: c3 at [13,23).
    let mut log = Log::new(with_clips(&[5, 5, 10]));
    log.commit("bob", "b1", vec![ins("$y", 10, 3)]);
    // Op 1 at 11 (c2's start after op 0) is 5 at the base: before bob's insert.
    let ops = vec![ins("$x", 0, 6), ins("$z", 11, 1)];
    assert_eq!(log.judge(0, 1, ops), None);
    // At 19 (c3's start after op 0) it is 13 at the base, which bob's insert moved.
    let all = log
        .judge(0, 1, vec![ins("$x", 0, 6), ins("$z", 19, 1)])
        .unwrap();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(
        (all[0].op_index, all[0].against_tx.as_deref()),
        (1, Some("b1"))
    );
}

#[test]
fn slot_in_a_list_another_author_reordered() {
    let mut log = Log::new(with_v2(with_clips(&[10])));
    let moved: Op = TrackMove {
        track: "t3".into(),
        index: 0,
    }
    .into();
    log.commit("bob", "b1", vec![moved]);
    let add: Op = TrackAdd {
        id: "$t".into(),
        timeline: "tl1".into(),
        kind: TrackKind::Video,
        index: Some(1),
        name: None,
    }
    .into();
    assert_eq!(
        one(log.judge(0, 1, vec![add])),
        (0, reasons::SAME_PARAM.into(), Some("b1".into()))
    );
}

// ---- the track end before the base ----
//
// Alice appends at the end, resolved at the head (her base); another author's record before
// it moved the end she saw at `seenRev` with no shift.

/// The one conflict of `all` (op 0, the end moved, record `rec`) and what its `since.changes`
/// name.
fn end_moved(all: Option<Vec<Conflict>>, rec: &str) -> Vec<(String, ChangeKind)> {
    named(all, reasons::MOVED_SINCE_SEEN, rec)
}

/// c1 [0,10) c2 [10,20); bob lifts c2: the end alice saw (20) is 10 now, with no shift.
#[test]
fn shiftless_removal_of_the_last_item_moves_the_end() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![lift("c2")]);
    for op in [ins("$x", 10, 5), overwrite("$x", 10, 5)] {
        let got = end_moved(log.judge(0, 1, vec![op]), "b1");
        assert_eq!(got, [("c2".into(), ChangeKind::Removed)]);
    }
    // Read after it: nothing to judge.
    assert_eq!(log.judge(1, 1, vec![ins("$x", 10, 5)]), None);
    // Its own lift only moves the frame.
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("alice", "a1", vec![lift("c2")]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 10, 5)]), None);
}

/// c1 [0,12) c2 [12,41); bob lifts c2. Ours, from before his lift, moves c1 to 13, overwriting:
/// where alice read it, inside c2. Alice's own lift of c1 and its undo since (the put-back onto
/// the track bob's and her lifts emptied, an append in form) hide nothing: her records map ours'
/// place back through their shifts only, so bob's lift is compared at 13 (#714).
#[test]
fn an_own_delete_and_its_undo_hide_no_change_at_our_place() {
    let ours = || vec![move_to("c1", "t1", secs(13), InsertMode::Overwrite)];
    // The control: the same write without alice's records.
    let mut log = Log::new(with_clips(&[12, 29]));
    log.commit("bob", "b1", vec![lift("c2")]);
    let got = end_moved(log.judge(0, 1, ours()), "b1");
    assert!(got.contains(&("c2".into(), ChangeKind::Removed)), "{got:?}");
    log.commit("alice", "a1", vec![lift("c1")]);
    let undo = log.inverses[1].clone();
    log.commit("alice", "a2", undo);
    assert_eq!(log.states[3].timelines[0].tracks[0].items[0].start, secs(0));
    let got = end_moved(log.judge(0, 3, ours()), "b1");
    assert!(got.contains(&("c2".into(), ChangeKind::Removed)), "{got:?}");
}

/// The linked form of the above: v [0,12) on `t1` is linked with s [0,12) on `t2`, which w
/// [12,41) follows; bob lifts w. Ours, from before his lift, moves v to 13, overwriting: its
/// member s goes to [13,25) on `t2`, inside w where alice read it. Alice's own lift of s and its
/// undo since (a put-back onto the track bob's and her lifts emptied) hide nothing at the
/// member's place either (#714).
#[test]
fn an_own_delete_and_its_undo_hide_no_change_at_our_linked_place() {
    let made = apply(
        &project(),
        vec![
            av_asset("$a", secs(100)),
            insert("$v", "t1", secs(0), "$a", secs(0), secs(12)),
            insert("$s", "t2", secs(0), "$a", secs(0), secs(12)),
            insert("$w", "t2", secs(12), "$a", secs(0), secs(29)),
            link(&["$v", "$s"], "$lk"),
        ],
    );
    let id = |k: &str| made.bindings[k].clone();
    let ours = || vec![move_to(&id("$v"), "t1", secs(13), InsertMode::Overwrite)];
    // The control: the same write without alice's records.
    let mut log = Log::new(made.project.clone());
    log.commit("bob", "b1", vec![lift(&id("$w"))]);
    let got = end_moved(log.judge(0, 1, ours()), "b1");
    assert!(got.contains(&(id("$w"), ChangeKind::Removed)), "{got:?}");
    log.commit("alice", "a1", vec![lift(&id("$s"))]);
    let undo = log.inverses[1].clone();
    log.commit("alice", "a2", undo);
    assert_eq!(log.states[3], log.states[1], "her lift and its undo");
    let got = end_moved(log.judge(0, 3, ours()), "b1");
    assert!(got.contains(&(id("$w"), ChangeKind::Removed)), "{got:?}");
}

/// The last item lifted leaves the track empty: the position has an `empty` anchor.
#[test]
fn shiftless_removal_of_the_only_item_moves_the_end() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![lift("c1")]);
    let got = end_moved(log.judge(0, 1, vec![ins("$x", 0, 5)]), "b1");
    assert_eq!(got, [("c1".into(), ChangeKind::Removed)]);
}

/// Bob's strict trim takes the end from 20 to 16, carol appends after it: the end alice
/// reads at her base is carol's new item, and the trim is what moved the one she saw.
#[test]
fn shiftless_trim_of_the_last_item_then_an_append_moves_the_end() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![strict_trim("c2", Edge::End, -4)]);
    // The trimmed item is the end at the base: its edge is the anchor.
    let got = end_moved(log.judge(0, 1, vec![ins("$x", 16, 5)]), "b1");
    assert_eq!(got, [("c2".into(), ChangeKind::Updated)]);
    log.commit("carol", "k1", vec![overwrite("$y", 16, 5)]);
    let got = end_moved(log.judge(0, 2, vec![ins("$x", 21, 5)]), "b1");
    assert_eq!(got, [("c2".into(), ChangeKind::Updated)]);
    // Seen after the trim: carol's append alone passes.
    assert_eq!(log.judge(1, 2, vec![ins("$x", 21, 5)]), None);
}

/// A strict trim of an item an unchanged one follows never moved the end.
#[test]
fn shiftless_trim_before_the_last_item_passes() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![strict_trim("c1", Edge::End, -4)]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 20, 5)]), None);
}

/// Bob moves the last item to another track: the end of t1 is c1's now.
#[test]
fn last_item_moved_away_moves_the_end() {
    let mut log = Log::new(with_v2(with_clips(&[10, 10])));
    let moved: Op = ItemMove {
        item: "c2".into(),
        track: "t3".into(),
        at: secs(0),
        mode: InsertMode::Overwrite,
    }
    .into();
    log.commit("bob", "b1", vec![moved]);
    let got = end_moved(log.judge(0, 1, vec![ins("$x", 10, 5)]), "b1");
    assert!(got.iter().any(|(id, _)| id == "c2"), "{got:?}");
}

/// Bob replaces the last item in one record (a lift, then a longer item where it was): the
/// end alice reads is bob's new item, and the one she saw is gone.
#[test]
fn last_item_replaced_moves_the_end() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![lift("c2"), overwrite("$y", 10, 15)]);
    let got = end_moved(log.judge(0, 1, vec![ins("$x", 25, 5)]), "b1");
    assert!(got.contains(&("c2".into(), ChangeKind::Removed)), "{got:?}");
}

/// Several records: bob lifts the last item, then appends; the lift is the record named.
/// After alice's own lift, bob's append alone passes.
#[test]
fn end_moved_by_an_earlier_record_of_the_window_is_named() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![lift("c2")]);
    log.commit("bob", "b2", vec![overwrite("$y", 10, 5)]);
    let got = end_moved(log.judge(0, 2, vec![ins("$x", 15, 5)]), "b1");
    assert_eq!(got, [("c2".into(), ChangeKind::Removed)]);
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("alice", "a1", vec![lift("c2")]);
    log.commit("bob", "b1", vec![overwrite("$y", 10, 5)]);
    assert_eq!(log.judge(0, 2, vec![ins("$x", 15, 5)]), None);
}

/// A lift before the last item leaves the end where it was: an append there passes (the diff
/// judgment, without the extent the lift had, refused it).
#[test]
fn lift_before_the_last_item_passes() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![lift("c1")]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 20, 5)]), None);
}

// ---- review fixes (#303 Task 2) ----

/// An effect added to the last clip leaves its time: an append at the end it had passes.
#[test]
fn effect_added_to_the_last_clip_is_no_move_of_the_end() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![blur("c2", "$b")]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 20, 5)]), None);
}

/// A split keeps the left part's start: an insert at it passes.
#[test]
fn split_is_no_move_of_the_start() {
    let mut log = Log::new(with_clips(&[10]));
    let split: Op = ItemSplit {
        item: "c1".into(),
        offset: secs(5),
        id: "$r".into(),
    }
    .into();
    log.commit("bob", "b1", vec![split]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 0, 3)]), None);
}

/// c1 [0,10) from source 10, the last item; bob's ripple trim of its start grows it to 12 and
/// records a shift ending at the new end. No item was added there: an append is moved.
#[test]
fn ripple_start_trim_of_the_last_item_is_no_append() {
    let mut log = Log::new(with_sourced(&[(10, 10)]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(-2))]);
    assert_eq!(
        one(log.judge(0, 1, vec![ins("$x", 12, 5)])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// The track ends at 10: bob ripple-appends to 15, carol overwrite-appends to 20 (and the
/// other order); an append at 20 is an append after appends.
#[test]
fn mixed_appends_pass() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 10, 5)]);
    log.commit("carol", "k1", vec![overwrite("$z", 15, 5)]);
    assert_eq!(log.judge(0, 2, vec![ins("$x", 20, 5)]), None);
    let mut log = Log::new(with_clips(&[10]));
    log.commit("carol", "k1", vec![overwrite("$z", 10, 5)]);
    log.commit("bob", "b1", vec![ins("$y", 15, 5)]);
    assert_eq!(log.judge(0, 2, vec![ins("$x", 20, 5)]), None);
}

/// c1 [0,5) c2 [10,15); bob ripple-inserts [5,8), alice lifts it. Alice's next write, from a
/// cursor before bob's insert, names 5 s: bob's range was deleted there, the time is the same.
#[test]
fn deleted_address_at_the_same_time_is_moved() {
    let p = apply(&with_clips(&[5]), vec![overwrite("$c", 10, 5)]).project;
    let mut log = Log::new(p);
    log.commit("bob", "b1", vec![ins("$y", 5, 3)]);
    let y = log.records[0].bindings["$y"].clone();
    log.commit("alice", "a1", vec![lift(&y)]);
    assert_eq!(
        one(log.judge(0, 2, vec![overwrite("$x", 5, 1)])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
    // Just before bob's range: untouched.
    assert_eq!(log.judge(0, 2, vec![overwrite("$x", 4, 1)]), None);
}

/// An internal batch made only of client op variants (a literal-id `asset.add` and an
/// insert) is read in the mode the store applied it in (`Window::mode`).
#[test]
fn window_mode_is_the_apply_mode() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 0, 3)]);
    let t = mine(
        "alice",
        "tx-mine",
        1,
        vec![av_asset("a9", secs(10)), ins("$x", 13, 2)],
    );
    let frame = &log.states[1];
    let own = apply_tx_mode(frame, &t, &mut MemIds::after(frame), ApplyMode::Internal)
        .unwrap()
        .diff;
    let mut w = log.window(0, 1);
    w.mode = Some(ApplyMode::Internal);
    let all = log.judged(&t, &own, &w).unwrap().unwrap();
    assert_eq!(
        (all[0].op_index, all[0].reason.as_str()),
        (1, reasons::MOVED_SINCE_SEEN)
    );
}

// ---- the gaps of the diff-based judgment (#303 Task 2, last review) ----

/// c1 [0,10) c2 [10,20) c3 [20,30); bob lifts c2: an insert at 10 was written at c2's start,
/// which is a gap now.
#[test]
fn lift_then_an_insert_at_the_old_start_is_moved() {
    let mut log = Log::new(with_clips(&[10, 10, 10]));
    log.commit("bob", "b1", vec![lift("c2")]);
    assert_eq!(
        one(log.judge(0, 1, vec![ins("$x", 10, 5)])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// Bob's ripple insert at 0 moves c2 to [13,23): alice's delete of c2 was written for the c2
/// at [10,20).
#[test]
fn ripple_then_a_stale_delete_is_changed() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![ins("$y", 0, 3)]);
    assert_eq!(
        one(log.judge(0, 1, vec![delete("c2")])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

fn radius(v: f64) -> Op {
    fin_core::ParamSet {
        item: "c1".into(),
        path: RADIUS.into(),
        value: Some(fin_core::ParamValue::Number(v)),
    }
    .into()
}

/// c1 holds blur `fx1` and `fx2`. Bob splits c1 (its right part takes a copy of the effects)
/// or lifts it after alice's base: her edits of its effects were written for the c1 she saw.
#[test]
fn split_or_lift_of_the_container_then_an_effect_edit() {
    let p = apply(&with_fx(&[]), vec![blur("c1", "$e")]).project;
    let split: Op = ItemSplit {
        item: "c1".into(),
        offset: secs(4),
        id: "$r".into(),
    }
    .into();
    let moved: Op = fin_core::EffectMove {
        item: "c1".into(),
        effect: "fx2".into(),
        to: 0,
    }
    .into();
    for op in [radius(3.0), moved] {
        let mut log = Log::new(p.clone());
        log.commit("bob", "b1", vec![split.clone()]);
        assert_eq!(
            one(log.judge(0, 1, vec![op.clone()])),
            (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
        );
        let mut log = Log::new(p.clone());
        log.commit("bob", "b1", vec![lift("c1")]);
        // The effect went with its item: `since` names the item's removal.
        let got = named(log.judge(0, 0, vec![op]), reasons::REMOVED, "b1");
        assert_eq!(got, [("c1".into(), ChangeKind::Removed)]);
    }
}

/// Keys at 3 and 5; after alice's base bob trims 2 s from c1's start: the key she named at 3
/// is at 1, and the one at 3 is the one she saw at 5.
#[test]
fn time_form_key_moved_after_the_base_is_refused() {
    let mut log = Log::new(with_fx(&[3, 5]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(2))]);
    let unkey: Op = fin_core::KeyframeRemove::timed("c1", RADIUS, secs(3)).into();
    let (op, _, rec) = one(log.judge(0, 0, vec![unkey]));
    assert_eq!((op, rec.as_deref()), (0, Some("b1")));
}

/// The track ends at 10; bob, in one record, ripple-appends [10,15) and overwrite-appends
/// [15,20): an append at 20 is an append after appends.
#[test]
fn mixed_appends_in_one_record_pass() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 10, 5), overwrite("$z", 15, 5)]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 20, 5)]), None);
}

// ---- review of the state judgment (#303 Task 2) ----

/// Decided (plan Task 3, review fix 1): after the base the identity rule holds. Bob appends
/// after alice's base; the engine carries her stale append past his, so `remap_conflict`
/// refuses it (a re-read and a retry), though the judgment itself passes it.
#[test]
fn append_raced_after_the_base_is_refused_by_the_identity_rule() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 10, 5)]);
    let ops = vec![ins("$x", 10, 5)];
    assert_eq!(log.judge(0, 0, ops.clone()), None);
    let t = mine("alice", "tx-mine", 0, ops);
    let (base, head) = (&log.states[0], log.head());
    let sent = fin_core::canonicalize(base, &t).unwrap();
    let rb = rebase_tx(base, head, &t, &log.records, &mut MemIds::after(head)).unwrap();
    let all = remap_conflict(&t.tx_id, &sent.ops, &rb.tx.ops, &log.records).unwrap();
    let c = all.first();
    assert_eq!(
        (c.op_index, c.reason.as_str(), c.against_tx.as_deref()),
        (0, reasons::MOVED_SINCE_SEEN, Some("b1"))
    );
}

/// c1 [0,3) c2 [3,13); bob appends [13,18); alice ripple-moves c1 to 18, the end she reads.
/// Her move's own shifts start where its close left them: read in her op's input frame they
/// are the end bob appended past, which passes.
#[test]
fn ripple_move_to_the_end_after_an_append_passes() {
    let mut log = Log::new(with_clips(&[3, 10]));
    log.commit("bob", "b1", vec![ins("$y", 13, 5)]);
    let moved: Op = ItemMove {
        item: "c1".into(),
        track: "t1".into(),
        at: secs(18),
        mode: InsertMode::Ripple,
    }
    .into();
    assert_eq!(log.judge(0, 1, vec![moved]), None);
}

/// t3 holds a clip at [10,20); bob overwrites [5,8) on it. Alice shortens c1 to 4 s, then
/// overwrite-moves it to t3 at 0: in its own frame the move covers [0,4), and bob's clip is
/// not under it (read at the base, with c1's 10 s, it would be).
#[test]
fn overwrite_span_is_read_in_the_op_frame() {
    let on_t3 = |id: &str, at: i64, len: i64| -> Op {
        fin_core::ItemInsert {
            id: id.into(),
            track: "t3".into(),
            at: secs(at),
            duration: secs(len),
            mode: InsertMode::Overwrite,
            body: fin_core::ItemBody::Clip {
                asset: "a1".into(),
                source_in: secs(0),
                speed: secs(1),
            },
        }
        .into()
    };
    let p = apply(&with_v2(with_clips(&[10])), vec![on_t3("$z", 10, 10)]).project;
    let mut log = Log::new(p);
    log.commit("bob", "b1", vec![on_t3("$y", 5, 3)]);
    let moved: Op = ItemMove {
        item: "c1".into(),
        track: "t3".into(),
        at: secs(0),
        mode: InsertMode::Overwrite,
    }
    .into();
    let ops = vec![trim("c1", Edge::End, secs(-6)), moved.clone()];
    assert_eq!(log.judge(0, 1, ops), None);
    // Unshortened, the move covers bob's clip.
    let (op, reason, _) = one(log.judge(0, 1, vec![moved]));
    assert_eq!((op, reason.as_str()), (0, reasons::MOVED_SINCE_SEEN));
}

/// c1 [0,4) on t1 is linked with c2 [0,4) on t2; t2 held a clip at [10,15), which bob lifted.
/// Alice overwrite-moves c1 to 10: c2 goes to [10,14) on t2, over what bob took away.
#[test]
fn linked_overwrite_move_reads_every_member() {
    let on_t2: Op = fin_core::ItemInsert {
        id: "$z".into(),
        track: "t2".into(),
        at: secs(10),
        duration: secs(5),
        mode: InsertMode::Overwrite,
        body: fin_core::ItemBody::Clip {
            asset: "a2".into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into();
    let p = apply(&common::moves::linked(20), vec![on_t2]).project;
    let z = p.timelines[0].tracks[1].items.last().unwrap().id.clone();
    let mut log = Log::new(p);
    log.commit("bob", "b1", vec![lift(&z)]);
    let moved: Op = ItemMove {
        item: "c1".into(),
        track: "t1".into(),
        at: secs(10),
        mode: InsertMode::Overwrite,
    }
    .into();
    let (op, reason, rec) = one(log.judge(0, 1, vec![moved]));
    assert_eq!(
        (op, reason.as_str(), rec.as_deref()),
        (0, reasons::MOVED_SINCE_SEEN, Some("b1"))
    );
}

/// Alice ripple-moves c1 [0,10) off `t1` to `t3`: her removal closes `t1` up from where c1
/// ended, the start of her own shift there, which is read in her frame. Bob, unseen, rippled
/// `x` in at 10, between c1 and c2: what she closes up over is no longer c2's start. Her
/// place on `t3` and c1 itself are as she read them (#635: the own-shift starts' read, which
/// the commutation oracle cannot see, since ours ripples).
#[test]
fn ripple_move_reads_where_its_removal_closes_up() {
    let mut log = Log::new(with_v2(with_clips(&[10, 10])));
    log.commit("bob", "b1", vec![ins("$x", 10, 5)]);
    let mv: Op = ItemMove {
        item: "c1".into(),
        track: "t3".into(),
        at: secs(0),
        mode: InsertMode::Ripple,
    }
    .into();
    assert_eq!(
        one(log.judge(0, 1, vec![mv])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
}
