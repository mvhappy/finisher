//! #760: her own copy (a merge or cherry-pick she made of an `edit` record of hers that
//! carries `seenRev`; the store finds its origin, `Window::own_copies`) moves her frame as her
//! undo does: when no compared record lies below it in the window. Any other copy, or hers
//! above a compared record, is compared as another author's (#746). An undo or revert above
//! her own copy that is a frame is one too.

use super::cases_723::shape;
use super::*;
use crate::common::gen4c::{base4c, frames};
use crate::seen_support::opacity;
use fin_core::rebase::reasons;
use fin_core::{ApplyMode, Edge, ItemTrim, Link, Op, TrimMode};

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

/// Main `t2`: `c1|c2|c3|c4` (12 frames each).
fn four() -> Log {
    Log::new(base4c(&shape(
        vec![vec![], vec![12; 4], vec![]],
        false,
        false,
    )))
}

/// Commits `ops` as alice's merge copy `m<rev>` (no `seenRev`), flagged as her own copy
/// when `own` (the store found its origin her judged edit).
fn copied(log: &mut Log, ops: Vec<Op>, own: bool) {
    let id = format!("m{}", log.records.len());
    log.commit("alice", &id, ops);
    let c = log.records.last_mut().unwrap();
    c.tx.seen_rev = None;
    c.link = Some(Box::new(Link::Merge {
        merge_id: id.clone(),
        from: "b".into(),
        origin: "o1".into(),
        source_at: None,
    }));
    *log.own_copies.last_mut().unwrap() = own;
}

/// Commits `ops` as alice's undo (or revert) of record `of`, `u<rev>`: no `seenRev`.
fn undone(log: &mut Log, of: usize, revert: bool) {
    let id = format!("u{}", log.records.len());
    let ops = log.inverses[of].clone();
    log.commit_in("alice", &id, ops, ApplyMode::Internal);
    let target = log.records[of].tx.tx_id.clone();
    log.records.last_mut().unwrap().link = Some(Box::new(if revert {
        Link::Revert { reverts: target }
    } else {
        Link::Undo {
            undoes: vec![target],
        }
    }));
}

/// The judge's counter-example of #746 with the copy her own: alice merges her own trim of
/// `c3`'s end (made and judged on her branch); ours trims `c4`'s start into the gap it left.
/// Nothing lies below her copy: it moves her frame, and the verdict is the one her judged
/// edit of the same ops gets. Passes.
#[test]
fn her_own_copy_alone_in_the_window_is_her_judged_edit() {
    let ours = || vec![trim("c4", Edge::Start, -3)];
    let mut log = four();
    copied(&mut log, vec![trim("c3", Edge::End, -3)], true);
    let mut control = four();
    control.commit("alice", "r0", vec![trim("c3", Edge::End, -3)]);
    assert_eq!(control.judge(0, 1, ours()), None, "the control");
    assert_eq!(log.judge(0, 1, ours()), None);
}

/// Her own copy above bob's record (unrelated) is compared: ours, which trims into the gap
/// the copy left, is refused naming it.
#[test]
fn her_own_copy_above_another_authors_record_is_compared() {
    let mut log = four();
    log.commit("bob", "r0", vec![opacity("c1", 0.7)]);
    copied(&mut log, vec![trim("c3", Edge::End, -3)], true);
    let all = log
        .judge(0, 2, vec![trim("c4", Edge::Start, -3)])
        .expect("refused");
    assert_eq!(all[0].against_tx.as_deref(), Some("m1"), "{all:?}");
}

/// An undo or a revert of hers above her own copy that is a frame is a frame: ours, which
/// sets what the copy set and the undo put back, passes. Above a copy that is not her own
/// (the same record, unflagged: a copy of bob's) it is compared: refused (a same-parameter
/// hit, naming the copy below it).
#[test]
fn an_undo_or_revert_above_her_own_copy_is_a_frame() {
    for revert in [false, true] {
        for own in [true, false] {
            let mut log = four();
            copied(&mut log, vec![opacity("c2", 0.3)], own);
            undone(&mut log, 0, revert);
            let got = log.judge(0, 2, vec![opacity("c2", 0.5)]);
            if own {
                assert_eq!(got, None, "revert {revert}");
            } else {
                let all = got.unwrap_or_else(|| panic!("revert {revert}: passed"));
                assert_eq!(all[0].reason, reasons::SAME_PARAM, "{all:?}");
                assert_eq!(all[0].against_tx.as_deref(), Some("m0"), "{all:?}");
            }
        }
    }
}
