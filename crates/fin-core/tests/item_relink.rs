//! `item.relink {item, asset}` (plan 6E Task 28, owner decision OD2d): a clip or image item
//! points at another asset of its kind, keeping its id, range, effects and keyframes. Its apply
//! and exact inverse, undo and redo, each refusal, a source range past the new asset's end (not checked),
//! two items on one asset, rebase and merge beside a trim or another relink, and replay.

use crate::common;

use common::memlog::MemLog;
use common::stale::{committed, conflict_reason, rebase_over};
use common::*;
use fin_core::{
    ApplyMode, AssetAdd, AssetKind, AudioInfo, Curve, Edge, ImageInfo, InsertMode, ItemBody,
    ItemInsert, ItemRelink, MemIds, Op, Project, Rational, TransitionKind, TransitionSet,
    VideoInfo, apply_tx_mode,
};

fn relink(item: &str, asset: &str) -> Op {
    ItemRelink {
        item: item.into(),
        asset: asset.into(),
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

/// A media asset `id` (a `$name`), `duration` long, with the streams asked for.
fn media(id: &str, duration: Rational, v: bool, a: bool) -> Op {
    AssetAdd::media(
        id,
        fin_core::AssetLocation::project(format!("media/{}.mov", id.trim_start_matches('$'))),
        duration,
        v.then(video),
        a.then(audio),
        fp_of(id),
    )
    .into()
}

/// An image (or svg) asset `id`.
fn still(id: &str, kind: AssetKind) -> Op {
    let mut a = AssetAdd::media(
        id,
        fin_core::AssetLocation::project(format!("stills/{}", id.trim_start_matches('$'))),
        secs(1),
        None,
        None,
        fp_of(id),
    );
    a.kind = kind;
    a.duration = None;
    a.image = Some(ImageInfo {
        width: 640,
        height: 480,
    });
    a.into()
}

/// `p` with assets `a2` (`a2` seconds, video and audio) and `a3` (100 s, audio only) added.
fn with_others(p: &Project, a2: Rational) -> Project {
    let p = apply(
        p,
        vec![
            media("$b", a2, true, true),
            media("$c", secs(100), false, true),
        ],
    )
    .project;
    assert!(p.assets.contains_key("a2") && p.assets.contains_key("a3"));
    p
}

/// Clips `c1` (5 s from 0) and `c2` (3 s from 10) of `a1` on `t1`; `a2` is 100 s.
fn base() -> Project {
    with_others(&with_sourced(&[(5, 0), (3, 10)]), secs(100))
}

fn code(r: Result<fin_core::Applied, fin_core::CoreError>) -> (String, serde_json::Value) {
    let e = r.expect_err("refused");
    (e.code, e.details)
}

#[test]
fn relink_changes_the_asset_only_and_inverts_exactly() {
    let p = base();
    let before = clip(&p, "c1");
    let a = golden_apply(&p, vec![relink("c1", "a2")]);
    let after = clip(&a.project, "c1");
    assert_eq!(after.asset, "a2");
    assert_eq!(
        ClipView {
            asset: "a1".into(),
            ..after
        },
        before,
        "id, place, range and speed stay"
    );
    // The rest of the project is unchanged.
    assert_eq!(clip(&a.project, "c2"), clip(&p, "c2"));
    assert_eq!(a.project.assets, p.assets);
    assert_eq!(a.inverse, vec![relink("c1", "a1")]);
    // The diff names the item's `asset` parameter on its track; no shift.
    assert_eq!(a.diff.changes.len(), 1, "{:?}", a.diff);
    let c = &a.diff.changes[0];
    assert_eq!(
        (c.id.as_str(), c.track.as_deref(), c.path.as_deref()),
        ("c1", Some("t1"), Some("asset"))
    );
    assert!(a.diff.shifts.is_empty());
}

#[test]
fn relink_keeps_effects_and_keyframes() {
    let p = base();
    let p = apply(
        &p,
        vec![
            serde_json::from_value(serde_json::json!({
                "op": "effect.add", "item": "c1", "id": "$fx", "kind": "blur",
                "params": {}
            }))
            .unwrap(),
            serde_json::from_value(serde_json::json!({
                "op": "keyframe.set", "item": "c1", "path": "opacity", "at": "1", "value": 0.5,
                "interp": { "type": "linear" }
            }))
            .unwrap(),
        ],
    )
    .project;
    let item = |p: &Project| {
        p.timelines[0].tracks[0]
            .items
            .iter()
            .find(|i| i.id == "c1")
            .unwrap()
            .clone()
    };
    let a = golden_apply(&p, vec![relink("c1", "a2")]);
    let (mut was, now) = (item(&p), item(&a.project));
    assert!(!was.common.effects.is_empty() && !was.common.keyframes.is_empty());
    if let ItemBody::Clip { asset, .. } = &mut was.body {
        *asset = "a2".into();
    }
    assert_eq!(now, was, "only the asset changed");
}

#[test]
fn undo_and_redo_of_a_relink() {
    let p = base();
    let mut log = MemLog::new(p.clone());
    log.commit("main", "r1", "alice", vec![relink("c1", "a2")]);
    let relinked = log.state("main");
    assert_eq!(clip(&relinked, "c1").asset, "a2");
    log.undo("main", "alice", "u1").unwrap();
    assert_eq!(log.state("main"), p);
    log.redo("main", "alice", "d1").unwrap();
    assert_eq!(log.state("main"), relinked);
}

#[test]
fn two_items_on_the_old_asset_relink_in_one_transaction() {
    let p = base();
    let a = golden_apply(&p, vec![relink("c1", "a2"), relink("c2", "a2")]);
    assert_eq!(clip(&a.project, "c1").asset, "a2");
    assert_eq!(clip(&a.project, "c2").asset, "a2");
    // The old asset stays, unused.
    assert!(a.project.assets.contains_key("a1"));
    assert_eq!(a.inverse, vec![relink("c2", "a1"), relink("c1", "a1")]);
    // A fresh asset added in the same transaction, as 6E Task 28 commits it.
    let a = golden_apply(
        &p,
        vec![
            media("$new", secs(50), true, true),
            relink("c1", "$new"),
            relink("c2", "$new"),
        ],
    );
    let id = clip(&a.project, "c1").asset;
    assert!(id.starts_with('a') && id != "a1" && id != "a2" && id != "a3");
    assert_eq!(clip(&a.project, "c2").asset, id);
}

#[test]
fn refusals() {
    let p = base();
    // Missing item or asset.
    assert_eq!(code(try_apply(&p, vec![relink("c9", "a2")])).0, "NOT_FOUND");
    assert_eq!(code(try_apply(&p, vec![relink("c1", "a9")])).0, "NOT_FOUND");
    // The track plays video; a3 has no video stream (structural).
    let (c, d) = code(try_apply(&p, vec![relink("c1", "a3")]));
    assert_eq!(
        (c.as_str(), &d["trackKind"]),
        ("TRACK_KIND_MISMATCH", &"video".into())
    );
    // The same asset.
    let (c, d) = code(try_apply(&p, vec![relink("c1", "a1")]));
    assert_eq!(
        (c.as_str(), &d["reason"]),
        ("INVALID_OP", &"sameAsset".into())
    );
    // A locked track.
    let mut locked = p.clone();
    locked.timelines[0].tracks[0].lock = true;
    assert_eq!(
        code(try_apply(&locked, vec![relink("c1", "a2")])).0,
        "TRACK_LOCKED"
    );
    // An item that shows no asset (an adjustment layer), or a timeline (a nested item).
    let adj = apply(
        &p,
        vec![
            ItemInsert {
                id: "$adj".into(),
                track: "t1".into(),
                at: secs(8),
                duration: secs(2),
                mode: InsertMode::Ripple,
                body: ItemBody::Adjustment {},
            }
            .into(),
        ],
    );
    let id = adj.bindings["$adj"].clone();
    let (c, d) = code(try_apply(&adj.project, vec![relink(&id, "a2")]));
    assert_eq!(
        (c.as_str(), &d["kind"]),
        ("INVALID_OP", &"adjustment".into())
    );
    // A clip cannot show an image asset (structural: a clip's asset is media).
    let with_still = apply(&p, vec![still("$s", AssetKind::Image)]).project;
    assert_eq!(
        code(try_apply(&with_still, vec![relink("c1", "a4")])).0,
        "TRACK_KIND_MISMATCH"
    );
    // Policy refusals commit nothing; replay applies what was committed (a stored record).
    for (q, op) in [(&locked, relink("c1", "a2")), (&p, relink("c1", "a1"))] {
        let replayed = apply_tx_mode(q, &tx(vec![op]), &mut MemIds::after(q), ApplyMode::Replay)
            .expect("replay skips policy");
        assert_eq!(
            clip(&replayed.project, "c1").asset,
            if q == &p { "a1" } else { "a2" }
        );
    }
    // Replay still checks structure.
    let e = apply_tx_mode(
        &p,
        &tx(vec![relink("c1", "a3")]),
        &mut MemIds::after(&p),
        ApplyMode::Replay,
    )
    .unwrap_err();
    assert_eq!(e.code, "TRACK_KIND_MISMATCH");
}

#[test]
fn an_image_item_relinks_to_an_image_or_an_svg() {
    let p = apply(
        &base(),
        vec![
            still("$i", AssetKind::Image),
            still("$j", AssetKind::Image),
            still("$k", AssetKind::Svg),
            ItemInsert {
                id: "$img".into(),
                track: "t1".into(),
                at: secs(8),
                duration: secs(2),
                mode: InsertMode::Ripple,
                body: ItemBody::Image { asset: "a4".into() },
            }
            .into(),
        ],
    );
    let img = p.bindings["$img"].clone();
    let p = p.project;
    let shows = |q: &Project| {
        q.timelines[0].tracks[0]
            .items
            .iter()
            .find(|i| i.id == img)
            .map(|i| i.body.clone())
            .unwrap()
    };
    let a = golden_apply(&p, vec![relink(&img, "a5")]);
    assert_eq!(shows(&a.project), ItemBody::Image { asset: "a5".into() });
    // An image item shows an svg as well (as `item.insert` lets it), and back.
    let a = golden_apply(&p, vec![relink(&img, "a6")]);
    assert_eq!(shows(&a.project), ItemBody::Image { asset: "a6".into() });
    let b = golden_apply(&a.project, vec![relink(&img, "a5")]);
    assert_eq!(shows(&b.project), ItemBody::Image { asset: "a5".into() });
    // A media asset is another kind (policy).
    let (c, d) = code(try_apply(&p, vec![relink(&img, "a2")]));
    assert_eq!(
        (c.as_str(), &d["reason"]),
        ("INVALID_OP", &"kindChanged".into())
    );
}

/// Owner decision 2026-11-28 (review B1, option a): the relink keeps the clip's range and does
/// not check it against the new asset. A clip past the new file's end commits; eval reads its
/// source past the asset's end, which the renderer reports as `SOURCE_OUT_OF_RANGE` (a
/// warning: the last frame is shown).
#[test]
fn the_source_range_past_the_new_assets_end_commits() {
    // c1 reads 0..5 of a2, which is a frame short of 5 s; c2 reads 10..13 of it.
    let short = with_others(&with_sourced(&[(5, 0), (3, 10)]), r("149/30"));
    let before = (clip(&short, "c1"), clip(&short, "c2"));
    let a = golden_apply(&short, vec![relink("c1", "a2"), relink("c2", "a2")]);
    for (was, id) in [(before.0, "c1"), (before.1, "c2")] {
        let now = clip(&a.project, id);
        assert_eq!(now.asset, "a2");
        assert_eq!(
            ClipView {
                asset: was.asset.clone(),
                ..now
            },
            was,
            "{id} keeps its range"
        );
    }
    // Committed through the log as a person's transaction too.
    let mut log = MemLog::new(short.clone());
    log.commit("main", "r1", "alice", vec![relink("c2", "a2")]);
    assert_eq!(clip(&log.state("main"), "c2").asset, "a2");
    // Eval reads each past a2's end, as is (the renderer's SOURCE_OUT_OF_RANGE).
    let end = r("149/30");
    let at = |t: Rational| {
        let plan = fin_core::eval::eval_frame(&a.project, "tl1", t, None).unwrap();
        let l = plan.layers.into_iter().find(|l| l.track == "t1").unwrap();
        (l.item, l.source.unwrap())
    };
    let (item, src) = at(r("299/60"));
    assert_eq!((item.as_str(), src.asset.as_str()), ("c1", "a2"));
    assert!(src.time > end, "{src:?}");
    let (item, src) = at(secs(6));
    assert_eq!((item.as_str(), src.time), ("c2", secs(11)));
    assert!(src.time > end);
    // At speed 2 the range is not checked either: c1 reads 0..10 of a 1 s asset.
    let fast = {
        let p = apply(
            &project(),
            vec![
                av_asset("$a", secs(100)),
                ItemInsert {
                    id: "$c".into(),
                    track: "t1".into(),
                    at: secs(0),
                    duration: secs(5),
                    mode: InsertMode::Ripple,
                    body: ItemBody::Clip {
                        asset: "$a".into(),
                        source_in: secs(0),
                        speed: secs(2),
                    },
                }
                .into(),
            ],
        )
        .project;
        with_others(&p, secs(1))
    };
    let a = golden_apply(&fast, vec![relink("c1", "a2")]);
    assert_eq!(clip(&a.project, "c1").speed, secs(2));
}

#[test]
fn an_outgoing_transition_is_not_checked_either() {
    // A 1 s dissolve between c1 (0..5) and c2 (10..13): c1 reads to 5.5, past a 5 s asset.
    let p = apply(
        &with_others(&with_sourced(&[(5, 0), (3, 10)]), secs(5)),
        vec![
            TransitionSet {
                id: "$x".into(),
                track: "t1".into(),
                between: ["c1".into(), "c2".into()],
                kind: TransitionKind::Dissolve.into(),
                duration: secs(1),
                curve: Curve::Linear,
                params: Default::default(),
            }
            .into(),
        ],
    )
    .project;
    let a = golden_apply(&p, vec![relink("c1", "a2"), relink("c2", "a2")]);
    assert_eq!(
        a.project.timelines[0].tracks[0].transitions,
        p.timelines[0].tracks[0].transitions
    );
}

#[test]
fn rebased_beside_a_trim_or_another_relink() {
    let p = apply(&base(), vec![media("$d", secs(6), true, true)]).project;
    assert!(p.assets.contains_key("a4"));
    // Two relinks of one item: the same parameter.
    let e = rebase_over(&p, vec![relink("c1", "a2")], vec![relink("c1", "a4")]).unwrap_err();
    assert_eq!(conflict_reason(&e), "SAME_PARAM", "{e:?}");
    // Relinks of two items compose.
    let r = rebase_over(&p, vec![relink("c2", "a2")], vec![relink("c1", "a4")]).unwrap();
    assert_eq!(clip(&r.applied.project, "c1").asset, "a4");
    assert_eq!(clip(&r.applied.project, "c2").asset, "a2");
    // A trim that still fits the new asset (a4, 6 s) composes with the relink, both ways.
    let r = rebase_over(
        &p,
        vec![trim("c1", Edge::End, secs(1))],
        vec![relink("c1", "a4")],
    )
    .unwrap();
    let c1 = clip(&r.applied.project, "c1");
    assert_eq!((c1.asset.as_str(), c1.duration), ("a4", secs(6)));
    let r = rebase_over(
        &p,
        vec![relink("c1", "a4")],
        vec![trim("c1", Edge::End, secs(1))],
    )
    .unwrap();
    assert_eq!(clip(&r.applied.project, "c1").duration, secs(6));
    // One that runs past it: the relink does not check the range (owner, 2026-11-28), so a
    // relink over the trim composes; a trim over the relink meets the trim's own range check.
    let r = rebase_over(
        &p,
        vec![trim("c1", Edge::End, secs(2))],
        vec![relink("c1", "a4")],
    )
    .unwrap();
    let c1 = clip(&r.applied.project, "c1");
    assert_eq!((c1.asset.as_str(), c1.duration), ("a4", secs(7)));
    let e = rebase_over(
        &p,
        vec![relink("c1", "a4")],
        vec![trim("c1", Edge::End, secs(2))],
    )
    .unwrap_err();
    assert_eq!(conflict_reason(&e), "INVALID_RANGE", "{e:?}");
}

#[test]
fn merged_beside_a_relink_or_a_trim() {
    let p = apply(&base(), vec![media("$d", secs(6), true, true)]).project;
    // Both branches relink c1: a conflict.
    let mut log = MemLog::new(p.clone());
    log.fork("br", "main", 0);
    log.commit("br", "b1", "alice", vec![relink("c1", "a2")]);
    log.commit("main", "m1", BOB, vec![relink("c1", "a4")]);
    let err = log.merge("br", "main", "alice", "mg", false).unwrap_err();
    let c = &err.details["conflicts"][0];
    assert_eq!(
        (c["txId"].as_str(), c["reason"].as_str()),
        (Some("b1"), Some("SAME_PARAM")),
        "{err:?}"
    );
    // A relink merged over a trim that fits: both hold.
    let mut log = MemLog::new(p.clone());
    log.fork("br", "main", 0);
    log.commit("br", "b1", "alice", vec![relink("c1", "a4")]);
    log.commit("main", "m1", BOB, vec![trim("c1", Edge::End, secs(1))]);
    log.merge("br", "main", "alice", "mg", false).unwrap();
    let c1 = clip(&log.state("main"), "c1");
    assert_eq!((c1.asset.as_str(), c1.duration), ("a4", secs(6)));
    // Over a trim past the new asset's end: merged too, the clip keeping its range (owner,
    // 2026-11-28: eval warns SOURCE_OUT_OF_RANGE).
    let mut log = MemLog::new(p);
    log.fork("br", "main", 0);
    log.commit("br", "b1", "alice", vec![relink("c1", "a4")]);
    log.commit("main", "m1", BOB, vec![trim("c1", Edge::End, secs(2))]);
    log.merge("br", "main", "alice", "mg", false).unwrap();
    let c1 = clip(&log.state("main"), "c1");
    assert_eq!((c1.asset.as_str(), c1.duration), ("a4", secs(7)));
}

#[test]
fn a_stored_record_replays() {
    let p = base();
    let (head, c) = committed(&p, vec![relink("c1", "a2")], "tx-r");
    // The record as stored: JSON out and back, then replayed.
    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(
        json["tx"]["ops"],
        serde_json::json!([{ "op": "item.relink", "item": "c1", "asset": "a2" }])
    );
    let back: fin_core::CommittedTx = serde_json::from_value(json).unwrap();
    let replayed = fin_core::apply_committed(&p, &back.tx, &back.bindings).unwrap();
    assert_eq!(replayed.project, head);
    assert_eq!(replayed.diff, c.diff);
}

#[test]
fn a_graphic_or_a_nested_item_is_refused_in_every_mode() {
    let p = base();
    let mut graphic = p.clone();
    graphic.timelines[0].tracks[0].items[0].body = ItemBody::Graphic {
        asset: "a2".into(),
        slots: Default::default(),
        source_in: secs(0),
    };
    let mut nested = p.clone();
    nested.timelines[0].tracks[0].items[0].body = ItemBody::Nested {
        timeline: "tl1".into(),
        source_in: secs(0),
    };
    for (q, kind) in [(&graphic, "graphic"), (&nested, "nested")] {
        let (c, d) = code(try_apply(q, vec![relink("c1", "a1")]));
        assert_eq!((c.as_str(), &d["kind"]), ("INVALID_OP", &kind.into()));
        // Structural: replay refuses it too.
        let e = apply_tx_mode(
            q,
            &tx(vec![relink("c1", "a1")]),
            &mut MemIds::after(q),
            ApplyMode::Replay,
        )
        .unwrap_err();
        assert_eq!(e.code, "INVALID_OP", "{kind}");
    }
}

#[test]
fn rebased_beside_a_removal() {
    let p = apply(&base(), vec![media("$d", secs(6), true, true)]).project;
    // The new asset removed since: REMOVED.
    let e = rebase_over(
        &p,
        vec![Op::AssetRemove { id: "a4".into() }],
        vec![relink("c1", "a4")],
    )
    .unwrap_err();
    assert_eq!(conflict_reason(&e), "REMOVED", "{e:?}");
    // The item deleted since: REMOVED.
    let e = rebase_over(&p, vec![delete("c1")], vec![relink("c1", "a4")]).unwrap_err();
    assert_eq!(conflict_reason(&e), "REMOVED", "{e:?}");
    // The other item deleted: the relink composes.
    let r = rebase_over(&p, vec![delete("c2")], vec![relink("c1", "a4")]).unwrap();
    assert_eq!(clip(&r.applied.project, "c1").asset, "a4");
}
