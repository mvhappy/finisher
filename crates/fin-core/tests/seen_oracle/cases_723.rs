//! The seeds of #723 (4096 cases), each minimised by hand to a fixed history, with what it
//! gives now its cause is fixed.
//!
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
use crate::common::gen4c::{Shape, base4c};
use crate::common::{r, secs};
use fin_core::{InsertMode, ItemBody, ItemInsert, ItemMove, Op};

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
