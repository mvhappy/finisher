//! The re-check of kind-named params (plan arch-vocabularies Task 3, #314): generator params
//! and the params of an effect of a pack's kind. A client may not edit them (`notYet`,
//! `PARAM_UNKNOWN`), keyframe removals included; replay and internal applies keep the
//! structural bounds only. Those bounds resolve asset placeholders bound earlier in the same
//! transaction, count `enabled` the same way everywhere and count the names an item already
//! holds; the client value rules (`PARAM_ANIMATED`, Bézier ranges) do not bind an inverse.

use crate::common;

use common::*;
use fin_core::{
    Applied, ApplyMode, CoreError, DeleteMode, EffectAdd, EffectRemove, Interp, ItemBody,
    ItemRemove, KeyframeRemove, KeyframeSet, MemIds, Op, ParamSet, ParamValue, Project,
    apply_tx_mode,
};
use serde_json::json;

const MODES: [ApplyMode; 2] = [ApplyMode::Internal, ApplyMode::Replay];

fn run(p: &Project, ops: Vec<Op>, mode: ApplyMode) -> Result<Applied, CoreError> {
    apply_tx_mode(p, &tx(ops), &mut MemIds::after(p), mode)
}

fn with_generator() -> Project {
    let g = generator_insert("$g", "t1", secs(4), secs(4), fin_core::InsertMode::Ripple);
    apply_inside(&with_clips(&[4]), vec![g]).project
}

/// [`with_clips`] whose `c1` holds pack effect `fx1` with `radius`.
fn with_pack_effect() -> Project {
    let add: Op = EffectAdd {
        item: "c1".into(),
        id: "$fx".into(),
        kind: "@acme/fx:glow".into(),
        at: None,
        params: [("radius".to_string(), ParamValue::Number(2.0))].into(),
    }
    .into();
    let a = apply_inside(&with_clips(&[4]), vec![add]);
    assert_eq!(a.bindings["$fx"], "fx1");
    a.project
}

fn set(item: &str, path: &str, v: ParamValue) -> Op {
    ParamSet {
        item: item.into(),
        path: path.into(),
        value: Some(v),
    }
    .into()
}

fn key(item: &str, path: &str, k: &str, v: ParamValue, interp: Interp) -> Op {
    KeyframeSet {
        item: item.into(),
        path: path.into(),
        key: Some(k.into()),
        at: Some(secs(1)),
        value: v,
        interp,
    }
    .into()
}

fn asset_ref(a: &str) -> ParamValue {
    ParamValue::Asset { asset: a.into() }
}

fn item<'p>(p: &'p Project, id: &str) -> &'p fin_core::Item {
    p.timelines[0].tracks[0]
        .items
        .iter()
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
}

fn over_cap(e: &CoreError) {
    assert_eq!(
        (e.code.as_str(), &e.details["max"]),
        ("INVALID_OP", &json!(256)),
        "{e:?}"
    );
}

/// Finding 2: an asset added earlier in the same transaction is named by its placeholder; the
/// stored value names the asset's id.
#[test]
fn static_and_keyframed_kind_params_resolve_a_new_asset_placeholder() {
    let new = || av_asset("$b", secs(10));
    for (p, item_id, path) in [
        (with_generator(), "gen1", "params.matte"),
        (with_pack_effect(), "c1", "effects.fx1.matte"),
    ] {
        for mode in MODES {
            let a = run(&p, vec![new(), set(item_id, path, asset_ref("$b"))], mode)
                .unwrap_or_else(|e| panic!("{path} {mode:?}: {e:?}"));
            let b = a.bindings["$b"].clone();
            let stored = fin_core::params::get(item(&a.project, item_id), path).unwrap();
            assert_eq!(stored, Some(asset_ref(&b)), "{path} {mode:?}");
            assert_eq!(undo(&a).timelines, p.timelines, "{path} {mode:?}");
            let k = key(item_id, path, "$k", asset_ref("$b"), Interp::Hold);
            let a = run(&p, vec![new(), k], mode)
                .unwrap_or_else(|e| panic!("{path} key {mode:?}: {e:?}"));
            let keys = &item(&a.project, item_id).common.keyframes[path];
            assert_eq!(keys[0].value, asset_ref(&b), "{path} {mode:?}");
        }
    }
}

/// Finding 2: the restores that bring kind params back resolve placeholders too
/// (`effect.restore`, `keyframe.restore`, `item.restore`).
#[test]
fn restores_resolve_a_new_asset_placeholder() {
    let p = with_pack_effect();
    let keyed = apply_inside(
        &p,
        vec![key(
            "c1",
            "effects.fx1.radius",
            "$k",
            ParamValue::Number(1.0),
            Interp::Linear,
        )],
    )
    .project;
    let rm_fx: Op = EffectRemove {
        item: "c1".into(),
        effect: "fx1".into(),
    }
    .into();
    let rm_key: Op = KeyframeRemove {
        item: "c1".into(),
        path: "effects.fx1.radius".into(),
        key: Some("kf1".into()),
        at: None,
    }
    .into();
    let rm_item: Op = ItemRemove {
        id: "c1".into(),
        mode: DeleteMode::Lift,
    }
    .into();
    for mode in MODES {
        for rm in [rm_fx.clone(), rm_key.clone(), rm_item.clone()] {
            let mut inv = apply_inside(&keyed, vec![rm.clone()]).inverse;
            let name = inv[0].name();
            match &mut inv[0] {
                Op::EffectRestore(r) => {
                    r.effect.params.insert("matte".into(), asset_ref("$b"));
                    let keys = r.keyframes.values_mut().next().unwrap();
                    keys[0].value = asset_ref("$b");
                }
                Op::KeyframeRestore(r) => r.value = asset_ref("$b"),
                Op::ItemRestore(r) => {
                    let fx = &mut r.item.common.effects[0];
                    fx.params.insert("matte".into(), asset_ref("$b"));
                }
                o => panic!("{o:?}"),
            }
            let ops = vec![av_asset("$b", secs(10)), rm, inv.remove(0)];
            let a = run(&keyed, ops, mode).unwrap_or_else(|e| panic!("{name} {mode:?}: {e:?}"));
            let b = a.bindings["$b"].clone();
            let c1 = item(&a.project, "c1");
            let text = serde_json::to_string(&c1.common).unwrap();
            assert!(!text.contains("$b"), "{name} {mode:?}: {text}");
            assert!(
                text.contains(&format!("\"{b}\"")),
                "{name} {mode:?}: {text}"
            );
        }
    }
    // A generator's params in an item.restore.
    let g = with_generator();
    let rm: Op = ItemRemove {
        id: "gen1".into(),
        mode: DeleteMode::Lift,
    }
    .into();
    let mut inv = apply_inside(&g, vec![rm.clone()]).inverse;
    let Op::ItemRestore(r) = &mut inv[0] else {
        panic!("not a restore")
    };
    let ItemBody::Generator { params, .. } = &mut r.item.body else {
        panic!("not a generator")
    };
    params.insert("matte".into(), asset_ref("$b"));
    for mode in MODES {
        let ops = vec![av_asset("$b", secs(10)), rm.clone(), inv[0].clone()];
        let a = run(&g, ops, mode).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        let got = fin_core::params::get(item(&a.project, "gen1"), "params.matte").unwrap();
        assert_eq!(got, Some(asset_ref(&a.bindings["$b"])));
    }
}

/// Finding 3: removing a key of a pack effect's param is an edit of it: `PARAM_UNKNOWN` from
/// a client, as setting one is; replay and internal applies (an undo) remove it.
#[test]
fn a_client_keyframe_remove_on_a_pack_effect_param_is_refused() {
    let p = with_pack_effect();
    let k = key(
        "c1",
        "effects.fx1.radius",
        "$k",
        ParamValue::Number(1.0),
        Interp::Linear,
    );
    let keyed = apply_inside(&p, vec![k]).project;
    let rm: Op = KeyframeRemove {
        item: "c1".into(),
        path: "effects.fx1.radius".into(),
        key: Some("kf1".into()),
        at: None,
    }
    .into();
    let e = try_apply(&keyed, vec![rm.clone()]).unwrap_err();
    assert_eq!(e.code, "PARAM_UNKNOWN", "{e:?}");
    for mode in MODES {
        let a = run(&keyed, vec![rm.clone()], mode).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        assert_eq!(a.project, p, "{mode:?}");
        assert_eq!(undo(&a), keyed, "{mode:?}");
    }
}

/// Finding 4: `enabled` is an effect's own switch, never a param: a pack effect's `params`
/// may not hold it (a restore that does is refused), so it never escapes the count.
#[test]
fn a_pack_effect_params_map_holding_enabled_is_refused() {
    let p = with_pack_effect();
    let rm_fx: Op = EffectRemove {
        item: "c1".into(),
        effect: "fx1".into(),
    }
    .into();
    let rm_item: Op = ItemRemove {
        id: "c1".into(),
        mode: DeleteMode::Lift,
    }
    .into();
    for rm in [rm_fx, rm_item] {
        let mut inv = apply_inside(&p, vec![rm.clone()]).inverse;
        let fx = match &mut inv[0] {
            Op::EffectRestore(r) => &mut r.effect,
            Op::ItemRestore(r) => &mut r.item.common.effects[0],
            o => panic!("{o:?}"),
        };
        fx.params.insert("enabled".into(), ParamValue::Bool(false));
        for mode in MODES {
            let e = run(&p, vec![rm.clone(), inv[0].clone()], mode).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details["path"]),
                ("INVALID_OP", &json!("effects.fx1.enabled")),
                "{mode:?}: {e:?}"
            );
        }
    }
}

fn n(i: usize) -> (String, ParamValue) {
    (format!("p{i}"), ParamValue::Number(1.0))
}

/// Finding 4: an `effect.restore` or internal `effect.add` counts the names the item already
/// holds under the effect's prefix (keyframes an earlier `item.restore` left there) with its
/// own, so the effect never holds more than 256 (and a split never clones more).
#[test]
fn a_pack_effect_counts_the_names_its_item_already_holds() {
    let p = with_pack_effect();
    let rm_fx: Op = EffectRemove {
        item: "c1".into(),
        effect: "fx1".into(),
    }
    .into();
    let gone = apply_inside(&p, vec![rm_fx.clone()]);
    let restore = gone.inverse.clone();
    // c1 back without fx1 but with a key at `effects.fx1.extra`.
    let rm_item: Op = ItemRemove {
        id: "c1".into(),
        mode: DeleteMode::Lift,
    }
    .into();
    let mut inv = apply_inside(&gone.project, vec![rm_item.clone()]).inverse;
    let Op::ItemRestore(r) = &mut inv[0] else {
        panic!("not a restore")
    };
    let k = fin_core::Keyframe {
        id: "kf9".into(),
        at: secs(1),
        value: ParamValue::Number(1.0),
        interp: Interp::Linear,
    };
    r.item
        .common
        .keyframes
        .insert("effects.fx1.extra".into(), vec![k]);
    let held = apply_inside(&gone.project, vec![rm_item, inv.remove(0)]).project;
    for mode in MODES {
        // 255 params and `extra` fill it; 256 params and `extra` are one too many.
        let with = |count: usize| -> Op {
            let mut r = restore[0].clone();
            let Op::EffectRestore(x) = &mut r else {
                panic!("not a restore")
            };
            x.effect.params = (0..count).map(n).collect();
            r
        };
        run(&held, vec![with(255)], mode).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        over_cap(&run(&held, vec![with(256)], mode).unwrap_err());
        let add = |count: usize| -> Op {
            EffectAdd {
                item: "c1".into(),
                id: "fx1".into(),
                kind: "@acme/fx:glow".into(),
                at: None,
                params: (0..count).map(n).collect(),
            }
            .into()
        };
        if mode == ApplyMode::Internal {
            run(&held, vec![add(255)], mode).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
            over_cap(&run(&held, vec![add(256)], mode).unwrap_err());
        }
    }
}

/// Finding 6: an inverse re-sets a kind param's stored value although keys now animate it
/// (`PARAM_ANIMATED` is the client's rule), and a key's Bézier comes back as it was (its
/// ranges are the client's rule); structure still holds.
#[test]
fn internal_kind_param_inverses_skip_the_client_value_rules() {
    let wild = Interp::Bezier {
        x1: 0.5,
        y1: 500.0,
        x2: 0.5,
        y2: -500.0,
    };
    for (p, item_id, path) in [
        (with_generator(), "gen1", "params.scale"),
        (with_pack_effect(), "c1", "effects.fx1.radius"),
    ] {
        let edit = apply_inside(&p, vec![set(item_id, path, ParamValue::Number(9.0))]);
        let k = key(item_id, path, "$k", ParamValue::Number(1.0), Interp::Linear);
        let animated = apply_inside(&edit.project, vec![k]).project;
        for mode in MODES {
            let back = run(&animated, edit.inverse.clone(), mode)
                .unwrap_or_else(|e| panic!("{path} {mode:?}: {e:?}"));
            let v = fin_core::params::get(item(&back.project, item_id), path).unwrap();
            assert_eq!(v, fin_core::params::get(item(&p, item_id), path).unwrap());
            let curved = key(item_id, path, "$k", ParamValue::Number(1.0), wild);
            let a = run(&p, vec![curved], mode)
                .unwrap_or_else(|e| panic!("{path} bezier {mode:?}: {e:?}"));
            let rm: Op = KeyframeRemove {
                item: item_id.into(),
                path: path.into(),
                key: Some(a.bindings["$k"].clone()),
                at: None,
            }
            .into();
            let removed = run(&a.project, vec![rm], ApplyMode::Internal).unwrap();
            let restored = run(&removed.project, removed.inverse.clone(), mode)
                .unwrap_or_else(|e| panic!("{path} restore {mode:?}: {e:?}"));
            assert_eq!(restored.project, a.project, "{path} {mode:?}");
            // A non-finite curve is structural.
            let nan = Interp::Bezier {
                x1: 0.5,
                y1: f64::NAN,
                x2: 0.5,
                y2: 0.0,
            };
            let bad = key(item_id, path, "$k", ParamValue::Number(1.0), nan);
            assert!(run(&p, vec![bad], mode).is_err(), "{path} {mode:?}");
        }
    }
}

/// Finding 7: a key is judged as the parameter `<path>#<key>`, so a param name holding `#`
/// could collide with a key of another param: names refuse `#` in every mode.
#[test]
fn a_kind_param_name_may_not_hold_a_hash() {
    for (p, item_id, path) in [
        (with_generator(), "gen1", "params.x#kf1"),
        (with_pack_effect(), "c1", "effects.fx1.x#kf1"),
    ] {
        for mode in MODES {
            let e = run(&p, vec![set(item_id, path, ParamValue::Number(1.0))], mode).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details["path"]),
                ("INVALID_OP", &json!(path)),
                "{mode:?}: {e:?}"
            );
        }
    }
}
