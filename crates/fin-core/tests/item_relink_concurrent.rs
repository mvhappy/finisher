//! `item.relink` (plan 6E Task 28) beside what the module docs say it meets: a concurrent
//! slip, move (onto a track locked since too) and split of the item, under rebase and merge;
//! a relink inside a nested timeline; an undo or revert of a relink after the old asset was
//! removed; the restore of a deleted relinked item; and an `asset.update` that shortens the new
//! asset, made before the relink.

use crate::common;

use std::collections::BTreeMap;

use common::memlog::MemLog;
use common::moves::{move_to, with_v2};
use common::stale::{conflict_reason, rebase_over};
use common::*;
use fin_core::{
    AssetAdd, AssetKind, AssetUpdate, AudioInfo, InsertMode, Item, ItemBody, ItemRelink, ItemSlip,
    ItemSplit, Op, ParamValue, Project, Rational, Resolution, TimelineAdd, TrackAdd, TrackKind,
    TrackSet, VideoInfo,
};

fn relink(item: &str, asset: &str) -> Op {
    ItemRelink {
        item: item.into(),
        asset: asset.into(),
    }
    .into()
}

fn slip(item: &str, delta: Rational) -> Op {
    ItemSlip {
        item: item.into(),
        delta,
    }
    .into()
}

fn split(item: &str, offset: Rational) -> Op {
    ItemSplit {
        item: item.into(),
        offset,
        id: "$r".into(),
    }
    .into()
}

fn lock(track: &str) -> Op {
    TrackSet {
        track: track.into(),
        path: "lock".into(),
        value: Some(ParamValue::Bool(true)),
    }
    .into()
}

fn video() -> VideoInfo {
    VideoInfo::coded(1920, 1080, secs(30))
}

fn audio() -> AudioInfo {
    AudioInfo {
        sample_rate: 48_000,
        channels: 2,
    }
}

/// A video and audio media asset `id` (a `$name`), `duration` long.
fn media(id: &str, duration: Rational) -> Op {
    AssetAdd::media(
        id,
        fin_core::AssetLocation::project(format!("media/{}.mov", id.trim_start_matches('$'))),
        duration,
        Some(video()),
        Some(audio()),
        fp_of(id),
    )
    .into()
}

/// The file of media asset `asset` replaced by one `duration` long.
fn shorten(asset: &str, duration: Rational) -> Op {
    AssetUpdate {
        id: asset.into(),
        kind: AssetKind::Media,
        location: fin_core::AssetLocation::project("media/short.mov"),
        fingerprint: fp_of("short"),
        content_hash: None,
        duration: Some(duration),
        video: Some(video()),
        audio: Some(audio()),
        image: None,
        lottie: None,
        font: None,
        lut: None,
        pins: BTreeMap::new(),
    }
    .into()
}

/// Clips `c1` (5 s from 0) and `c2` (3 s from 10) of `a1` (100 s) on `t1`, `a2` (100 s) and
/// `a3` (6 s), and an empty video track `t3`.
fn base() -> Project {
    let p = with_sourced(&[(5, 0), (3, 10)]);
    let p = apply(&p, vec![media("$b", secs(100)), media("$d", secs(6))]).project;
    assert!(p.assets.contains_key("a2") && p.assets.contains_key("a3"));
    with_v2(p)
}

/// Every item on the timelines, by id.
fn item<'a>(p: &'a Project, id: &str) -> &'a Item {
    p.timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .flat_map(|t| &t.items)
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("no item {id}"))
}

/// The asset each clip on `t1` shows, in order.
fn assets_on_t1(p: &Project) -> Vec<(String, String)> {
    p.timelines[0].tracks[0]
        .items
        .iter()
        .map(|i| (i.id.clone(), i.body.asset().unwrap().to_string()))
        .collect()
}

#[test]
fn rebased_beside_a_slip() {
    let p = base();
    // A slip that still fits a3 (6 s): c1 reads 1..6. Both orders compose.
    for (theirs, ours) in [
        (slip("c1", secs(1)), relink("c1", "a3")),
        (relink("c1", "a3"), slip("c1", secs(1))),
    ] {
        let r = rebase_over(&p, vec![theirs], vec![ours]).unwrap();
        let c1 = clip(&r.applied.project, "c1");
        assert_eq!((c1.asset.as_str(), c1.source_in), ("a3", secs(1)));
    }
    // One past its end (2..7): the relink does not check the range, so over the slip it
    // composes (eval warns SOURCE_OUT_OF_RANGE); the slip over the relink meets its own check.
    let r = rebase_over(&p, vec![slip("c1", secs(2))], vec![relink("c1", "a3")]).unwrap();
    let c1 = clip(&r.applied.project, "c1");
    assert_eq!((c1.asset.as_str(), c1.source_in), ("a3", secs(2)));
    let e = rebase_over(&p, vec![relink("c1", "a3")], vec![slip("c1", secs(2))]).unwrap_err();
    assert_eq!(conflict_reason(&e), "INVALID_RANGE", "{e:?}");
}

#[test]
fn rebased_beside_a_move() {
    let p = base();
    // c1 moved to t3: the relink follows the item there, both orders.
    for (theirs, ours) in [
        (
            move_to("c1", "t3", secs(20), InsertMode::Ripple),
            relink("c1", "a2"),
        ),
        (
            relink("c1", "a2"),
            move_to("c1", "t3", secs(20), InsertMode::Ripple),
        ),
    ] {
        let r = rebase_over(&p, vec![theirs], vec![ours]).unwrap();
        let c1 = item(&r.applied.project, "c1");
        assert_eq!(c1.body.asset(), Some("a2"));
        assert_eq!(c1.start, secs(20));
        assert!(
            r.applied.project.timelines[0].tracks[2]
                .items
                .iter()
                .any(|i| i.id == "c1")
        );
    }
    // Moved onto t3 and t3 locked since: the relink is refused where it re-runs.
    let e = rebase_over(
        &p,
        vec![
            move_to("c1", "t3", secs(20), InsertMode::Ripple),
            lock("t3"),
        ],
        vec![relink("c1", "a2")],
    )
    .unwrap_err();
    assert_eq!(conflict_reason(&e), "TRACK_LOCKED", "{e:?}");
}

/// Review S1: the split copies the item's asset to its right part, so a relink beside it
/// conflicts rather than leaving the right part on the old asset.
#[test]
fn rebased_beside_a_split_conflicts() {
    let p = base();
    for (theirs, ours) in [
        (split("c1", secs(2)), relink("c1", "a2")),
        (relink("c1", "a2"), split("c1", secs(2))),
    ] {
        let e = rebase_over(&p, vec![theirs.clone()], vec![ours.clone()]).unwrap_err();
        assert_eq!(
            conflict_reason(&e),
            "SAME_PARAM",
            "{theirs:?} then {ours:?}: {e:?}"
        );
    }
    // A split of the other item composes.
    let r = rebase_over(&p, vec![split("c2", secs(1))], vec![relink("c1", "a2")]).unwrap();
    let on = assets_on_t1(&r.applied.project);
    assert_eq!(on[0], ("c1".into(), "a2".into()));
    assert!(on[1..].iter().all(|(_, a)| a == "a1"), "{on:?}");
    // In one transaction, a relink of both parts after the split repoints all of them.
    let a = apply(
        &p,
        vec![split("c1", secs(2)), relink("c1", "a2"), relink("$r", "a2")],
    );
    let on = assets_on_t1(&a.project);
    assert_eq!(
        &on[..2],
        [
            ("c1".into(), "a2".into()),
            (a.bindings["$r"].clone(), "a2".into())
        ]
    );
}

#[test]
fn merged_beside_a_split_conflicts() {
    for (br, main) in [
        (relink("c1", "a2"), split("c1", secs(2))),
        (split("c1", secs(2)), relink("c1", "a2")),
    ] {
        let mut log = MemLog::new(base());
        log.fork("br", "main", 0);
        log.commit("br", "b1", "alice", vec![br.clone()]);
        log.commit("main", "m1", BOB, vec![main.clone()]);
        let err = log.merge("br", "main", "alice", "mg", false).unwrap_err();
        let c = &err.details["conflicts"][0];
        assert_eq!(
            (c["txId"].as_str(), c["reason"].as_str()),
            (Some("b1"), Some("SAME_PARAM")),
            "{br:?} over {main:?}: {err:?}"
        );
    }
}

#[test]
fn merged_beside_a_slip_or_a_move() {
    for main in [
        slip("c1", secs(1)),
        move_to("c1", "t3", secs(20), InsertMode::Ripple),
    ] {
        let mut log = MemLog::new(base());
        log.fork("br", "main", 0);
        log.commit("br", "b1", "alice", vec![relink("c1", "a3")]);
        log.commit("main", "m1", BOB, vec![main.clone()]);
        log.merge("br", "main", "alice", "mg", false).unwrap();
        assert_eq!(
            item(&log.state("main"), "c1").body.asset(),
            Some("a3"),
            "{main:?}"
        );
    }
}

#[test]
fn relink_inside_a_nested_timeline() {
    let p = apply(
        &base(),
        vec![
            TimelineAdd {
                id: "$tl".into(),
                name: "Nested".into(),
                rate: secs(30),
                resolution: Resolution {
                    width: 1920,
                    height: 1080,
                },
            }
            .into(),
            TrackAdd {
                id: "$tk".into(),
                timeline: "$tl".into(),
                kind: TrackKind::Video,
                index: None,
                name: None,
            }
            .into(),
            insert("$in", "$tk", secs(0), "a1", secs(0), secs(4)),
            fin_core::ItemInsert {
                id: "$n".into(),
                track: "t3".into(),
                at: secs(0),
                duration: secs(4),
                mode: InsertMode::Ripple,
                body: ItemBody::Nested {
                    timeline: "$tl".into(),
                    source_in: secs(0),
                },
            }
            .into(),
        ],
    );
    let inner = a_binding(&p, "$in");
    let p = p.project;
    let a = golden_apply(&p, vec![relink(&inner, "a2")]);
    assert_eq!(item(&a.project, &inner).body.asset(), Some("a2"));
    let c = &a.diff.changes[0];
    assert_eq!(
        (c.id.as_str(), c.path.as_deref()),
        (inner.as_str(), Some("asset"))
    );
    // The host timeline is untouched.
    assert_eq!(a.project.timelines[0], p.timelines[0]);
}

fn a_binding(a: &fin_core::Applied, name: &str) -> String {
    a.bindings[name].clone()
}

/// The relinks of 6E Task 28 (both items onto a2), then the old asset removed by another.
#[test]
fn undo_of_a_relink_after_the_old_asset_was_removed() {
    let mut log = MemLog::new(base());
    log.commit(
        "main",
        "e1",
        "alice",
        vec![relink("c1", "a2"), relink("c2", "a2")],
    );
    log.commit("main", "b1", BOB, vec![Op::AssetRemove { id: "a1".into() }]);
    let before = log.head_seq("main");
    let err = log.undo("main", "alice", "u1").unwrap_err();
    assert_eq!(err.code, "CONFLICT", "{err:?}");
    let c = &err.details["conflicts"][0];
    assert_eq!(
        (c["reason"].as_str(), c["againstTx"].as_str()),
        (Some("REMOVED"), Some("b1"))
    );
    assert_eq!(log.head_seq("main"), before, "nothing appended");
}

#[test]
fn revert_of_a_merged_relink_after_the_old_asset_was_removed() {
    let mut log = MemLog::new(base());
    log.fork("br", "main", 0);
    log.commit(
        "br",
        "e1",
        "alice",
        vec![relink("c1", "a2"), relink("c2", "a2")],
    );
    log.merge("br", "main", "carol", "m", false).unwrap();
    log.commit("main", "b1", BOB, vec![Op::AssetRemove { id: "a1".into() }]);
    let err = log.revert("m", "main", "carol", "v1").unwrap_err();
    assert_eq!(err.code, "CONFLICT", "{err:?}");
    let c = &err.details["conflicts"][0];
    assert_eq!(
        (c["reason"].as_str(), c["againstTx"].as_str()),
        (Some("REMOVED"), Some("b1")),
        "{err:?}"
    );
}

#[test]
fn restore_of_a_deleted_relinked_item_carries_the_new_asset() {
    let p = base();
    let mut log = MemLog::new(p.clone());
    log.commit("main", "e1", "alice", vec![relink("c1", "a2")]);
    let relinked = log.state("main");
    log.commit("main", "e2", "alice", vec![delete("c1")]);
    log.undo("main", "alice", "u1").unwrap();
    assert_eq!(log.state("main"), relinked);
    assert_eq!(clip(&log.state("main"), "c1").asset, "a2");
    // The restore uses a2: one rebased over its removal is REMOVED.
    let r = apply(&p, vec![relink("c1", "a2")]).project;
    let d = apply(&r, vec![delete("c1")]);
    let e = rebase_over(
        &d.project,
        vec![Op::AssetRemove { id: "a2".into() }],
        d.inverse.clone(),
    )
    .unwrap_err();
    assert_eq!(conflict_reason(&e), "REMOVED", "{e:?}");
}

/// An `asset.update` made before the relink, when nothing showed a2, that shortens a2 below
/// what c1 reads: refused as `tooShort` where it re-runs over the relink.
#[test]
fn a_shortening_update_rebased_over_the_relink_is_too_short() {
    let p = base();
    // Alone it applies: nothing shows a2 yet.
    apply(&p, vec![shorten("a2", secs(3))]);
    let e = rebase_over(&p, vec![relink("c1", "a2")], vec![shorten("a2", secs(3))]).unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    assert_eq!(conflict_reason(&e), "ASSET_UPDATE_INVALID", "{e:?}");
    let c = &e.details["conflicts"][0]["details"];
    assert_eq!(
        (&c["reason"], &c["items"]),
        (&"tooShort".into(), &serde_json::json!(["c1"]))
    );
    // One still long enough composes.
    let r = rebase_over(&p, vec![relink("c1", "a2")], vec![shorten("a2", secs(5))]).unwrap();
    assert_eq!(clip(&r.applied.project, "c1").asset, "a2");
}
