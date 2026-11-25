//! Fixed histories for the judge's reads (#635): in each, alice's write does not commute with
//! a record of bob's she did not see, so the judge must refuse it. Each pins one read the
//! random histories seldom or never reach; without it the judge passes the write and the
//! oracle ([`super::commutes_ops`]) fails on the sides it then compares.

use super::*;
use crate::common::moves::{link, linked, move_to, unlink};
use crate::common::{apply, insert, secs, with_clips};
use fin_core::{DeleteMode, Edge, InsertMode, ItemRemove};

/// `got` is a refusal: what the oracle says when the judge refused.
fn refused(got: Result<Case, TestCaseError>) {
    assert!(matches!(got, Ok(Case::Refused)), "{got:?}");
}

/// Bob sets c1's opacity to the value it had: the state is the same, but his record names c1.
/// Applied below it, ours' opacity is put back by his set: the rule that an entity a record
/// names is met even where its value came back.
#[test]
fn a_set_to_the_value_it_had() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![opacity("c1", 1.0)]);
    assert_eq!(log.states[0], log.states[1]);
    refused(commutes_ops(&log, (0, 1), vec![opacity("c1", 0.5)]));
}

/// Bob lifts c2 [10,20); ours overwrites [12,14), inside it as alice read it: applied there,
/// ours would split c2. The moved-since-seen read.
#[test]
fn an_overwrite_inside_an_item_bob_lifted() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![lift("c2")]);
    refused(commutes_ops(&log, (0, 1), vec![overwrite("$n", 12, 2)]));
}

/// Bob lifts c2 [10,20); ours overwrites [9,21), wholly covering c2 as alice read it. Passed,
/// ours removes c2 below bob's lift, which then fails: what his record changed, ours took away
/// (once excused as `Depends`, #702).
#[test]
fn an_overwrite_wholly_covering_an_item_bob_lifted() {
    let mut log = Log::new(with_clips(&[10, 10, 10]));
    log.commit("bob", "b1", vec![lift("c2")]);
    let ours = vec![overwrite("$n", 9, 12)];
    refused(commutes_ops(&log, (0, 1), ours.clone()));
    let got = passed_commutes(&log, (0, 1), ours);
    assert!(
        got.as_ref()
            .is_err_and(|e| e.to_string().contains("ours removes below bob's records")),
        "{got:?}"
    );
}

/// Bob trims c2's start by 2 s, leaving a gap after c1; ours grows c1's end by 2 s, which as
/// alice read it carved c2: the neighbour read.
#[test]
fn a_trim_into_a_neighbour_bob_trimmed() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![strict_trim("c2", Edge::Start, 2)]);
    refused(commutes_ops(
        &log,
        (0, 1),
        vec![strict_trim("c1", Edge::End, 2)],
    ));
}

/// c3 was lifted before alice read (a gap [20,30)); bob lifts c2 (the gap is [10,30)), then
/// ripples 8 s in at 0. Ours overwrites [24,26): in a gap both before and after his ripple,
/// but read back through it, [16,18), inside c2 as alice read it: the read back through bob's
/// shifts (`seen_pos::back`).
#[test]
fn a_place_read_back_through_bobs_ripple() {
    let mut log = Log::new(with_clips(&[10, 10, 10, 10]));
    log.commit("bob", "b0", vec![lift("c3")]);
    log.commit("bob", "b1", vec![lift("c2")]);
    log.commit("bob", "b2", vec![ins("$x", 0, 8)]);
    refused(commutes_ops(&log, (1, 3), vec![overwrite("$n", 24, 2)]));
}

/// Bob lifts c2 [10,20); alice ripples 40 s in at 0, then overwrites [52,56): past the end as
/// bob's record left the track, but read back through her own ripple, [12,16), inside c2 as
/// she read it: the read back through her own records (`seen_pos::back`).
#[test]
fn a_place_read_back_through_our_own_ripple() {
    let mut log = Log::new(with_clips(&[10, 10, 10]));
    log.commit("bob", "b1", vec![lift("c2")]);
    log.commit("alice", "a1", vec![ins("$x", 0, 40)]);
    refused(commutes_ops(&log, (0, 2), vec![overwrite("$n", 52, 4)]));
}

/// c1 on `t1` is linked with c2 on `t2`; bob lifts `z` [8,30) on `t2`. Ours moves c1 to 12 on
/// `t1`, overwriting: c2 goes with it to [12,16) on `t2`, inside `z` as alice read it. Her
/// place on `t1` saw nothing of bob's: the linked member's leg. No shift of bob's is on a track
/// the move places on, so the oracle reads its places as it does any other op's: passed, the
/// write would split `z` below bob's lift, the oracle's failure the random runs see (#702).
#[test]
fn a_linked_member_lands_where_bob_lifted() {
    let p = apply(
        &linked(40),
        vec![insert("$z", "t2", secs(8), "a2", secs(0), secs(22))],
    )
    .project;
    let mut log = Log::new(p);
    log.commit("bob", "b1", vec![lift("c5")]);
    let ours = vec![move_to("c1", "t1", secs(12), InsertMode::Overwrite)];
    refused(commutes_ops(&log, (0, 1), ours.clone()));
    let got = passed_commutes(&log, (0, 1), ours);
    assert!(
        got.as_ref()
            .is_err_and(|e| e.to_string().contains("ours splits an item below bob's")),
        "{got:?}"
    );
}

/// c1, c2 and `e` are linked (`g`); alice takes c1 out alone, bob unlinks the rest, and
/// alice's undo puts c1 back into the group bob dissolved: applied below his unlink, his
/// unlink takes c1 out of the group too. The put-back's group read.
#[test]
fn a_put_back_into_a_group_bob_dissolved() {
    let p = apply(
        &linked(10),
        vec![
            unlink("lk1"),
            insert("$e", "t3", secs(0), "a1", secs(0), secs(4)),
            link(&["c1", "c2", "$e"], "$g"),
        ],
    )
    .project;
    let mut log = Log::new(p);
    let remove: Op = ItemRemove {
        id: "c1".into(),
        mode: DeleteMode::Lift,
    }
    .into();
    log.commit("alice", "a1", vec![remove]);
    let g = log.states[0].timelines[0].tracks[0].items[0]
        .common
        .link
        .clone()
        .unwrap();
    log.commit("bob", "b1", vec![unlink(&g)]);
    refused(commutes_ops(&log, (1, 2), log.inverses[0].clone()));
}
