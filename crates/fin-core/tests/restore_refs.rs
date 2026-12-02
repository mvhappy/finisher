//! What a restore's items name (plan 6D Task 4 review): `item.restore`, `track.restore` and
//! `timeline.restore` declare every asset their items name as used (the shown asset, a mask's
//! matte, an effect's asset param), so a rebase over an `asset.remove` of one is a conflict;
//! and each resolves a `$`-bound matte when applied.

use crate::common;

use std::collections::BTreeMap;

use serde_json::json;

use common::memlog::MemLog;
use common::*;
use fin_core::rebase::reasons;
use fin_core::{
    AssetAdd, AssetKind, CoreError, Effect, Item, LutInfo, Mask, MemIds, Op, ParamValue, Project,
    Resolution, TimelineAdd, TimelineRemove, TrackRemove, VideoInfo, apply_internal,
};

fn matte_add(id: &str) -> Op {
    AssetAdd {
        kind: AssetKind::Matte,
        ..AssetAdd::media(
            id,
            fin_core::AssetLocation::project("media/matte.mp4"),
            secs(100),
            Some(VideoInfo::coded(1920, 1080, secs(30))),
            None,
            "fp2:b5eb50603c46184f9aea1f23e02d2bf8e1701705b08a16d671e841efa1118fd4",
        )
    }
    .into()
}

fn lut_add(id: &str) -> Op {
    let mut a = AssetAdd::media(
        id,
        fin_core::AssetLocation::project("m/look.cube"),
        secs(1),
        None,
        None,
        "fp2:1fd10a585211c241bf4d7a3a751b2d85ce0b9d7375da723d0a86d0e939d3f0ae",
    );
    a.kind = AssetKind::Lut;
    a.duration = None;
    a.lut = Some(LutInfo { size: 33 });
    a.into()
}

fn mask(matte: &str) -> Mask {
    Mask {
        matte: matte.into(),
        feather: 0.0,
        choke: 0.0,
        invert: false,
    }
}

fn c1_mut(p: &mut Project) -> &mut Item {
    p.timelines[0].tracks[0]
        .items
        .iter_mut()
        .find(|i| i.id == "c1")
        .expect("c1")
}

fn find_c1(p: &Project) -> &Item {
    p.timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .flat_map(|t| &t.items)
        .find(|i| i.id == "c1")
        .expect("c1")
}

/// A second timeline `tl2`, so `tl1` can be removed.
fn timeline() -> Op {
    TimelineAdd {
        id: "$tl".into(),
        name: "B".into(),
        rate: secs(30),
        resolution: Resolution {
            width: 1920,
            height: 1080,
        },
    }
    .into()
}

/// The three removals whose inverses restore `c1`: its delete, its track's, its timeline's.
fn removals() -> Vec<(&'static str, Op)> {
    vec![
        ("item.restore", delete("c1")),
        (
            "track.restore",
            TrackRemove {
                track: "t1".into(),
                with_items: true,
            }
            .into(),
        ),
        (
            "timeline.restore",
            TimelineRemove {
                timeline: "tl1".into(),
            }
            .into(),
        ),
    ]
}

/// `a1` shown by clip `c1`, matte `a2`, lut `a3` and a timeline `tl2`, with `c1` set up by
/// `dress`.
fn base(dress: impl Fn(&mut Item)) -> Project {
    let mut p = apply(
        &with_clips(&[4]),
        vec![matte_add("$m"), lut_add("$l"), timeline()],
    )
    .project;
    dress(c1_mut(&mut p));
    p
}

/// The conflict's reason and blamed record.
fn blame(e: &CoreError) -> (String, String) {
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    let s = |k: &str| e.details[k].as_str().unwrap_or_default().to_string();
    (s("reason"), s("againstTx"))
}

/// `i` masked with matte `a2`.
fn masked(i: &mut Item) {
    i.common.mask = Some(mask("a2"));
}

/// `i` with a lut effect on `a3`.
fn graded(i: &mut Item) {
    i.common.effects.push(Effect {
        id: "fx9".into(),
        kind: "lut".into(),
        enabled: true,
        params: BTreeMap::from([(
            "asset".to_string(),
            ParamValue::Asset { asset: "a3".into() },
        )]),
    });
}

/// At the base `c1` (masked with `a2`, or with a lut effect on `a3`) has been removed and the
/// asset is unused. Alice then removes the asset, and bob's undo restores `c1` (its item, its
/// track or its timeline): rebased over her removal it is `REMOVED` against it, never both
/// applied (which would leave `c1` naming a missing asset).
#[test]
fn restore_meets_removal_of_an_asset_its_item_names() {
    for (asset, dress) in [("a2", masked as fn(&mut Item)), ("a3", graded)] {
        let p = base(dress);
        for (name, removal) in removals() {
            // Bob removes c1: a2 (a3) is unused. Alice then removes the asset, and bob's undo
            // (the restore, written at the record before hers) is rebased over her removal.
            let mut log = MemLog::new(p.clone());
            log.commit("main", "s1", BOB, vec![removal.clone()]);
            log.commit(
                "main",
                "a1",
                "alice",
                vec![Op::AssetRemove { id: asset.into() }],
            );
            let before = log.state("main");
            let e = log
                .undo("main", BOB, "u1")
                .expect_err(&format!("{name} of an item naming {asset} applied"));
            assert_eq!(
                blame(&e),
                (reasons::REMOVED.into(), "a1".into()),
                "{name} {asset}"
            );
            assert_eq!(log.state("main"), before, "{name} {asset}");
            // Without her removal, the undo is the restore.
            let mut log = MemLog::new(p.clone());
            log.commit("main", "s1", BOB, vec![removal]);
            let u = log.undo("main", BOB, "u1").unwrap();
            assert!(u.record.resolved.iter().any(|o| o.name() == name), "{name}");
            assert_eq!(log.state("main"), p, "{name} {asset}");
        }
    }
}

/// A restore applied after the `asset.add` that binds `$m` in the same tx: the restored mask
/// names the new asset, not the literal `$m`, for every restore.
#[test]
fn restores_resolve_a_bound_matte() {
    let p = apply(&with_clips(&[4]), vec![timeline()]).project;
    for (name, removal) in removals() {
        let mut removed = apply(&p, vec![removal]);
        let restore = removed.inverse.pop().unwrap();
        assert!(removed.inverse.is_empty(), "{name}");
        let restore = match restore {
            Op::ItemRestore(mut r) => {
                r.item.common.mask = Some(mask("$m"));
                Op::ItemRestore(r)
            }
            Op::TrackRestore(mut r) => {
                r.track.items[0].common.mask = Some(mask("$m"));
                Op::TrackRestore(r)
            }
            Op::TimelineRestore(mut r) => {
                r.timeline.tracks[0].items[0].common.mask = Some(mask("$m"));
                Op::TimelineRestore(r)
            }
            other => panic!("{name}: {other:?}"),
        };
        let at = &removed.project;
        let t = tx(vec![matte_add("$m"), restore]);
        let a = apply_internal(at, &t, &mut MemIds::after(at)).unwrap();
        assert_eq!(a.bindings["$m"], "a2", "{name}");
        assert_eq!(
            find_c1(&a.project).common.mask.as_ref().unwrap().matte,
            "a2",
            "{name}"
        );
    }
}

/// A clip cannot show a matte: a matte asset is no media (`util::check::check_kind`).
#[test]
fn clip_of_a_matte_refused() {
    let p = apply(&with_clips(&[4]), vec![matte_add("$m")]).project;
    let e = try_apply(
        &p,
        vec![insert("$y", "t1", secs(4), "a2", secs(0), secs(1))],
    )
    .unwrap_err();
    assert_eq!(e.code, "TRACK_KIND_MISMATCH");
}

/// An id remap (a recovered record re-run under fresh ids, plan 4B Decision 27) rewrites what a
/// mask list names (arch D47): the item, the entry's id (in the keyframe paths too), a matte's
/// asset and a track matte's track, in the mask ops and in a restored item.
#[test]
fn an_id_remap_rewrites_mask_list_refs() {
    let rename = |s: &mut String| {
        let new = match s.as_str() {
            "c1" => "c5",
            "mk1" => "mk7",
            "a2" => "a9",
            "t3" => "t8",
            _ => return,
        };
        *s = new.to_string();
    };
    let key = json!([{ "id": "kf1", "at": "1", "value": 2.0, "interp": { "type": "hold" } }]);
    let op = |v: serde_json::Value| -> Op { serde_json::from_value(v).unwrap() };
    let mut add = op(json!({ "op": "mask.add", "item": "c1", "id": "mk1",
        "mask": { "source": { "kind": "matte", "matte": "a2" } },
        "keyframes": { "masks.mk1.feather": key } }));
    assert!(add.ids().contains(&"mk1") && add.ids().contains(&"a2"));
    add.for_each_ref(rename);
    let v = serde_json::to_value(&add).unwrap();
    assert_eq!(
        (v["item"].clone(), v["id"].clone()),
        (json!("c5"), json!("mk7"))
    );
    assert_eq!(v["mask"]["source"]["matte"], "a9");
    assert!(v["keyframes"].get("masks.mk7.feather").is_some(), "{v}");
    let mut update = op(json!({ "op": "mask.update", "item": "c1", "mask": "mk1",
        "source": { "kind": "track", "track": "t3", "channel": "alpha" } }));
    update.for_each_ref(rename);
    let v = serde_json::to_value(&update).unwrap();
    assert_eq!(
        (v["mask"].clone(), v["source"]["track"].clone()),
        (json!("mk7"), json!("t8"))
    );
    // A restored item: its entries, their sources and its keyframe paths.
    let p = base(|i| {
        i.common.masks = serde_json::from_value(json!([
            { "id": "mk1", "source": { "kind": "matte", "matte": "a2" } },
            { "id": "mk2", "source": { "kind": "track", "track": "t3", "channel": "luma" } },
        ]))
        .unwrap();
        i.common.keyframes =
            serde_json::from_value(json!({ "masks.mk1.choke": key.clone() })).unwrap();
    });
    let mut restore = apply_internal(&p, &tx(vec![delete("c1")]), &mut MemIds::after(&p))
        .unwrap()
        .inverse
        .pop()
        .unwrap();
    restore.for_each_ref(rename);
    let Op::ItemRestore(r) = restore else {
        panic!("an item.restore")
    };
    let masks = serde_json::to_value(&r.item.common.masks).unwrap();
    assert_eq!(r.item.id, "c5");
    assert_eq!(
        masks,
        json!([
            { "id": "mk7", "source": { "kind": "matte", "matte": "a9" } },
            { "id": "mk2", "source": { "kind": "track", "track": "t8", "channel": "luma" } },
        ])
    );
    assert!(r.item.common.keyframes.contains_key("masks.mk7.choke"));
}
