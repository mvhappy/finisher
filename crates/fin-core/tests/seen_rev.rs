//! The seen-rev judgment (arch D41, #303; `rebase::seen`): a write is judged over the window
//! `(min(seenRev, baseRev), head]` against the records of other authors there. This file: the
//! entities a write changes or uses, what `since` names, and the properties. Addresses (track
//! positions, the track end, list slots) are in `seen_rev_pos.rs`; the harness is
//! `seen_support`.

use crate::common;
use crate::seen_support;

use common::gen4c::{TEST_SANS, asset_pin, catalog_pin, font_asset, pin, sha};
use common::moves::with_v2;
use common::*;
use fin_core::rebase::{Judge, SEEN_WINDOW_MAX, judge_rewinding, reasons, remap_conflict, rewind};
use fin_core::{
    AssetKind, AssetMove, AssetUpdate, BinAdd, ChangeKind, Edge, FontFace, FontFile, FontFormat,
    FontRepin, FontUnpin, ItemSplit, KeyframeRemove, MarkerAdd, MemIds, Op, Project, Rational,
    Resolution, Shift, TimelineAdd, TimelineRemove, TimelineRestore, TrackRemove, TrackRestore,
    apply_tx, rebase_tx,
};
use seen_support::*;

// ---- the entity rule ----

#[test]
fn other_authors_param_change_of_a_trimmed_item() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![opacity("c1", 0.5)]);
    let all = log.judge(0, 1, vec![trim("c1", Edge::End, secs(-2))]);
    let c = &all.clone().unwrap()[0];
    assert_eq!(
        one(all),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
    let s = since(c);
    assert_eq!((s.rev, s.author.as_str()), (1, "bob"));
    assert_eq!(s.changes.len(), 1, "{s:?}");
    assert_eq!(
        (s.changes[0].id.as_str(), s.changes[0].path.as_deref()),
        ("c1", Some("opacity"))
    );
    assert!(s.shifts.is_empty());
    // Seen after it: nothing to judge.
    assert_eq!(log.judge(1, 1, vec![trim("c1", Edge::End, secs(-2))]), None);
}

#[test]
fn same_edge_since_seen() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![trim("c1", Edge::End, secs(-2))]);
    let all = log.judge(0, 1, vec![trim("c1", Edge::End, secs(-1))]);
    assert_eq!(one(all), (0, reasons::SAME_EDGE.into(), Some("b1".into())));
}

#[test]
fn own_records_are_never_judged() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("alice", "a1", vec![opacity("c1", 0.5)]);
    log.commit("alice", "a2", vec![ins("$y", 0, 3)]);
    log.commit("alice", "a3", vec![trim("c2", Edge::End, secs(-1))]);
    let ops = vec![trim("c1", Edge::End, secs(-1)), overwrite("$x", 5, 8)];
    assert_eq!(log.judge(0, 2, ops), None);
}

#[test]
fn carved_neighbour_another_author_created() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![overwrite("$y", 12, 4)]);
    // Ours, written at the base, cuts the end of bob's item: its own diff names it. Its
    // position, inside bob's item, moved too, and names the conflict first.
    let all = log.judge(0, 1, vec![overwrite("$x", 14, 6)]);
    let s = since(&all.clone().expect("a conflict")[0]);
    assert_eq!(
        one(all),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
    assert!(
        s.changes.iter().any(|ch| ch.change == ChangeKind::Added),
        "{s:?}"
    );
}

#[test]
fn used_asset_changed_passes() {
    let mut log = Log::new(with_clips(&[10]));
    let bin: Op = BinAdd {
        id: "$b".into(),
        name: "Bin".into(),
        parent: None,
    }
    .into();
    let moved: Op = AssetMove {
        asset: "a1".into(),
        bin: Some("$b".into()),
    }
    .into();
    log.commit("bob", "b1", vec![bin, moved]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 10, 5)]), None);
}

#[test]
fn created_by_our_earlier_op_is_ours() {
    let mut log = Log::new(with_clips(&[10]));
    // Bob's clip, after our base, takes the id our `$x` was bound to there.
    log.commit("bob", "b1", vec![ins("$y", 20, 5)]);
    let ops = vec![ins("$x", 10, 5), trim("$x", Edge::End, secs(-1))];
    assert_eq!(log.judge(0, 0, ops), None);
}

#[test]
fn removed_wins_and_earliest_is_named() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![opacity("c1", 0.5)]);
    log.commit("carol", "k1", vec![opacity("c1", 0.7)]);
    let ops = || vec![trim("c1", Edge::End, secs(-1))];
    assert_eq!(
        one(log.judge(0, 2, ops())),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
    log.commit("dave", "d1", vec![delete("c1")]);
    assert_eq!(
        one(log.judge(0, 2, ops())),
        (0, reasons::REMOVED.into(), Some("d1".into()))
    );
}

#[test]
fn split_offset_after_a_start_trim() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(2))]);
    let split: Op = ItemSplit {
        item: "c1".into(),
        offset: secs(3),
        id: "$r".into(),
    }
    .into();
    assert_eq!(
        one(log.judge(0, 1, vec![split])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// `Test Sans` pinned to font asset `a1`'s face; ours updates the asset to another file, which
/// moves the pin with it (`follows`).
fn pinned() -> Project {
    let p = project();
    apply(
        &p,
        vec![font_asset("$f"), pin(TEST_SANS, asset_pin("$f"), None)],
    )
    .project
}

fn font_update() -> Op {
    AssetUpdate {
        id: "a1".into(),
        kind: AssetKind::Font,
        location: fin_core::AssetLocation::project("fonts/test-2.ttf"),
        fingerprint: format!("fp2:{}", "d".repeat(64)),
        content_hash: None,
        duration: None,
        video: None,
        audio: None,
        image: None,
        lottie: None,
        font: Some(FontFile {
            sha256: sha('d'),
            size: 1300,
            format: FontFormat::Ttf,
            faces: vec![FontFace {
                index: 0,
                family: "Test Sans".into(),
                weight: 400,
                italic: false,
                scripts: vec!["Latn".into()],
            }],
        }),
        lut: None,
        pins: Default::default(),
    }
    .into()
}

#[test]
fn followed_entity_removed_is_no_conflict() {
    let mut log = Log::new(pinned());
    log.commit("bob", "b1", vec![FontUnpin::new(TEST_SANS).into()]);
    assert_eq!(log.judge(0, 0, vec![font_update()]), None);
}

#[test]
fn followed_entity_same_param_is_a_conflict() {
    let mut log = Log::new(pinned());
    let repin: Op = FontRepin {
        key: TEST_SANS.into(),
        pin: catalog_pin("Test Sans", 400, &sha('e')),
    }
    .into();
    log.commit("bob", "b1", vec![repin]);
    assert_eq!(
        one(log.judge(0, 0, vec![font_update()])),
        (0, reasons::SAME_PARAM.into(), Some("b1".into()))
    );
}

#[test]
fn put_back_track_another_author_placed_on() {
    let p = with_v2(with_clips(&[10]));
    let t3 = p.timelines[0].tracks[2].clone();
    let mut log = Log::new(p);
    log.commit(
        "bob",
        "b1",
        vec![insert("$y", "t3", secs(0), "a1", secs(0), secs(5))],
    );
    let remove: Op = TrackRemove {
        track: "t3".into(),
        with_items: true,
    }
    .into();
    log.commit("alice", "a1", vec![remove]);
    // Ours puts back `t3` as alice saw it, without bob's clip.
    let restore: Op = TrackRestore {
        track: t3,
        timeline: "tl1".into(),
        index: 2,
    }
    .into();
    assert_eq!(
        one(log.judge(0, 2, vec![restore])),
        (0, reasons::SAME_PARAM.into(), Some("b1".into()))
    );
}

// ---- since: the record named and what of it met ours ----

/// Two records share a txId: the one that met ours is named by its own rev and diff.
#[test]
fn duplicate_tx_ids_name_the_record_that_met() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "dup", vec![opacity("c2", 0.5)]);
    log.commit("bob", "dup", vec![opacity("c1", 0.5)]);
    let all = log.judge(0, 0, vec![opacity("c1", 0.3)]);
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(
        one(all),
        (0, reasons::SAME_PARAM.into(), Some("dup".into()))
    );
    let s = since(&c);
    assert_eq!(s.rev, 2);
    assert!(s.changes.iter().all(|ch| ch.id == "c1"), "{:?}", s.changes);
    assert!(!s.changes.is_empty());
}

fn timeline(id: &str) -> Op {
    TimelineAdd {
        id: id.into(),
        name: "Second".into(),
        rate: secs(25),
        resolution: Resolution {
            width: 1920,
            height: 1080,
        },
    }
    .into()
}

/// Ours puts back a timeline as alice saw it; bob added a marker on it in between: the marker
/// is what `since.changes` names, though its change names no track or timeline.
#[test]
fn put_back_timeline_names_a_marker_added_on_it() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("alice", "a1", vec![timeline("$t")]);
    let tl = log.head().timelines[1].clone();
    let marker: Op = MarkerAdd {
        id: "$m".into(),
        timeline: tl.id.clone(),
        at: secs(2),
        duration: None,
        label: "intro".into(),
        color: None,
    }
    .into();
    log.commit("bob", "b1", vec![marker]);
    let remove: Op = TimelineRemove {
        timeline: tl.id.clone(),
    }
    .into();
    log.commit("alice", "a2", vec![remove]);
    let restore: Op = TimelineRestore {
        timeline: tl,
        index: 1,
    }
    .into();
    let all = log.judge(1, 3, vec![restore]);
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(one(all), (0, reasons::SAME_PARAM.into(), Some("b1".into())));
    let changes = since(&c).changes;
    assert!(
        changes.iter().any(|ch| ch.change == ChangeKind::Added),
        "{changes:?}"
    );
}

/// A remap names the first record after the base with its shifts on the op's track and its
/// changes of the entities the op names.
#[test]
fn remap_names_the_shifts_and_changes_that_met() {
    let p = with_v2(with_clips(&[10, 10]));
    let mut log = Log::new(p);
    log.commit(
        "bob",
        "b1",
        vec![
            ins("$y", 0, 3),
            insert("$z", "t3", secs(0), "a1", secs(0), secs(5)),
            opacity("c2", 0.5),
        ],
    );
    let ops = vec![opacity("c2", 0.3), overwrite("$x", 25, 5)];
    let t = mine("alice", "tx-mine", 0, ops);
    let (base, head) = (&log.states[0], log.head());
    let sent = fin_core::canonicalize(base, &t).unwrap();
    // The rebase over bob's opacity is a conflict of its own; judge the move alone.
    let moved = mine("alice", "tx-mine", 0, vec![overwrite("$x", 25, 5)]);
    let rb = rebase_tx(base, head, &moved, &log.records, &mut MemIds::after(head)).unwrap();
    let all = remap_conflict(&t.tx_id, &moved.ops, &rb.tx.ops, &log.records).unwrap();
    let s = since(all.first());
    assert_eq!(
        s.shifts,
        [Shift {
            track: "t1".into(),
            from: secs(0),
            by: secs(3),
            op: 0,
        }]
    );
    assert!(s.changes.is_empty(), "{:?}", s.changes);
    // An op that names an entity bob changed, and no position: his changes of it, his
    // shifts on the track he changed it on (`t1`), not those on `t3`.
    let mut differ = sent.ops.clone();
    differ[0] = opacity("c2", 0.4);
    let all = remap_conflict(&t.tx_id, &sent.ops, &differ, &log.records).unwrap();
    let s = since(all.first());
    assert_eq!(log.records[0].diff.shifts.len(), 2);
    assert!(s.shifts.iter().all(|s| s.track == "t1"), "{:?}", s.shifts);
    assert_eq!(s.shifts.len(), 1);
    assert!(!s.changes.is_empty());
    assert!(s.changes.iter().all(|ch| ch.id == "c2"), "{:?}", s.changes);
}

/// A stale write rebased over another author's record on another track is unchanged: no
/// remap.
#[test]
fn rebase_over_another_track_is_no_remap() {
    let mut log = Log::new(with_v2(with_clips(&[10])));
    log.commit(
        "bob",
        "b1",
        vec![insert("$y", "t3", secs(0), "a1", secs(0), secs(5))],
    );
    let t = mine("alice", "tx-mine", 0, vec![overwrite("$x", 5, 5)]);
    let (base, head) = (&log.states[0], log.head());
    let sent = fin_core::canonicalize(base, &t).unwrap();
    let rb = rebase_tx(base, head, &t, &log.records, &mut MemIds::after(head)).unwrap();
    assert_eq!(
        remap_conflict(&t.tx_id, &sent.ops, &rb.tx.ops, &log.records),
        None
    );
}

/// A position whose walk back to the base overflows is an error, never skipped: op 0 ripples
/// by a time whose denominator, with op 1's, overflows the frame mapping.
#[test]
fn overflowing_position_is_an_error() {
    let mut log = Log::new(with_v2(with_clips(&[10])));
    log.commit("bob", "b1", vec![opacity("c1", 0.5)]);
    let t = |n: i64, d: i64| Rational::new(n, d).unwrap();
    let (p, q) = (4_294_967_291, 4_294_967_279);
    let ops = vec![
        insert("$x", "t3", secs(0), "a1", secs(0), t(p + 1, p)),
        insert("$y", "t3", t(2 * q + 1, q), "a1", secs(0), secs(1)),
    ];
    let mine = mine("alice", "tx-mine", 1, ops);
    let frame = &log.states[1];
    let own = apply_tx(frame, &mine, &mut MemIds::after(frame))
        .unwrap()
        .diff;
    let w = log.window(0, 1);
    let got = Judge::new(&mine, &own, &w).map(|_| ());
    assert_eq!(got.unwrap_err().code, "TIME_OVERFLOW");
}

// ---- review fixes (#303 Task 2) ----

/// Bob's start trim moved every item-relative time of `c1`; alice's keyframe offset on its
/// effect was written before it.
#[test]
fn effect_keyframe_offset_after_an_unseen_start_trim() {
    let mut log = Log::new(with_fx(&[]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(2))]);
    let all = log.judge(0, 1, vec![key("c1", RADIUS, secs(5), 3.0)]);
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(
        one(all),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
    let s = since(&c);
    assert!(
        s.changes.iter().any(|ch| ch.id == "c1" && ch.by.is_some()),
        "{s:?}"
    );
    // Seen after it: nothing to judge.
    assert_eq!(log.judge(1, 1, vec![key("c1", RADIUS, secs(5), 3.0)]), None);
}

#[test]
fn item_keyframe_offset_after_an_unseen_start_trim() {
    let mut log = Log::new(with_fx(&[]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(2))]);
    assert_eq!(
        one(log.judge(0, 1, vec![key("c1", "opacity", secs(5), 0.5)])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// Keys at 3 and 5; bob trims 2 s from the start: at the base the key alice saw at 5 is at 3,
/// and canonicalising her time-form removal there picks it. The offset as sent is judged.
#[test]
fn time_form_keyframe_removal_is_judged_as_sent() {
    let mut log = Log::new(with_fx(&[3, 5]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(2))]);
    let unkey: Op = KeyframeRemove::timed("c1", RADIUS, secs(3)).into();
    assert_eq!(
        one(log.judge(0, 1, vec![unkey])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// Bob removes the empty track `t3` and undoes it; alice, who saw neither, inserts onto it.
#[test]
fn removal_undone_since_seen_is_still_removed() {
    let p = with_v2(with_clips(&[10]));
    let t3 = p.timelines[0].tracks[2].clone();
    let mut log = Log::new(p);
    let remove: Op = TrackRemove {
        track: "t3".into(),
        with_items: true,
    }
    .into();
    log.commit("bob", "b1", vec![remove]);
    let restore: Op = TrackRestore {
        track: t3,
        timeline: "tl1".into(),
        index: 2,
    }
    .into();
    log.commit("bob", "b2", vec![restore]);
    let ins_t3 = || vec![insert("$x", "t3", secs(0), "a1", secs(0), secs(5))];
    assert_eq!(
        one(log.judge(0, 2, ins_t3())),
        (0, reasons::REMOVED.into(), Some("b1".into()))
    );
    // Seen the restore: nothing to judge.
    assert_eq!(log.judge(2, 2, ins_t3()), None);
}

/// Bob, in one record, moves the asset into a bin and removes the destination track: the
/// insert only uses the asset, so `since` names the removal alone.
#[test]
fn removed_since_names_the_removal_only() {
    let mut log = Log::new(with_v2(with_clips(&[10])));
    let bin: Op = BinAdd {
        id: "$b".into(),
        name: "Bin".into(),
        parent: None,
    }
    .into();
    let moved: Op = AssetMove {
        asset: "a1".into(),
        bin: Some("$b".into()),
    }
    .into();
    let remove: Op = TrackRemove {
        track: "t3".into(),
        with_items: true,
    }
    .into();
    log.commit("bob", "b1", vec![bin, moved, remove]);
    // Planned before the removal: the entity rule reads the whole window.
    let all = log.judge(
        0,
        0,
        vec![insert("$x", "t3", secs(0), "a1", secs(0), secs(5))],
    );
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(one(all), (0, reasons::REMOVED.into(), Some("b1".into())));
    let ids: Vec<String> = since(&c).changes.into_iter().map(|ch| ch.id).collect();
    assert_eq!(ids, ["t3"]);
}

/// An early opacity edit, then another author's trim of the same edge: `SAME_EDGE` wins.
#[test]
fn same_edge_outranks_an_earlier_change() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![opacity("c1", 0.5)]);
    log.commit("carol", "k1", vec![trim("c1", Edge::End, secs(-2))]);
    assert_eq!(
        one(log.judge(0, 2, vec![trim("c1", Edge::End, secs(-1))])),
        (0, reasons::SAME_EDGE.into(), Some("k1".into()))
    );
}

/// The store's fresh apply of alice's insert onto `t2` failed (bob removed it): the failed
/// op's named footprint is judged without replaying it, under its own index.
#[test]
fn failed_op_is_judged_by_what_it_names() {
    let mut log = Log::new(with_clips(&[10]));
    let remove: Op = TrackRemove {
        track: "t2".into(),
        with_items: true,
    }
    .into();
    log.commit("bob", "b1", vec![remove]);
    let t = mine(
        "alice",
        "tx-mine",
        1,
        vec![
            opacity("c1", 0.5),
            insert("$x", "t2", secs(0), "a1", secs(0), secs(5)),
        ],
    );
    let all = Judge::failed_op(&t, 1, &log.window(0, 1))
        .unwrap()
        .expect("a conflict")
        .into_vec();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(
        (
            all[0].op_index,
            all[0].reason.as_str(),
            all[0].against_tx.as_deref()
        ),
        (1, reasons::REMOVED, Some("b1"))
    );
    // Seen the removal: nothing to judge.
    assert_eq!(Judge::failed_op(&t, 1, &log.window(1, 1)).unwrap(), None);
}

// ---- review of the state judgment (#303 Task 2) ----

/// Bob sets c1's opacity; alice lifts c1 and undoes it (her undo puts back c1 as bob left
/// it). Her opacity, from a cursor before bob's, overwrites his: the put-back hides nothing.
#[test]
fn own_put_back_does_not_hide_an_earlier_change() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![opacity("c1", 0.3)]);
    log.commit("alice", "a1", vec![lift("c1")]);
    let undo = log.inverses[1].clone();
    log.commit("alice", "a2", undo);
    assert_eq!(
        one(log.judge(0, 3, vec![opacity("c1", 0.8)])),
        (0, reasons::SAME_PARAM.into(), Some("b1".into()))
    );
}

/// A failed op that creates under a literal id (a pin of a key) meets the record of another
/// author that pinned that key.
#[test]
fn failed_op_creating_a_literal_id_another_author_made() {
    let mut log = Log::new(with_clips(&[10]));
    let theirs = pin(TEST_SANS, catalog_pin("Test Sans", 400, &sha('e')), None);
    log.commit("bob", "b1", vec![theirs]);
    let ours = pin(TEST_SANS, catalog_pin("Test Sans", 400, &sha('f')), None);
    let t = mine("alice", "tx-mine", 1, vec![ours]);
    let all = Judge::failed_op(&t, 0, &log.window(0, 1))
        .unwrap()
        .expect("a conflict")
        .into_vec();
    assert_eq!(
        (all[0].reason.as_str(), all[0].against_tx.as_deref()),
        (reasons::CHANGED_SINCE_SEEN, Some("b1"))
    );
}

/// The judge refuses a window it was not stepped through whole, and a rewind whose state at
/// the base is not the window's base.
#[test]
fn judge_checks_the_window_it_was_stepped_through() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![opacity("c1", 0.3)]);
    let t = mine("alice", "tx-mine", 1, vec![opacity("c1", 0.8)]);
    let own = fin_core::apply_tx(log.head(), &t, &mut MemIds::after(log.head()))
        .unwrap()
        .diff;
    let w = log.window(0, 1);
    let judge = Judge::new(&t, &own, &w).unwrap();
    assert!(judge.finish().is_err(), "record 1 never stepped");
    let mut judge = Judge::new(&t, &own, &w).unwrap();
    let wrong = &log.states[0];
    assert!(judge.step(0, wrong, wrong).is_err(), "the base is the head");
}

/// Alice makes a style from `st1`, as she read it; bob had changed `st1` since: her copy
/// would take his value unseen.
#[test]
fn style_made_from_one_changed_since() {
    let style = |id: &str, from: Option<&str>| -> Op {
        fin_core::StyleAdd {
            id: id.into(),
            name: id.trim_start_matches('$').into(),
            from: from.map(str::to_string),
            set: Default::default(),
            safe_area: None,
            origin: None,
        }
        .into()
    };
    let p = apply(&with_clips(&[10]), vec![style("$a", None)]).project;
    let mut log = Log::new(p);
    let set: Op = fin_core::StyleSet {
        style: "st1".into(),
        path: "text.size".into(),
        value: Some(fin_core::ParamValue::Number(30.0)),
    }
    .into();
    log.commit("bob", "b1", vec![set]);
    assert_eq!(
        one(log.judge(0, 1, vec![style("$b", Some("st1"))])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// Bob sets c1's opacity to the value it had: the state is the same, but his record names
/// c1, which alice's write changes too.
#[test]
fn a_set_to_the_same_value_is_still_met() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![opacity("c1", 1.0)]);
    assert_eq!(log.states[0], log.states[1]);
    assert_eq!(
        one(log.judge(0, 1, vec![opacity("c1", 0.5)])),
        (0, reasons::SAME_PARAM.into(), Some("b1".into()))
    );
}

/// Bob pins `Test Sans` to font asset `a1`; alice, who did not see the pin, updates `a1`,
/// which moves every pin of it with the file (`follows`): she would rewrite bob's new pin.
#[test]
fn followed_entity_created_since_is_a_conflict() {
    let p = apply(&project(), vec![font_asset("$f")]).project;
    let mut log = Log::new(p);
    log.commit("bob", "b1", vec![pin(TEST_SANS, asset_pin("a1"), None)]);
    let (op, _, rec) = one(log.judge(0, 1, vec![font_update()]));
    assert_eq!((op, rec.as_deref()), (0, Some("b1")));
}

/// c1, c2 and c5 are linked (`g`); alice takes c1 out alone (an internal `item.remove`), bob
/// unlinks the rest, and alice's undo puts c1 back into the group bob dissolved.
#[test]
fn put_back_of_a_linked_item_reads_its_group() {
    use common::moves::{link, linked, unlink};
    let p = apply(
        &linked(10),
        vec![
            unlink("lk1"),
            insert("$e", "t3", secs(0), "a1", secs(0), secs(4)),
            link(&["c1", "c2", "$e"], "$g"),
        ],
    )
    .project;
    let g = p.timelines[0].tracks[0].items[0]
        .common
        .link
        .clone()
        .unwrap();
    let mut log = Log::new(p);
    let remove: Op = fin_core::ItemRemove {
        id: "c1".into(),
        mode: fin_core::DeleteMode::Lift,
    }
    .into();
    log.commit("alice", "a1", vec![remove]);
    log.commit("bob", "b1", vec![unlink(&g)]);
    let undo = log.inverses[0].clone();
    let (op, reason, rec) = one(log.judge(1, 2, undo));
    assert_eq!(
        (op, reason.as_str(), rec.as_deref()),
        (0, reasons::REMOVED, Some("b1"))
    );
}

// ---- the window's cap and its rewind ----

/// The CONFLICT reason and `againstTx` of `e`.
fn reason_of(e: &fin_core::CoreError) -> (&str, &str, &serde_json::Value) {
    (
        e.code.as_str(),
        e.details["reason"].as_str().unwrap_or_default(),
        &e.details["againstTx"],
    )
}

/// A window of more than `SEEN_WINDOW_MAX` records is not judged: `SEEN_TOO_OLD`, naming no
/// record (owner decision 2026-11-24, #609). One of exactly `SEEN_WINDOW_MAX` is judged.
#[test]
fn window_past_the_cap_is_seen_too_old() {
    assert_eq!(SEEN_WINDOW_MAX, 1024);
    let mut log = Log::new(with_clips(&[10]));
    for r in 0..=SEEN_WINDOW_MAX {
        let v = if r % 2 == 0 { 0.25 } else { 0.75 };
        log.commit("bob", &format!("b{r}"), vec![opacity("c1", v)]);
    }
    let head = log.records.len() as u64;
    let t = mine("alice", "tx-mine", head, vec![opacity("c1", 0.5)]);
    let own = apply_tx(log.head(), &t, &mut MemIds::after(log.head()))
        .unwrap()
        .diff;
    let inverses: Vec<&[Op]> = log.inverses.iter().map(Vec::as_slice).collect();
    let e = judge_rewinding(&t, &own, &log.window(0, head), log.head(), &inverses)
        .expect_err("a window past the cap");
    assert_eq!(
        reason_of(&e),
        ("CONFLICT", reasons::SEEN_TOO_OLD, &serde_json::Value::Null)
    );
    // At the cap it is judged: the first of bob's records it meets is named.
    let all = judge_rewinding(&t, &own, &log.window(1, head), log.head(), &inverses[1..])
        .unwrap()
        .expect("a conflict")
        .into_vec();
    assert_eq!(
        (all[0].reason.as_str(), all[0].against_tx.as_deref()),
        (reasons::SAME_PARAM, Some("b1"))
    );
}

/// An inverse that does not apply leaves the window unjudgeable: `SEEN_TOO_OLD`, and no state
/// it left half rewound is handed on (its second op fails after its first applied).
#[test]
fn an_inverse_that_fails_is_seen_too_old() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![opacity("c1", 0.3)]);
    log.commit("bob", "b2", vec![opacity("c1", 0.6)]);
    let broken = vec![opacity("c1", 1.0), opacity("nope", 1.0)];
    let inverses: Vec<&[Op]> = vec![&broken, &log.inverses[1]];
    let mut stepped = Vec::new();
    let e = rewind("tx-mine", log.head(), &inverses, |i, before, after| {
        assert_eq!(
            (before, after),
            (&log.states[i], &log.states[i + 1]),
            "record {i}"
        );
        stepped.push(i);
        Ok(())
    })
    .expect_err("record 0's inverse fails");
    assert_eq!(
        reason_of(&e),
        ("CONFLICT", reasons::SEEN_TOO_OLD, &serde_json::Value::Null)
    );
    assert_eq!(stepped, [1], "only the record rewound whole");
}

/// An inverse that names a new entity by a placeholder takes its id past those of the state
/// it is replayed on, as `MemIds::after` of that state gives it; the states around every
/// record still follow the inverses.
#[test]
fn an_inverse_taking_an_id_takes_the_next_one() {
    let tl = with_clips(&[10]).timelines[0].id.clone();
    let marker = |label: &str| -> Op {
        MarkerAdd {
            id: "$m".into(),
            timeline: tl.clone(),
            at: secs(2),
            duration: None,
            label: label.into(),
            color: None,
        }
        .into()
    };
    // `m1` is taken: counters not counted from the state would hand it out again.
    let mut log = Log::new(apply(&with_clips(&[10]), vec![marker("intro")]).project);
    log.commit("bob", "b1", vec![opacity("c1", 0.3)]);
    log.commit("bob", "b2", vec![opacity("c1", 0.6)]);
    let mut taking = log.inverses[1].clone();
    taking.push(marker("back"));
    let want = fin_core::IdAlloc::next(&mut MemIds::after(log.head()), fin_core::IdKind::Marker);
    assert_ne!(want, "m1");
    let inverses: Vec<&[Op]> = vec![&log.inverses[0], &taking];
    let mut seen = Vec::new();
    rewind("tx-mine", log.head(), &inverses, |i, before, after| {
        let markers = |p: &Project| -> Vec<String> {
            let mut all: Vec<String> = p.timelines[0]
                .markers
                .iter()
                .map(|m| m.id.clone())
                .collect();
            all.sort();
            all
        };
        seen.push((i, markers(before), markers(after)));
        Ok(())
    })
    .unwrap();
    let (old, new) = (vec!["m1".to_string()], vec!["m1".to_string(), want]);
    assert_eq!(seen, [(1, new.clone(), old), (0, new.clone(), new)]);
}

/// Counted from the state being rewound, not the head: bob adds `m2` and then removes it, so
/// the head's counters would hand `m2` out again to record 0's inverse, which runs where `m2`
/// still is.
#[test]
fn an_inverse_below_a_removal_counts_ids_from_its_own_state() {
    let tl = with_clips(&[10]).timelines[0].id.clone();
    let marker = |label: &str| -> Op {
        MarkerAdd {
            id: "$m".into(),
            timeline: tl.clone(),
            at: secs(2),
            duration: None,
            label: label.into(),
            color: None,
        }
        .into()
    };
    let mut log = Log::new(apply(&with_clips(&[10]), vec![marker("intro")]).project);
    log.commit("bob", "b1", vec![marker("outro")]);
    let removal: Op = fin_core::MarkerRemove {
        marker: "m2".into(),
    }
    .into();
    log.commit("bob", "b2", vec![removal]);
    let mut taking = log.inverses[0].clone();
    taking.push(marker("back"));
    let next =
        |p: &Project| fin_core::IdAlloc::next(&mut MemIds::after(p), fin_core::IdKind::Marker);
    assert_eq!(
        (next(&log.states[1]), next(log.head())),
        ("m3".into(), "m2".into())
    );
    let inverses: Vec<&[Op]> = vec![&taking, &log.inverses[1]];
    let mut seen = Vec::new();
    rewind("tx-mine", log.head(), &inverses, |i, before, _| {
        let mut all: Vec<String> = before.timelines[0]
            .markers
            .iter()
            .map(|m| m.id.clone())
            .collect();
        all.sort();
        seen.push((i, all));
        Ok(())
    })
    .unwrap();
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(seen, [(1, ids(&["m1", "m2"])), (0, ids(&["m1", "m3"]))]);
}
