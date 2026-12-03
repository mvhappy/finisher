//! The 6D model bump (plan 6D Task 4, Decisions 2, 19, 21, 22 and 23): `matte` assets, a
//! mask's matte as an asset id, the `fit` item parameter and `CaptionStyle.animation`; and
//! Task 4b's `frameBlend` clip parameter (Decision 26).

use crate::common;

use std::collections::BTreeMap;

use common::*;
use fin_core::{
    AssetAdd, AssetKind, AudioInfo, CaptionAnimation, CoreError, DeleteMode, Fit, FrameBlend,
    Interp, Item, ItemBody, KeyframeSet, Mask, MemIds, Op, ParamSet, ParamValue, Project, StyleAdd,
    StyleSet, VideoInfo, apply_internal, resolve_ops, upcast_snapshot,
};
use serde_json::json;

fn matte_add(id: &str, video: bool, audio: bool) -> Op {
    AssetAdd {
        kind: AssetKind::Matte,
        ..AssetAdd::media(
            id,
            fin_core::AssetLocation::project("media/matte.mp4"),
            secs(100),
            video.then(|| VideoInfo::coded(1920, 1080, secs(30))),
            audio.then_some(AudioInfo {
                sample_rate: 48_000,
                channels: 2,
            }),
            "fp2:b5eb50603c46184f9aea1f23e02d2bf8e1701705b08a16d671e841efa1118fd4",
        )
    }
    .into()
}

fn code<T: std::fmt::Debug>(r: Result<T, CoreError>) -> String {
    r.unwrap_err().code
}

fn item<'a>(p: &'a Project, id: &str) -> &'a Item {
    p.timelines[0]
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("no item {id}"))
}

fn item_mut<'a>(p: &'a mut Project, id: &str) -> &'a mut Item {
    p.timelines[0]
        .tracks
        .iter_mut()
        .flat_map(|t| &mut t.items)
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("no item {id}"))
}

fn mask(matte: &str) -> Mask {
    Mask {
        matte: matte.into(),
        feather: 2.0,
        choke: 0.0,
        invert: false,
    }
}

/// `a1` (media) shown by clip `c1`, and matte `a2`.
fn with_matte() -> Project {
    let p = with_clips(&[4]);
    apply(&p, vec![matte_add("$m", true, false)]).project
}

fn set(item: &str, path: &str, value: Option<ParamValue>) -> Op {
    ParamSet {
        item: item.into(),
        path: path.into(),
        value,
    }
    .into()
}

fn text(s: &str) -> ParamValue {
    ParamValue::Text(s.into())
}

#[test]
fn matte_asset_add_requires_video() {
    let p = project();
    let a = golden_apply(&p, vec![matte_add("$m", true, false)]);
    let asset = &a.project.assets["a1"];
    assert_eq!(asset.kind, AssetKind::Matte);
    assert!(asset.video.is_some() && asset.audio.is_none());
    assert_eq!(
        serde_json::to_value(asset).unwrap()["kind"],
        json!("matte"),
        "the wire kind"
    );
    // No video: refused; an audio stream is a media asset's, not a matte's.
    assert_eq!(
        code(try_apply(&p, vec![matte_add("$m", false, false)])),
        "INVALID_OP"
    );
    assert_eq!(
        code(try_apply(&p, vec![matte_add("$m", true, true)])),
        "INVALID_OP"
    );
    // A matte has a duration, like any video.
    let Op::AssetAdd(mut no_duration) = matte_add("$m", true, false) else {
        unreachable!()
    };
    no_duration.duration = None;
    assert_eq!(
        code(try_apply(&p, vec![Op::AssetAdd(no_duration)])),
        "INVALID_OP"
    );
}

/// Decision 2: a mask whose matte is a free string naming no asset (as 4C stored an artifact
/// reference) still loads, validates and edits; it renders `MATTE_MISSING` until relinked.
#[test]
fn old_free_string_matte_loads() {
    let mut p = with_clips(&[4]);
    item_mut(&mut p, "c1").common.mask = Some(mask("ar1"));
    let mut v = serde_json::to_value(&p).unwrap();
    v["schemaVersion"] = json!(6);
    let loaded = upcast_snapshot(v).unwrap();
    assert_eq!(loaded, p);
    assert_eq!(item(&loaded, "c1").common.mask, Some(mask("ar1")));
    // Edits of the masked item and of the project go on as before.
    let a = golden_apply(
        &loaded,
        vec![
            set("c1", "mask.feather", Some(ParamValue::Number(8.0))),
            av_asset("$b", secs(10)),
            Op::AssetRemove { id: "a2".into() },
        ],
    );
    assert_eq!(
        item(&a.project, "c1").common.mask.as_ref().unwrap().feather,
        8.0
    );
    // Deleting and restoring the item keeps its free-string matte.
    let d = golden_apply(&loaded, vec![delete("c1")]);
    let back = undo(&d);
    assert_eq!(item(&back, "c1").common.mask, Some(mask("ar1")));
}

#[test]
fn matte_in_use_remove_refused() {
    let mut p = with_matte();
    item_mut(&mut p, "c1").common.mask = Some(mask("a2"));
    assert!(
        item(&p, "c1").ids().contains(&"a2"),
        "Item::ids lists the matte"
    );
    let e = try_apply(&p, vec![Op::AssetRemove { id: "a2".into() }]).unwrap_err();
    assert_eq!(e.code, "ASSET_IN_USE");
    assert_eq!(e.details["items"], json!(["c1"]));
    // Unmasked, the matte goes.
    item_mut(&mut p, "c1").common.mask = None;
    golden_apply(&p, vec![Op::AssetRemove { id: "a2".into() }]);
}

/// A `$`-bound matte resolves with the tx's other references: when resolving a recorded intent
/// (`resolve_ops`) and when a restore carrying it is applied.
#[test]
fn matte_binding_resolves() {
    let mut p = with_clips(&[4]);
    item_mut(&mut p, "c1").common.mask = Some(mask("$m"));
    let mut restored = item(&p, "c1").clone();
    item_mut(&mut p, "c1").common.mask = None;
    let p = apply(&p, vec![delete("c1")]).project;
    restored.start = secs(0);
    let restore: Op = fin_core::ItemRestore {
        item: restored,
        track: "t1".into(),
        mode: DeleteMode::Ripple,
    }
    .into();
    let bindings = BTreeMap::from([("$m".to_string(), "a2".to_string())]);
    let resolved = resolve_ops(std::slice::from_ref(&restore), &bindings).unwrap();
    let Op::ItemRestore(r) = &resolved[0] else {
        unreachable!()
    };
    assert_eq!(r.item.common.mask.as_ref().unwrap().matte, "a2");
    // Applied in one tx after the matte's `asset.add`, the restore's mask names the new asset.
    let ops = vec![matte_add("$m", true, false), restore];
    let a = apply_internal(&p, &tx(ops), &mut MemIds::after(&p)).unwrap();
    assert_eq!(a.bindings["$m"], "a2");
    assert_eq!(
        item(&a.project, "c1").common.mask.as_ref().unwrap().matte,
        "a2"
    );
}

#[test]
fn fit_param_enum_not_animatable() {
    let p = with_clips(&[4]);
    let a = golden_apply(&p, vec![set("c1", "fit", Some(text("cover")))]);
    assert_eq!(item(&a.project, "c1").common.fit, Fit::Cover);
    assert_eq!(
        serde_json::to_value(item(&a.project, "c1")).unwrap()["fit"],
        json!("cover")
    );
    let back = apply(&a.project, vec![set("c1", "fit", None)]).project;
    assert_eq!(back, p, "a reset drops the field");
    assert_eq!(
        code(try_apply(&p, vec![set("c1", "fit", Some(text("stretch")))])),
        "PARAM_TYPE"
    );
    let key: Op = KeyframeSet {
        item: "c1".into(),
        path: "fit".into(),
        key: None,
        at: Some(secs(1)),
        value: text("none"),
        interp: Interp::Hold,
    }
    .into();
    assert_eq!(code(try_apply(&p, vec![key])), "PARAM_NOT_ANIMATABLE");
    let spec = fin_core::params::specs()
        .iter()
        .find(|s| s.path == "fit")
        .unwrap();
    assert!(!spec.animatable);
    assert_eq!(
        serde_json::to_value(spec).unwrap()["type"]["values"],
        json!(["contain", "cover", "none"])
    );
    // Visual kinds only: an adjustment layer has no picture to fit.
    let fin_core::params::Scope::Item { kinds } = &spec.scope else {
        panic!("an item param")
    };
    assert_eq!(kinds.as_ref(), ["clip", "graphic", "image", "nested"]);
}

#[test]
fn fit_absent_is_contain() {
    let p = with_clips(&[4]);
    let c1 = item(&p, "c1");
    assert_eq!(c1.common.fit, Fit::Contain);
    assert_eq!(Fit::default(), Fit::Contain);
    let v = serde_json::to_value(c1).unwrap();
    assert!(v.get("fit").is_none(), "{v}");
    assert_eq!(
        fin_core::params::get(c1, "fit").unwrap(),
        Some(text("contain"))
    );
    // Written as contain, it reads back as contain and is not written again.
    let mut explicit = v.clone();
    explicit["fit"] = json!("contain");
    let back: Item = serde_json::from_value(explicit).unwrap();
    assert_eq!(&back, c1);
    for (name, fit) in [("cover", Fit::Cover), ("none", Fit::None)] {
        let mut w = v.clone();
        w["fit"] = json!(name);
        let i: Item = serde_json::from_value(w.clone()).unwrap();
        assert_eq!(i.common.fit, fit);
        assert_eq!(serde_json::to_value(&i).unwrap(), w);
    }
}

#[test]
fn caption_animation_style_param() {
    let p = project();
    let add: Op = StyleAdd {
        id: "$st".into(),
        name: "S".into(),
        from: Some("preset:bold".into()),
        set: BTreeMap::new(),
        safe_area: None,
        origin: None,
    }
    .into();
    let p = apply(&p, vec![add]).project;
    assert_eq!(p.styles["st1"].animation, None, "absent is none");
    assert_eq!(
        fin_core::params::get_style(&p.styles["st1"], "animation").unwrap(),
        Some(text("none"))
    );
    let style_set = |v: Option<ParamValue>| -> Op {
        StyleSet {
            style: "st1".into(),
            path: "animation".into(),
            value: v,
        }
        .into()
    };
    for (name, want) in [
        ("pop", CaptionAnimation::Pop),
        ("karaoke", CaptionAnimation::Karaoke),
        ("fade", CaptionAnimation::Fade),
        ("slideUp", CaptionAnimation::SlideUp),
    ] {
        let a = golden_apply(&p, vec![style_set(Some(text(name)))]);
        let s = &a.project.styles["st1"];
        assert_eq!(s.animation, Some(want));
        assert_eq!(serde_json::to_value(s).unwrap()["animation"], json!(name));
        // A reset, and `none`, take it back to absent.
        for reset in [None, Some(text("none"))] {
            let back = apply(&a.project, vec![style_set(reset)]).project;
            assert_eq!(back, p);
        }
    }
    let e = try_apply(&p, vec![style_set(Some(text("bounce")))]).unwrap_err();
    assert_eq!(e.code, "PARAM_TYPE");
    let fix = e.fix.unwrap();
    for name in ["none", "pop", "karaoke", "fade", "slideUp"] {
        assert!(fix.contains(name), "{fix}");
    }
    let spec = fin_core::params::specs()
        .iter()
        .find(|s| s.path == "animation")
        .unwrap();
    assert!(matches!(spec.scope, fin_core::params::Scope::Style));
    assert!(!spec.animatable);
}

/// Plan 6D Task 4b (Decision 26): `frameBlend` is an enum on clips only. A clip takes it (and
/// a reset drops the field); every other kind, a still image first, answers `PARAM_UNKNOWN`.
#[test]
fn frame_blend_param_on_clip_only() {
    let p = with_clips(&[4]);
    let c1 = item(&p, "c1");
    assert_eq!(c1.common.frame_blend, FrameBlend::None);
    assert!(
        serde_json::to_value(c1)
            .unwrap()
            .get("frameBlend")
            .is_none()
    );
    assert_eq!(
        fin_core::params::get(c1, "frameBlend").unwrap(),
        Some(text("none"))
    );
    let a = golden_apply(&p, vec![set("c1", "frameBlend", Some(text("blend")))]);
    assert_eq!(item(&a.project, "c1").common.frame_blend, FrameBlend::Blend);
    assert_eq!(
        serde_json::to_value(item(&a.project, "c1")).unwrap()["frameBlend"],
        json!("blend")
    );
    for reset in [None, Some(text("none"))] {
        let back = apply(&a.project, vec![set("c1", "frameBlend", reset)]).project;
        assert_eq!(back, p, "a reset drops the field");
    }
    assert_eq!(
        code(try_apply(
            &p,
            vec![set("c1", "frameBlend", Some(text("optical")))]
        )),
        "PARAM_TYPE"
    );
    // The same item as a still image has no frames to blend.
    let mut still = p.clone();
    item_mut(&mut still, "c1").body = ItemBody::Image { asset: "a1".into() };
    let e = try_apply(&still, vec![set("c1", "frameBlend", Some(text("blend")))]).unwrap_err();
    assert_eq!(e.code, "PARAM_UNKNOWN", "{e:?}");
    assert_eq!(
        code(fin_core::params::get(item(&still, "c1"), "frameBlend")),
        "PARAM_UNKNOWN"
    );
    let spec = fin_core::params::specs()
        .iter()
        .find(|s| s.path == "frameBlend")
        .unwrap();
    let fin_core::params::Scope::Item { kinds } = &spec.scope else {
        panic!("an item param")
    };
    assert_eq!(kinds.as_ref(), ["clip"]);
    // Written as none, it reads back as absent; blend round-trips.
    let mut v = serde_json::to_value(c1).unwrap();
    v["frameBlend"] = json!("none");
    assert_eq!(&serde_json::from_value::<Item>(v.clone()).unwrap(), c1);
    v["frameBlend"] = json!("blend");
    let i: Item = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&i).unwrap(), v);
}

/// Plan 6D Task 4b: `frameBlend` is not animatable, and its spec says so.
#[test]
fn frame_blend_not_animatable() {
    let p = with_clips(&[4]);
    let key: Op = KeyframeSet {
        item: "c1".into(),
        path: "frameBlend".into(),
        key: None,
        at: Some(secs(1)),
        value: text("blend"),
        interp: Interp::Hold,
    }
    .into();
    assert_eq!(code(try_apply(&p, vec![key])), "PARAM_NOT_ANIMATABLE");
    let spec = fin_core::params::specs()
        .iter()
        .find(|s| s.path == "frameBlend")
        .unwrap();
    assert!(!spec.animatable);
    let spec = serde_json::to_value(spec).unwrap();
    assert_eq!(spec["type"]["values"], json!(["none", "blend"]));
    assert_eq!(spec["default"], json!("none"));
}

/// Arch D47 (#314): the generator item kind, a structural member of schema 9. Its record is
/// `{kind: "generator", generator, params, sourceIn, seed}`: `params` sparse, `sourceIn` and
/// `seed` omitted at 0; no asset.
#[test]
fn generator_item_round_trips() {
    let text = r#"{"id":"gen1","start":"1","duration":"4","kind":"generator","generator":"@acme/fx:noise","params":{"scale":2.5,"table":{"asset":"a1"}},"sourceIn":"3/2","seed":7}"#;
    let item: Item = serde_json::from_str(text).unwrap();
    assert_eq!(serde_json::to_string(&item).unwrap(), text);
    assert_eq!(item.kind_name(), "generator");
    assert_eq!(item.asset(), None);
    assert!(item.ids().contains(&"a1"));
    // Defaults are left out: a bare built-in name, no params, sourceIn and seed 0.
    let spelled = json!({ "id": "gen2", "start": "0", "duration": "2", "kind": "generator",
                          "generator": "noise", "params": {}, "sourceIn": "0", "seed": 0 });
    let item: Item = serde_json::from_value(spelled).unwrap();
    assert_eq!(
        serde_json::to_string(&item).unwrap(),
        r#"{"id":"gen2","start":"0","duration":"2","kind":"generator","generator":"noise"}"#
    );
    // The kind name's grammar is structural.
    for bad in ["Glow!", "@a:b", "@acme/fx:", ""] {
        let v = json!({ "id": "gen3", "start": "0", "duration": "2", "kind": "generator",
                        "generator": bad });
        assert!(serde_json::from_value::<Item>(v).is_err(), "{bad:?}");
    }
}
