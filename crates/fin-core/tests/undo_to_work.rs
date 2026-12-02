//! CORE-6: `undo --to` over n units does linear planning work. Each unit's inverse is rebased
//! over the branch's records after it and the undos planned before it; those records are
//! decoded once per plan and each step's map and footprints are prepared once, not once per
//! unit (which made `undo --to` of 400 units quadratic). Counted, not timed.

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::history::work;
use fin_core::{Edge, Rational};

/// `undo --to` a checkpoint before `n` units of carol's, each followed by an edit of an agent's
/// on another track: the work it took.
fn undo_to_work(n: usize) -> work::Counts {
    let mut log = MemLog::new(with_clips(&[10]));
    let cp = log.checkpoint("main", "cp", "carol", "before");
    for i in 0..n {
        log.commit(
            "main",
            &format!("e{i}"),
            "carol",
            vec![trim("c1", Edge::End, secs(1))],
        );
        let at = secs(i64::try_from(i).unwrap());
        let ins = insert("$d", "t2", at, "a1", Rational::zero(), secs(1));
        log.commit("main", &format!("o{i}"), BOB, vec![ins]);
    }
    work::reset();
    let rec = log.undo_to("main", "carol", cp, "to").unwrap();
    let counts = work::counts();
    assert_eq!(rec.record.intent.ops.len(), n, "one inverse op per unit");
    assert_eq!(clip(&log.state("main"), "c1").duration, secs(10));
    counts
}

#[test]
fn undo_to_decodes_and_prepares_each_record_once() {
    let n = 40;
    let w = undo_to_work(n);
    // The 2n records after the checkpoint (carol's and the agent's), each decoded once, and a few
    // reads of each unit's own record (its split-undo marks, `absorbs`).
    assert!(w.decodes <= 2 * n + 3 * n, "{w:?}");
    // Those records' steps, and the n undos planned on the way, each prepared once.
    assert!(w.prepares <= 3 * n, "{w:?}");
    // Twice the units, at most about twice the work (quadratic would be four times).
    let w2 = undo_to_work(2 * n);
    assert!(w2.decodes <= 2 * w.decodes + 2, "{w:?} {w2:?}");
    assert!(w2.prepares <= 2 * w.prepares + 2, "{w:?} {w2:?}");
}
