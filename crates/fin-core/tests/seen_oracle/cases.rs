//! Fixed histories the commutation oracle once got wrong (`super::commutes`): each fails
//! without its fix.

use super::*;
use crate::common::gen4c::{G, Shape, base4c};
use fin_core::Op;

/// The list a move of a track ours adds in the same write (a placeholder, not in the frame)
/// places into is that track's timeline: compared in order, not excused as a reorder (#608).
#[test]
fn a_move_of_our_new_track_keeps_its_list_in_order() {
    let frame = base4c(&Shape {
        lens: vec![vec![12], vec![], vec![]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    });
    let ops = vec![
        Op::TrackAdd(fin_core::TrackAdd {
            id: "$t1".into(),
            timeline: "tl1".into(),
            kind: fin_core::TrackKind::Video,
            index: None,
            name: None,
        }),
        Op::TrackMove(fin_core::TrackMove {
            track: "$t1".into(),
            index: 0,
        }),
    ];
    assert_eq!(indexed_list(&frame, &ops, &ops[0]), None);
    assert_eq!(
        indexed_list(&frame, &ops, &ops[1]),
        Some(List::Tracks("tl1".into()))
    );
}

/// A record of bob's that fails to replay after ours only because an item of his went with
/// a track ours removed is excused, though it also changed a track ours only moves (#608).
#[test]
fn a_move_of_a_track_is_no_write_on_its_items() {
    use G::*;
    let s = Shape {
        lens: vec![vec![12], vec![12], vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let insert = Insert {
        t: 0,
        k: None,
        off: 0,
        len: 6,
        overwrite: false,
        kind: 0,
    };
    let gs = [
        TrSet { t: 0, k: 0, n: 2 },
        Delete {
            t: 0,
            k: 0,
            lift: false,
        },
        insert.clone(),
        Restore {
            k: 0,
            fresh: false,
            lift: false,
        },
        Slip { t: 0, k: 0, n: -2 },
        insert.clone(),
        insert,
    ];
    let ours = [
        Track {
            what: 1,
            k: 4,
            x: 0,
        },
        Track {
            what: 2,
            k: 0,
            x: 0,
        },
    ];
    let log = mixed(
        &base4c(&s),
        &gs,
        &[true, false, false, false],
        &[false, false, true],
    );
    let base = log.records.len() - 1;
    let got = commutes(&log, (0, base), &ours).unwrap();
    assert!(matches!(got, Case::Depends), "{got:?}");
}

/// Ours' new item takes an id bob's record freed before the base (`c1`): a different entity,
/// so bob's removal of his `c1`, which fails after ours only because ours removed its track,
/// is excused (#608).
#[test]
fn an_id_ours_is_given_is_not_bobs_entity() {
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![], vec![12]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: true,
    };
    let gs = [
        Insert {
            t: 0,
            k: None,
            off: 0,
            len: 6,
            overwrite: false,
            kind: 2,
        },
        Remove {
            t: 3,
            k: 0,
            lift: false,
        },
        StyleAdd { from: 0, v: 20 },
    ];
    let ours = [
        Insert {
            t: 0,
            k: None,
            off: 0,
            len: 6,
            overwrite: true,
            kind: 0,
        },
        Track {
            what: 1,
            k: 3,
            x: 2,
        },
    ];
    let log = mixed(&base4c(&s), &gs, &[false], &[false]);
    let got = commutes(&log, (0, log.records.len() - 1), &ours).unwrap();
    assert!(matches!(got, Case::Depends), "{got:?}");
}

/// Bob deleted his caption where ours later overwrites (on `t3`). Applied first where it
/// stood, ours overwrote it and his delete failed (#608, excused); read back through his
/// ripple, ours lands below his caption and the sides commute (#635). Alice's own delete and
/// its undo since no longer carry ours' place to the track's old end: his delete is met at it
/// and the judge refuses (#714).
#[test]
fn a_caption_bob_deleted_from_ours_overwrite_is_no_meeting() {
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![], vec![]],
        linked: false,
        transitions: false,
        captions: 3,
        effects: false,
        pinned: false,
    };
    let take = Delete {
        t: 2,
        k: 1,
        lift: false,
    };
    let gs = [
        Delete {
            t: 2,
            k: 2,
            lift: false,
        },
        take.clone(),
        take,
    ];
    let log = mixed(
        &base4c(&s),
        &gs,
        &[false, true, true],
        &[false, false, true],
    );
    let ours = [Insert {
        t: 2,
        k: None,
        off: 0,
        len: 9,
        overwrite: true,
        kind: 0,
    }];
    let got = commutes(&log, (0, 3), &ours).unwrap();
    assert!(matches!(got, Case::Refused), "{got:?}");
}

/// Bob copies a style ours changes and appends a timeline beside ours: each escape alone does
/// not explain the sides (a copy, and the order of the appends), both together do (#608).
#[test]
fn a_copy_beside_an_append_is_excused() {
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![], vec![]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let gs = [
        Timeline { what: 0, k: 0 },
        StyleAdd { from: 2, v: 20 },
        Track {
            what: 0,
            k: 0,
            x: 0,
        },
    ];
    let ours = [
        Timeline { what: 0, k: 0 },
        StyleSet {
            k: 2,
            which: 2,
            v: 20,
        },
    ];
    let log = mixed(&base4c(&s), &gs, &[false], &[false]);
    let got = commutes(&log, (0, log.records.len() - 1), &ours);
    assert!(matches!(got, Ok(Case::Appended)), "{got:?}");
}

/// Bob's ripple trim of the caption before ours' overwrite moves ours' place with it (#608):
/// read back through his shift, ours lands where his ripple then carries it, and the sides
/// are equal, not excused as differing on that track only (#635). Alice's own delete and its
/// undo since map ours' place through their shifts only, so his trim is met at it and the
/// judge refuses (#714).
#[test]
fn a_ripple_under_our_place_is_read_back() {
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![], vec![]],
        linked: false,
        transitions: false,
        captions: 2,
        effects: false,
        pinned: false,
    };
    let take = Delete {
        t: 2,
        k: 1,
        lift: false,
    };
    let gs = [
        Trim {
            t: 2,
            k: 1,
            start: false,
            n: 1,
            mode: 0,
        },
        take.clone(),
        take,
    ];
    let log = mixed(
        &base4c(&s),
        &gs,
        &[false, true, true],
        &[false, false, true],
    );
    let ours = [Insert {
        t: 2,
        k: None,
        off: 0,
        len: 8,
        overwrite: true,
        kind: 0,
    }];
    let got = commutes(&log, (0, 3), &ours);
    assert!(matches!(got, Ok(Case::Refused)), "{got:?}");
}

/// Bob's record removes and restores an item as it was (beside a real change): replayed
/// after ours' effect move on it, his snapshot undid the move, which in the real order comes
/// after it (#608). His put-back now takes the item as it stands, so the sides are equal and
/// the item is compared, not stripped (#635).
#[test]
fn an_item_bob_put_back_as_it_was_keeps_ours() {
    use G::*;
    let s = Shape {
        lens: vec![vec![12], vec![12, 12], vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: true,
        pinned: false,
    };
    let gs = [
        MoveLinked {
            k: 1,
            to: 3,
            at: None,
        },
        KeyRemove { t: 1, k: 0, j: 0 },
        Bin {
            what: 0,
            k: 0,
            x: 0,
        },
        Insert {
            t: 0,
            k: None,
            off: 0,
            len: 6,
            overwrite: false,
            kind: 0,
        },
        Marker {
            what: 0,
            k: 0,
            at: 0,
        },
    ];
    let log = mixed(
        &base4c(&s),
        &gs,
        &[false, false, true],
        &[false, false, false, true],
    );
    let ours = [EffectMove {
        t: 0,
        k: 0,
        e: 0,
        to: 0,
    }];
    let got = commutes(&log, (0, log.records.len() - 1), &ours);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
}

/// c1 on `t1` is linked with c2 on `t2`; bob appends to `t2`. Ours moves c1 to `t4`,
/// overwriting: c2 goes with it to the end bob's append made, an append after an append,
/// which the judge passes. Applied below his append, c2 is pushed on by it: the sides differ
/// on `t2` only, where his append is under the member's place (#635).
#[test]
fn a_linked_member_after_bobs_append_is_excused() {
    use G::*;
    let s = Shape {
        lens: vec![vec![12], vec![12], vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let gs = [Insert {
        t: 1,
        k: None,
        off: 0,
        len: 3,
        overwrite: false,
        kind: 0,
    }];
    let ours = [Move {
        t: 0,
        k: 0,
        to: 3,
        at: None,
        off: 15,
        overwrite: true,
    }];
    let log = mixed(&base4c(&s), &gs, &[false], &[false]);
    let got = commutes(&log, (0, 1), &ours);
    assert!(matches!(got, Ok(Case::Appended)), "{got:?}");
}

/// As above, bob's append is on the track ours moves c1 to (`t4`), below alice's own trim.
/// Read back through his ripple, c1's place would change the delta its member c2 moves by,
/// so a linked move is not read back: the sides differ on `t4` only (#635).
#[test]
fn a_linked_move_is_not_read_back() {
    use G::*;
    let s = Shape {
        lens: vec![vec![12], vec![12], vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let gs = [
        Insert {
            t: 3,
            k: None,
            off: 0,
            len: 3,
            overwrite: false,
            kind: 0,
        },
        Trim {
            t: 0,
            k: 0,
            start: false,
            n: -2,
            mode: 0,
        },
    ];
    let ours = [Move {
        t: 0,
        k: 0,
        to: 3,
        at: None,
        off: 0,
        overwrite: true,
    }];
    let log = mixed(&base4c(&s), &gs, &[false, true], &[false]);
    let got = commutes(&log, (0, 2), &ours);
    assert!(matches!(got, Ok(Case::Appended)), "{got:?}");
}

/// Bob appends c3 to `t4` past a gap, then slides it a frame on. Ours overwrites up to where
/// c3 was before his slide: in the base, a frame short of it, nothing of his under it.
/// Applied below his records, ours abuts c3 when his slide is replayed, which moves the edge
/// of ours' new item with c3: his record meets an entity that did not exist when he wrote it
/// (#635, seed 1105 of the placement runner).
#[test]
fn bobs_slide_replayed_after_ours_moves_ours_new_edge() {
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![], vec![12, 37]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let gs = [
        Insert {
            t: 3,
            k: None,
            off: 8,
            len: 3,
            overwrite: false,
            kind: 0,
        },
        Slide { t: 3, k: 2, n: 1 },
    ];
    let ours = [Insert {
        t: 3,
        k: Some(1),
        off: 19,
        len: 20,
        overwrite: true,
        kind: 0,
    }];
    let log = mixed(&base4c(&s), &gs, &[false], &[false, false]);
    let got = commutes(&log, (0, 2), &ours);
    assert!(matches!(got, Ok(Case::Met)), "{got:?}");
}

/// A shape whose first clips of `t1` and `t2` are linked, with these clip lengths in frames.
fn linked_pair(t1: Vec<i64>, t2: Vec<i64>) -> Shape {
    Shape {
        lens: vec![t1, t2, vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    }
}

/// Bob overwrites c1's first 3 frames, then alice's own overwrite covers the rest of c1,
/// removing it and dissolving its group with c2; bob lifts his item. Ours (seen 0) moves c2 to
/// the end of `t2`, overwriting. Hoisted below bob's, her record would leave c1 linked to c2
/// under ours, which then carries it; but her record fails the judge at seen 0 (bob's
/// overwrite changed c1), so that history is not hers from that cursor: unhoisted, the sides
/// are compared on the baseline (#702, seed 1049 of `run_linked`).
#[test]
fn a_record_of_ours_the_judge_refuses_at_seen_is_not_hoisted() {
    use G::*;
    let gs = [
        Insert {
            t: 0,
            k: Some(0),
            off: 0,
            len: 3,
            overwrite: true,
            kind: 0,
        },
        Insert {
            t: 0,
            k: Some(1),
            off: 0,
            len: 10,
            overwrite: true,
            kind: 0,
        },
        Delete {
            t: 0,
            k: 0,
            lift: true,
        },
    ];
    let ours = [Move {
        t: 1,
        k: 0,
        to: 1,
        at: None,
        off: 0,
        overwrite: true,
    }];
    let log = mixed(
        &base4c(&linked_pair(vec![13], vec![12])),
        &gs,
        &[false, true],
        &[false],
    );
    take_gated();
    let got = commutes(&log, (0, 3), &ours);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
    assert_eq!(take_gated(), 1, "unhoisted by the gate");
}

/// No linked move: alice lifts c1, bob trims c4's end by 2 frames (overwrite mode), alice
/// moves c4 to the end of `t2`. Ours (seen 0) moves c2 to where c4 now ends, overwriting: at
/// the base it abuts c4. Hoisted, alice's move would put c4 there whole before bob's trim; but
/// her move fails the judge at seen 0 (bob trimmed c4), so the case is not hoisted (#702, seed
/// 1117 of `run_linked`). Bob then trims c3 (`t2`'s first item, away from ours' place), so the
/// unhoisted baseline has a record of his to replay above alice's and is compared, not
/// skipped.
#[test]
fn a_move_of_ours_the_judge_refuses_at_seen_is_not_hoisted() {
    use G::*;
    let gs = [
        Delete {
            t: 0,
            k: 0,
            lift: true,
        },
        Trim {
            t: 1,
            k: 2,
            start: false,
            n: -2,
            mode: 2,
        },
        Move {
            t: 1,
            k: 2,
            to: 1,
            at: None,
            off: 0,
            overwrite: true,
        },
        Trim {
            t: 1,
            k: 0,
            start: false,
            n: -1,
            mode: 2,
        },
    ];
    let ours = [Move {
        t: 0,
        k: 0,
        to: 1,
        at: None,
        off: 0,
        overwrite: true,
    }];
    let shape = linked_pair(vec![12, 12], vec![12, 13, 12]);
    let log = mixed(&base4c(&shape), &gs, &[true, false], &[false]);
    assert_eq!(log.records.len(), 4);
    take_gated();
    let got = commutes(&log, (0, 4), &ours);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
    assert_eq!(take_gated(), 1, "unhoisted by the gate");
}

/// Alice sets c1's opacity, bob (unseen) trims its start, alice undoes her set. Her undo is a
/// history record, which the real system never judges (#703), so the gate does not judge it
/// (the judge would refuse it at seen: bob changed c1): it commutes with bob's trim, is
/// hoisted below it, and ours (an opacity on c2) is compared above it, not skipped for want
/// of a record of bob's to replay (#702 review).
#[test]
fn an_undo_of_ours_is_hoisted_without_the_gate() {
    use crate::common::with_clips;
    use fin_core::Edge;
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("alice", "r0", vec![opacity("c1", 0.3)]);
    log.commit("bob", "r1", vec![strict_trim("c1", Edge::Start, 2)]);
    let undo = log.inverses[0].clone();
    log.commit("alice", "u2", undo);
    take_gated();
    let got = commutes_ops(&log, (1, 3), vec![opacity("c2", 0.5)]);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
    assert_eq!(take_gated(), 0, "not gated");
}

/// The internal half of `unjudged` (#721): alice lifts c3, bob (unseen) trims c1's start, then
/// alice, in one internal apply (not an undo: `r2`), trims c1's end and puts c3 back. The
/// judge would refuse her record at seen (bob changed c1), but an internal apply is never
/// judged (#703), so the gate passes it: it commutes with bob's trim, is hoisted below it, and
/// ours (an opacity on c2) is compared above it, not skipped.
#[test]
fn an_internal_record_of_ours_is_hoisted_without_the_gate() {
    use crate::common::with_clips;
    use fin_core::Edge;
    let mut log = Log::new(with_clips(&[10, 10, 10]));
    log.commit("alice", "r0", vec![lift("c3")]);
    log.commit("bob", "r1", vec![strict_trim("c1", Edge::Start, 2)]);
    let mut ops = vec![strict_trim("c1", Edge::End, -1)];
    ops.extend(log.inverses[0].clone());
    assert!(ops.iter().any(Op::is_internal), "an internal apply");
    assert!(
        log.judge(1, 2, ops.clone()).is_some(),
        "judged, refused at seen"
    );
    log.commit("alice", "r2", ops);
    take_gated();
    let got = commutes_ops(&log, (1, 3), vec![opacity("c2", 0.5)]);
    assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
    assert_eq!(take_gated(), 0, "not gated");
}
