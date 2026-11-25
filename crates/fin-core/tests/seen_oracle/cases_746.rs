//! #746: an own record the judge never checked (an undo, a redo, a copy: one without
//! `seenRev`) above a compared record of the window, or any copy of hers (a merge or a
//! cherry-pick), is no frame of hers. She did not read the change it carried, so it is a
//! change she has not seen: the record is compared as another author's. A judged record of
//! hers, or an undo or redo with no compared record below it, still only moves her frame.
//!
//! P1-P3 are the histories #703 recorded (behind #723 C): each passed the judge, and her own
//! record, judged from the same seen rev, is refused.

use super::cases_723::{log_of, mv, put, refused_case, shape};
use super::*;
use crate::common::gen4c::{base4c, frames};
use crate::common::moves::link;
use crate::seen_support::{named, opacity};
use fin_core::rebase::{Judge, reasons};
use fin_core::{ApplyMode, ChangeKind, DeleteMode, Edge, InsertMode, ItemDelete, ItemTrim};
use fin_core::{Link, Op, TrimMode};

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

fn lift(item: &str) -> Op {
    ItemDelete {
        item: item.into(),
        mode: DeleteMode::Lift,
    }
    .into()
}

/// `t1`: `c1`; `t2`: `c2|c3|c4` (12 frames each).
fn two_tracks() -> Project {
    base4c(&shape(
        vec![vec![12], vec![12, 12, 12], vec![]],
        false,
        false,
    ))
}

/// Commits `ops` as alice's record the judge never checked (a redo or a copy of hers: no
/// `seenRev`), `u<rev>`.
fn unjudged(log: &mut Log, ops: Vec<Op>) {
    let id = format!("u{}", log.records.len());
    log.commit_in("alice", &id, ops, ApplyMode::Internal);
}

/// Asserts alice's record `r` of `log`, judged from `seen` at its own base, is refused: the
/// history is reachable only through a record the judge never checks.
fn hers_refused(log: &Log, seen: u64, r: usize) {
    let ops = log.records[r].tx.ops.clone();
    assert!(
        log.judge(seen, r as u64, ops).is_some(),
        "her record r{r}, judged, passed"
    );
}

/// P1: `c1` linked with `c3` before alice read. Bob ripple-inserts 3 frames at 0 on `t1`,
/// shifting `c1` only; alice (unjudged) moves `c1` to 0, carrying `c3` 3 frames left (by
/// `c1`'s delta, which bob's insert set; in her frame the move is a no-op). Ours trims `c4`'s
/// start 3 frames out: at the base it closes the gap after `c3`, in her frame it overwrites
/// `c3`'s end. The her-frame length read compares `c3`'s own length, which bob never changed:
/// it passed. Refused.
#[test]
fn p1_a_link_group_move_by_a_delta_bob_set_refuses_ours() {
    let mut log = log_of(
        two_tracks(),
        vec![("alice", vec![link(&["c1", "c3"], "$g")])],
    );
    log.commit(
        "bob",
        "r1",
        vec![put("t1", "0", "1/10", InsertMode::Ripple)],
    );
    unjudged(&mut log, vec![mv("c1", "t1", "0", InsertMode::Overwrite)]);
    hers_refused(&log, 1, 2);
    refused_case(&log, (1, 3), vec![trim("c4", Edge::Start, -3)]);
}

/// P2: bob links `c1` with `c3` (alice has not read it); alice (unjudged) moves `c1` 3 frames
/// right, which carries `c3` with it below his link and leaves it in her frame. Ours trims
/// `c2`'s end 3 frames out: at the base into the gap `c3` left, in her frame over `c3`.
/// Refused.
#[test]
fn p2_a_link_bob_added_below_her_record_refuses_ours() {
    let mut log = log_of(two_tracks(), vec![("bob", vec![link(&["c1", "c3"], "$g")])]);
    unjudged(
        &mut log,
        vec![mv("c1", "t1", "1/10", InsertMode::Overwrite)],
    );
    hers_refused(&log, 0, 1);
    refused_case(&log, (0, 2), vec![trim("c2", Edge::End, 3)]);
}

/// P3: link and move in one record of hers. Bob ripple-inserts 3 frames at 0 on `t1`; alice
/// (unjudged) links `c1` with `c3` and moves `c1` to 0 in one record, carrying `c3` 3 frames
/// left. Her frame's group was read before her record, so `c3` was not taken as moved by it:
/// it passed. Refused.
#[test]
fn p3_link_and_move_in_one_record_of_hers_refuses_ours() {
    let mut log = log_of(
        two_tracks(),
        vec![("bob", vec![put("t1", "0", "1/10", InsertMode::Ripple)])],
    );
    unjudged(
        &mut log,
        vec![
            link(&["c1", "c3"], "$g"),
            mv("c1", "t1", "0", InsertMode::Overwrite),
        ],
    );
    hers_refused(&log, 0, 1);
    refused_case(&log, (0, 2), vec![trim("c4", Edge::Start, -3)]);
}

/// An edit of hers, its undo and her next edit of the same item, with no record of another
/// author between: the undo met nothing she has not seen, so it only moves her frame. Passes.
#[test]
fn an_undo_of_hers_alone_in_the_window_moves_her_frame() {
    let mut log = log_of(two_tracks(), vec![("alice", vec![opacity("c2", 0.3)])]);
    let undo = log.inverses[0].clone();
    unjudged(&mut log, undo);
    assert_eq!(log.judge(1, 2, vec![opacity("c2", 0.5)]), None);
}

/// The cost of the rule: bob's record (unrelated) lies below her undo in the window, so the
/// undo is compared, and ours, which sets what it put back, is refused naming it (labelled by
/// the rebase's same-parameter rule); one re-read clears it. The control: the same write of
/// hers judged (not an undo) moves her frame only.
#[test]
fn an_undo_of_hers_above_another_authors_record_is_compared() {
    let start = || {
        let mut log = log_of(two_tracks(), vec![("alice", vec![opacity("c2", 0.3)])]);
        log.commit("bob", "r1", vec![opacity("c3", 0.7)]);
        log
    };
    let mut log = start();
    let undo = log.inverses[0].clone();
    unjudged(&mut log, undo.clone());
    assert_eq!(
        named(
            log.judge(1, 3, vec![opacity("c2", 0.5)]),
            reasons::SAME_PARAM,
            "u2"
        ),
        vec![("c2".to_string(), ChangeKind::Updated)]
    );
    let mut control = start();
    control.commit("alice", "r2", undo);
    assert_eq!(control.judge(1, 3, vec![opacity("c2", 0.5)]), None);
}

/// An op that could not be applied meets her unjudged record above bob's as his: she lifted
/// `c2` in a record the judge never checked, ours names it: `REMOVED`, naming her record.
#[test]
fn a_failed_op_meets_an_unjudged_record_of_hers() {
    let mut log = log_of(two_tracks(), vec![("bob", vec![opacity("c3", 0.7)])]);
    unjudged(&mut log, vec![lift("c2")]);
    let mut t = crate::seen_support::mine("alice", "tx-mine", 2, vec![opacity("c2", 0.5)]);
    t.seen_rev = Some(0);
    let all = Judge::failed_op(&t, 0, &log.window(0, 2)).unwrap();
    assert_eq!(
        named(all.map(|c| c.into_vec()), reasons::REMOVED, "u1"),
        vec![("c2".to_string(), ChangeKind::Removed)]
    );
}

/// Placement seed 160 (4096 cases): `t2`: `c1|c2`. Bob ripple-removes `c2`; alice (seen)
/// ripple-inserts `c3` after `c1`; bob lifts `c3`; alice (unjudged) ripple-removes `c1`. Ours
/// overwrite-inserts at 0 on the emptied `t2`. Her removal is compared as bob's would be,
/// read back through its shifts only (#714), not followed to the old end as an append: what
/// is at 0 differs across it and across his lift below. Refused.
#[test]
fn placement_160_an_unjudged_removal_of_hers_is_read_through_its_shifts() {
    use crate::common::gen4c::{G, Shape};
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![12, 12], vec![]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let gs = [
        Remove {
            t: 1,
            k: 1,
            lift: false,
        },
        Insert {
            t: 1,
            k: None,
            off: 0,
            len: 3,
            overwrite: false,
            kind: 0,
        },
        Delete {
            t: 1,
            k: 1,
            lift: true,
        },
        Remove {
            t: 1,
            k: 0,
            lift: false,
        },
    ];
    let log = mixed(&base4c(&s), &gs, &[false, true, false, true], &[false]);
    assert_eq!(log.records.len(), 4);
    assert_eq!(log.records[3].tx.seen_rev, None, "her removal is unjudged");
    refused_case(
        &log,
        (1, 4),
        vec![put("t2", "0", "1/10", InsertMode::Overwrite)],
    );
}

/// Placement seed 85 (4096 cases): `t4`: `c2|c3|c4`. Bob lifts `c4`; alice (unjudged)
/// ripple-removes `c2`, shifting `c3` to 0; bob trims `c1` (`t1`). Ours (seen 0)
/// overwrite-inserts at 1/2 on `t4`. Her removal is compared and ours' place read back
/// through its shift: what is there differs across it. Refused. Seeds 85 and 160 passed the
/// judge, and failed the oracle, while a compared record of hers had its position reads
/// dropped (a slip in the first cut of #746).
#[test]
fn placement_85_ours_read_back_through_an_unjudged_removal_of_hers() {
    use crate::common::gen4c::{G, Shape};
    use G::*;
    let s = Shape {
        lens: vec![vec![12], vec![], vec![13, 14, 14]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let gs = [
        Delete {
            t: 3,
            k: 2,
            lift: true,
        },
        Remove {
            t: 3,
            k: 0,
            lift: false,
        },
        Trim {
            t: 0,
            k: 0,
            start: false,
            n: 1,
            mode: 0,
        },
    ];
    let log = mixed(&base4c(&s), &gs, &[false, true], &[false]);
    assert_eq!(log.records.len(), 3);
    assert_eq!(log.records[1].tx.seen_rev, None, "her removal is unjudged");
    let ours = [Insert {
        t: 3,
        k: Some(0),
        off: 15,
        len: 3,
        overwrite: true,
        kind: 0,
    }];
    let got = commutes(&log, (0, 3), &ours);
    assert!(matches!(got, Ok(Case::Refused)), "{got:?}");
}

/// Alice's copy of bob's record (a merge or a cherry-pick from his branch: hers, without
/// `seenRev`), `m<rev>`: what it carries is his change, which she never read.
fn copied(log: &mut Log, ops: Vec<Op>, pick: bool) {
    let id = format!("m{}", log.records.len());
    log.commit("alice", &id, ops);
    let c = log.records.last_mut().unwrap();
    c.tx.seen_rev = None;
    c.link = Some(Box::new(if pick {
        Link::CherryPick {
            origin: "b1".into(),
            from: "b".into(),
            origin_hash: None,
            recovers: None,
        }
    } else {
        Link::Merge {
            merge_id: id.clone(),
            from: "b".into(),
            origin: "b1".into(),
            source_at: None,
        }
    }));
}

/// The judge's counter-example (#746 review): main `t2`: `c1|c2|c3|c4`, alice's cursor at 0.
/// Bob, on his branch, trims `c3`'s end in by 3 frames; alice merges it (or picks it) into
/// main. Ours trims `c4`'s start out by 3 frames, into the gap his trim left, where in her
/// frame `c3` ends. No record of another author lies below her copy, but it carries his
/// change: a copy never only moves her frame. Refused, naming the copy, with the fix that
/// says her own record ran over what she had not read.
#[test]
fn a_copy_of_hers_with_nothing_below_is_compared() {
    for pick in [false, true] {
        let mut log = Log::new(base4c(&shape(
            vec![vec![], vec![12; 4], vec![]],
            false,
            false,
        )));
        copied(&mut log, vec![trim("c3", Edge::End, -3)], pick);
        let all = log.judge(0, 1, vec![trim("c4", Edge::Start, -3)]);
        let all = all.unwrap_or_else(|| panic!("pick {pick}: passed"));
        assert_eq!(all[0].against_tx.as_deref(), Some("m0"), "pick {pick}");
        assert!(all[0].fix.contains("had not read"), "{}", all[0].fix);
    }
}

/// An unjudged record of hers above her copy, with no record of another author below either,
/// is compared too: the copy is, and the clause counts compared records (`theirs |= !frame`).
/// Alice merges bob's trim of `c3`, then (unjudged) sets `c3`'s opacity; ours sets it too:
/// refused, naming her unjudged record (a same-parameter hit outranks the copy's).
#[test]
fn an_unjudged_record_above_her_copy_is_compared() {
    let mut log = Log::new(base4c(&shape(
        vec![vec![], vec![12; 4], vec![]],
        false,
        false,
    )));
    copied(&mut log, vec![trim("c3", Edge::End, -3)], false);
    unjudged(&mut log, vec![opacity("c3", 0.4)]);
    let all = log
        .judge(0, 2, vec![opacity("c3", 0.5)])
        .expect("a conflict");
    assert_eq!(all[0].against_tx.as_deref(), Some("u1"), "{all:?}");
}
