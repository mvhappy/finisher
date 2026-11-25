//! #767 (placement seed 224, 4096 cases): a linked move of bob's whose named item ours'
//! ripples move, and its members not. The move carries each member by the named item's
//! delta, its place less the item's start: below bob's record, ours' ripple on the named
//! item's track moves that start and so the delta, and the member lands elsewhere on its own
//! track. `ripple::carried` compared only where the members land; it now also compares where
//! they and the named item start, and leaves such a record uncarried (`Rippled`, the excuse
//! the oracle documents for a linked move of his whose members ours' ripples move unequally).
//! An oracle artefact: the judge passes ours rightly. Ours ripples what is on its track at
//! the base; bob took the item off it, as he took `c4` in the seed (an unlinked move, which
//! the oracle carries and checks exactly), and what differs is only where his delta-based
//! move puts the partner in a history the branch never had.

use super::cases_723::{log_of, mv, passed, put, shape};
use super::*;
use crate::common::gen4c::{G, base4c};
use fin_core::InsertMode::Ripple;

/// `t1`: `c1` linked with `c2` (`t2`); `t4`: `c3`. Alice ripple-moves `c1` to 1 on `t4`
/// (carrying `c2` to 2/15); bob ripple-moves it back to 1 on `t1` (delta 0).
fn moved_away_and_back() -> Log {
    log_of(
        base4c(&shape(vec![vec![12], vec![26], vec![13]], true, false)),
        vec![
            ("alice", vec![mv("c1", "t4", "1", Ripple)]),
            ("bob", vec![mv("c1", "t1", "1", Ripple)]),
        ],
    )
}

/// Ours (seen 0, base 2) ripple-inserts at 0 on `t4`. Below bob's record it moves `c1` to
/// 11/10, so his move's delta is -1/10 and `c2` lands at 1/30, not 2/15. Passed; excused as
/// `Rippled`, not a failure of the oracle.
#[test]
fn a_linked_move_whose_named_item_ours_ripples_is_not_carried() {
    let got = passed(
        &moved_away_and_back(),
        (0, 2),
        vec![put("t4", "0", "1/10", Ripple)],
    );
    assert!(matches!(got, Ok(Case::Rippled)), "{got:?}");
}

/// The seed's minimal case: bob ripple-inserts on `t2`; alice moves `c1` to the end of `t4`;
/// bob moves `c4` and then `c1` to 13/30 on `t1`. Ours (seen 0, base 4) ripple-inserts 5/6 at
/// 0 on `t4`.
#[test]
fn placement_224_a_linked_move_back_off_ours_track() {
    use G::*;
    let gs = [
        Insert {
            t: 1,
            k: Some(0),
            off: 0,
            len: 18,
            overwrite: false,
            kind: 0,
        },
        MoveLinked {
            k: 2,
            to: 3,
            at: None,
        },
        Move {
            t: 3,
            k: 1,
            to: 0,
            at: None,
            off: 13,
            overwrite: false,
        },
        MoveLinked {
            k: 1,
            to: 0,
            at: Some(0),
        },
        Insert {
            t: 0,
            k: None,
            off: 0,
            len: 3,
            overwrite: false,
            kind: 0,
        },
    ];
    let s = shape(vec![vec![12], vec![26], vec![13, 20]], true, false);
    let log = mixed(&base4c(&s), &gs, &[false, true, false], &[false]);
    assert_eq!(log.records.len(), 5);
    let ours = [Insert {
        t: 3,
        k: Some(0),
        off: 0,
        len: 25,
        overwrite: false,
        kind: 0,
    }];
    let got = commutes(&log, (0, 4), &ours);
    assert!(matches!(got, Ok(Case::Rippled)), "{got:?}");
}
