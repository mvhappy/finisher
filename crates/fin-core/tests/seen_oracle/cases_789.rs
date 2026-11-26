//! #789: two writes the judge passed and the oracle refuses, each pinned with a counter-case
//! that passes where what ours meets is untouched.
//!
//! - **A slide below the record that made its item.** Alice inserted `c3` after her seen rev
//!   and slides it; in her frame the slide trims `c1`, which bob moved off the track unseen.
//!   Below her insert `c3` does not exist, so its neighbours read nothing there. The range
//!   the edit sweeps is now read there by position, as an overwrite's span.
//! - **An overwrite insert past an append.** Bob's ripple append to an emptied track left
//!   ours' position past the new end, and it followed to the old end, off `c3`, which in
//!   alice's frame ours overwrites. A position with a span is now read back through such a
//!   record's shifts, for any covered span (#724).

use super::cases_723::{log_of, mv, passed, put, shape};
use super::*;
use crate::common::gen4c::base4c;
use crate::common::moves::slide;
use crate::common::r;
use crate::seen_support::{lift, one};
use fin_core::InsertMode::{Overwrite, Ripple};
use fin_core::rebase::reasons;
use fin_core::{
    DeleteMode, Edge, IdAlloc, IdKind, ItemDelete, ItemTrim, Resolution, TimelineAdd, TrackAdd,
    TrackKind, TrackRemove, TrimMode,
};

fn ripple_delete(item: &str) -> Op {
    ItemDelete {
        item: item.into(),
        mode: DeleteMode::Ripple,
    }
    .into()
}

/// Asserts the judge refuses `ours` (seen 0, planned at `base`) with `MOVED_SINCE_SEEN`
/// naming `rec`, and the oracle finds it refused.
fn moved_since(log: &Log, base: usize, ours: Vec<Op>, rec: &str) {
    let got = commutes_ops(log, (0, base), ours.clone()).map_err(|e| e.to_string());
    assert!(matches!(got, Ok(Case::Refused)), "{got:?}");
    assert_eq!(
        one(log.judge(0, base as u64, ours)),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some(rec.into()))
    );
}

// ---- 1: a slide below the record that made its item ----

/// `t4`: `c1|c2` (`[0, 2/5)`, `[2/5, 4/5)`). `first` (bob's), then alice ripple-inserts
/// `c3` (1/10) at 4/5 on `t4` and ripple-deletes `c2`, which in her frame puts `c3` right
/// after `c1`.
fn slid(first: Op) -> Log {
    log_of(
        base4c(&shape(vec![vec![], vec![], vec![12, 12]], false, false)),
        vec![
            ("bob", vec![first]),
            ("alice", vec![put("t4", "4/5", "1/10", Ripple)]),
            ("alice", vec![ripple_delete("c2")]),
        ],
    )
}

/// Close seed 386 on #724's branch, without the close: bob overwrite-moves `c1` to `t1`.
/// Ours (seen 0, base 3) slides `c3` by -1/30, which in alice's frame trims `c1`: at the
/// head `c1` left `t4` through bob's unseen r0. Refused, naming r0.
#[test]
fn a_slide_below_its_items_insert_reads_what_it_meets_at_the_seen_frame() {
    let log = slid(mv("c1", "t1", "0", Overwrite));
    moved_since(&log, 3, vec![slide("c3", r("-1/30"))], "r0");
}

/// The counter-case: bob's r0 inserts on `t1` instead (his item takes `c3`, alice's `c4`),
/// and `c1` stays on `t4`, where the slide trims it at the base too. Passes, and commutes.
#[test]
fn a_slide_below_its_items_insert_over_an_untouched_neighbour_passes() {
    let log = slid(put("t1", "0", "1/10", Overwrite));
    let got = passed(&log, (0, 3), vec![slide("c4", r("-1/30"))]);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

/// `slid`'s history: ours trims `c3`'s start 1 frame left, overwriting: in alice's frame it
/// cuts into `c1`. Refused, naming r0.
#[test]
fn an_overwrite_trim_below_its_items_insert_is_refused() {
    let log = slid(mv("c1", "t1", "0", Overwrite));
    let trim = ItemTrim {
        item: "c3".into(),
        edge: Edge::Start,
        delta: r("-1/30"),
        mode: TrimMode::Overwrite,
        alone: false,
    };
    moved_since(&log, 3, vec![trim.into()], "r0");
}

/// `t1`: `c1`; `t4`: `c2|c3`. Bob moves `c2` to `t2`; alice ripple-moves `c1` to 4/5 on
/// `t4` and ripple-deletes `c3`, so in her frame `c1` sits right after `c2`. Below her move
/// `c1` lies on `t1`. Ours slides `c1` left, which trims `c2` in her frame: refused, naming
/// r0.
#[test]
fn a_slide_below_its_items_move_from_another_track_is_refused() {
    let log = log_of(
        base4c(&shape(vec![vec![3], vec![], vec![12, 12]], false, false)),
        vec![
            ("bob", vec![mv("c2", "t2", "0", Overwrite)]),
            ("alice", vec![mv("c1", "t4", "4/5", Ripple)]),
            ("alice", vec![ripple_delete("c3")]),
        ],
    );
    moved_since(&log, 3, vec![slide("c1", r("-1/30"))], "r0");
}

/// `t4`: `c1|c2|c3`, then alice ripple-inserts `c4` (1/10) at `at` and ripple-deletes `c2`.
/// `first` is bob's.
fn abutting(first: Op, at: &str) -> Log {
    log_of(
        base4c(&shape(vec![vec![], vec![], vec![12, 12, 12]], false, false)),
        vec![
            ("bob", vec![first]),
            ("alice", vec![put("t4", at, "1/10", Ripple)]),
            ("alice", vec![ripple_delete("c2")]),
        ],
    )
}

/// What abuts the swept range is read, across a range she closed there. Next side: `c4` at
/// 2/5, and her ripple delete brings `c3` to its end; bob moved `c3` to `t1`. Ours slides
/// `c4` left, which in her frame moves `c3`'s start along. Prev side: `c4` at 4/5, so `c1`
/// ends at its start once `c2` is gone; bob moved `c1`. Ours slides `c4` right, which moves
/// `c1`'s end along. Each refused, naming r0.
#[test]
fn a_slide_below_its_items_insert_reads_what_abuts_it_in_her_frame() {
    let log = abutting(mv("c3", "t1", "0", Overwrite), "2/5");
    moved_since(&log, 3, vec![slide("c4", r("-1/30"))], "r0");
    let log = abutting(mv("c1", "t1", "0", Overwrite), "4/5");
    moved_since(&log, 3, vec![slide("c4", r("1/30"))], "r0");
}

// ---- 2: an overwrite insert past an append ----

/// #724's seed-10 history: `t2`: `c1` (12); `t4`: `c2|c3` (`[0, 9/10)`, `[9/10, 22/15)`).
/// Bob overwrite-moves `c3` to `t2` at 1; alice lifts `c2`; bob ripple-moves `c1` to `t4` at
/// 0, which only appends to the emptied track.
#[test]
fn an_overwrite_insert_past_an_append_reads_its_span_back_through_it() {
    let log = log_of(
        base4c(&shape(vec![vec![], vec![12], vec![27, 17]], false, false)),
        vec![
            ("bob", vec![mv("c3", "t2", "1", Overwrite)]),
            ("alice", vec![lift("c2")]),
            ("bob", vec![mv("c1", "t4", "0", Ripple)]),
        ],
    );
    // Ours (seen 0, base 3) overwrite-inserts 9/10 at 13/30 on `t4`: read back through bob's
    // append it is [1/30, 14/15) in alice's frame, over `c3`'s head, which r0 moved away.
    moved_since(&log, 3, vec![put("t4", "13/30", "9/10", Overwrite)], "r0");
}

/// The counter-case: alice lifts `c2` and `c3` herself, then bob appends `c1` at 0 on the
/// emptied `t4`. The insert's span, read back through his append, meets nothing he changed:
/// passes, and commutes.
#[test]
fn an_overwrite_insert_past_an_append_over_nothing_changed_passes() {
    let log = log_of(
        base4c(&shape(vec![vec![], vec![12], vec![27, 17]], false, false)),
        vec![
            ("alice", vec![lift("c2"), lift("c3")]),
            ("bob", vec![mv("c1", "t4", "0", Ripple)]),
        ],
    );
    let got = passed(&log, (0, 2), vec![put("t4", "13/30", "9/10", Overwrite)]);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

// ---- a swept range on a track ours made ----

fn track_add(id: &str, timeline: &str) -> Op {
    TrackAdd {
        id: id.into(),
        timeline: timeline.into(),
        kind: TrackKind::Video,
        index: None,
        name: None,
    }
    .into()
}

/// Bob adds a timeline with a track holding a clip, then removes that track, freeing its id.
/// Ours (seen 0, base 2) adds a track, which takes the freed id at the base, moves `c1` onto
/// it and trims `c1`'s end. Its swept range is on that id, which below bob's removal names
/// his track: on a track our own transaction made, nobody else's record is, so the range is
/// not read there. Passes, and commutes.
#[test]
fn a_swept_range_on_a_track_ours_made_is_not_read_below_the_base() {
    let mut log = Log::new(base4c(&shape(vec![vec![12], vec![], vec![]], false, false)));
    let timeline = TimelineAdd {
        id: "$tl".into(),
        name: "B".into(),
        rate: crate::common::secs(30),
        resolution: Resolution {
            width: 1920,
            height: 1080,
        },
    };
    let bobs = vec![
        timeline.into(),
        track_add("$tb", "$tl"),
        put("$tb", "0", "1", Overwrite),
    ];
    log.commit("bob", "r0", bobs);
    let freed = log.head().timelines[1].tracks[0].id.clone();
    let remove = TrackRemove {
        track: freed.clone(),
        with_items: true,
    };
    log.commit("bob", "r1", vec![remove.into()]);
    // Ours' track takes the freed id at the base.
    assert_eq!(MemIds::after(log.head()).next(IdKind::Track), freed);
    let trim = ItemTrim {
        item: "c1".into(),
        edge: Edge::End,
        delta: r("-1/30"),
        mode: TrimMode::Ripple,
        alone: false,
    };
    let ours = vec![
        track_add("$t9", "tl1"),
        mv("c1", "$t9", "0", Overwrite),
        trim.into(),
    ];
    let got = passed(&log, (0, 2), ours);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}
