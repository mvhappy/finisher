//! Placement seed 96 (4096 cases): a linked move of ours after a ripple of ours on the named
//! item's track only. The oracle read ours' places in the base frame (`ripple::based`) by
//! reading the named item's place back through ours' earlier shifts and moving each member by
//! the named item's delta from there: a member on a track ours' earlier ops left alone was
//! read back by the shift on the named item's track, short of where the move puts it. So a
//! shift of bob's under the member's true place went unseen (`shifted_linked`), the oracle
//! read the move back below his records and carried them through it, and their sides
//! differed. An oracle artefact: the judge passes ours rightly. Bob appended to `t2`; ours
//! moves the member to the end he made, and it lands at the same time on both sides as where
//! alice's own frame puts it: what fills the gap before it is his appends, which move nothing
//! of hers. Only the oracle's carried replay of his ripple appends below ours pushed it along.
//! `based` now reads each place back on its own track; the move is then one a shift of his
//! meets, which the oracle already excuses.

use super::*;
use crate::common::gen4c::{G, Shape, base4c};
use crate::common::{r, secs};
use crate::seen_support::{mine, mode_of};
use fin_core::{InsertMode, ItemBody, ItemInsert, ItemMove};

/// `t1`: `c1|c2` (`c1` linked with `c3`); `t2`: `c3|c4|c5`, to 41/10. Bob ripple-inserts
/// 1/10 twice past `t2`'s end: at 25/6 (an append), then at 64/15 (the end it made), to
/// 131/30.
fn appended() -> Log {
    use G::*;
    let s = Shape {
        lens: vec![vec![41, 59], vec![47, 37, 39], vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let put = |off| Insert {
        t: 1,
        k: None,
        off,
        len: 3,
        overwrite: false,
        kind: 0,
    };
    let log = mixed(&base4c(&s), &[put(2), put(0)], &[false], &[false]);
    assert_eq!(log.records.len(), 2);
    log
}

/// Ours: a ripple append of 7/30 to `t1` at 10/3, then a ripple move of `c1` to 131/30 on
/// `t1`, which puts `c3` at 131/30 on `t2`.
fn ours() -> Vec<fin_core::Op> {
    vec![
        ItemInsert {
            id: "$i1".into(),
            track: "t1".into(),
            at: r("10/3"),
            duration: r("7/30"),
            mode: InsertMode::Ripple,
            body: ItemBody::Clip {
                asset: "a1".into(),
                source_in: secs(10),
                speed: secs(1),
            },
        }
        .into(),
        ItemMove {
            item: "c1".into(),
            track: "t1".into(),
            at: r("131/30"),
            mode: InsertMode::Ripple,
        }
        .into(),
    ]
}

/// In the base frame, ours' append moves `c1`'s place back to 62/15 on `t1`, and nothing on
/// `t2`: `c3`'s place stays 131/30, past bob's shifts there, not 62/15 before them.
#[test]
fn a_members_base_place_is_read_back_on_its_own_track() {
    let log = appended();
    let frame = &log.states[2];
    let t = mine("alice", "tx-mine", 2, ours());
    let mode = mode_of(&t);
    let own = apply_tx_mode(frame, &t, &mut MemIds::after(frame), mode).unwrap();
    let steps = ripple::steps(&t, &own.diff);
    let based = ripple::based(frame, &t, &steps, (mode, &log.head().clone()));
    let places: Vec<(&str, Rational, bool)> = based[1]
        .iter()
        .map(|(t, p, l)| (t.as_str(), *p, *l))
        .collect();
    assert_eq!(
        places,
        [("t1", r("62/15"), true), ("t2", r("131/30"), true)]
    );
    let shifted: Vec<fin_core::Shift> = log
        .records
        .iter()
        .flat_map(|c| c.diff.shifts.clone())
        .collect();
    assert!(shifted_linked(&based[1], &shifted));
}

/// The seed's minimal case: ours (seen 0, base 2) as generated. `c3` lands at 14/5 at the
/// base, after bob's appends, as in alice's own frame after her gap. Below his records, the
/// move is not read back (a shift of his meets it): his first append, replayed as recorded,
/// lands inside `c3` and no longer runs, though it changed nothing ours writes (`Depends`).
/// Before, the oracle read the move back, carried his appends below `c3`, pushed it to 3, and
/// failed.
#[test]
fn placement_96_a_member_read_back_by_the_named_items_track() {
    use G::*;
    let ours = [
        Insert {
            t: 0,
            k: None,
            off: 0,
            len: 7,
            overwrite: false,
            kind: 0,
        },
        Move {
            t: 0,
            k: 0,
            to: 0,
            at: None,
            off: 24,
            overwrite: false,
        },
    ];
    let got = commutes(&appended(), (0, 2), &ours);
    assert!(matches!(got, Ok(Case::Depends)), "{got:?}");
}
