//! An effect of a kind this build has no spec for (a pack's, `@acme/fx:glow`, until 8H pins
//! it) is policy-only, as generator params are (plan arch-vocabularies review, design H): a
//! client may not add one or edit its params (`PARAM_UNKNOWN`), while replay and internal
//! applies store them with their shape checked, so a later schema's records never fail or
//! skip on them.

use crate::common;

use common::*;
use fin_core::{
    Applied, ApplyMode, CoreError, DeleteMode, EffectAdd, EffectRemove, Interp, ItemRemove,
    KeyframeSet, MemIds, Op, ParamSet, ParamValue, Project, apply_tx_mode,
};
use serde_json::json;

fn run(p: &Project, ops: Vec<Op>, mode: ApplyMode) -> Result<Applied, CoreError> {
    apply_tx_mode(p, &tx(ops), &mut MemIds::after(p), mode)
}

fn add() -> Op {
    EffectAdd {
        item: "c1".into(),
        id: "$fx".into(),
        kind: "@acme/fx:glow".into(),
        at: None,
        params: [("radius".to_string(), ParamValue::Number(2.0))].into(),
    }
    .into()
}

fn with_pack_effect() -> (Project, String) {
    let a = run(&with_clips(&[4]), vec![add()], ApplyMode::Replay).unwrap();
    let fx = a.bindings["$fx"].clone();
    (a.project, fx)
}

fn effect_params(p: &Project) -> serde_json::Value {
    serde_json::to_value(&p.timelines[0].tracks[0].items[0].common.effects[0].params).unwrap()
}

#[test]
fn a_pack_effect_is_added_by_replay_and_internal_applies_only() {
    let p = with_clips(&[4]);
    let e = try_apply(&p, vec![add()]).unwrap_err();
    assert_eq!(e.code, "PARAM_UNKNOWN");
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let a = run(&p, vec![add()], mode).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        assert_eq!(effect_params(&a.project), json!({ "radius": 2.0 }));
        assert_eq!(undo(&a), p);
    }
}

#[test]
fn pack_effect_params_are_edited_by_replay_and_internal_applies_only() {
    let (p, fx) = with_pack_effect();
    let path = format!("effects.{fx}.radius");
    let set = |v: f64| -> Op {
        ParamSet {
            item: "c1".into(),
            path: path.clone(),
            value: Some(ParamValue::Number(v)),
        }
        .into()
    };
    let key: Op = KeyframeSet {
        item: "c1".into(),
        path: path.clone(),
        key: Some("$k".into()),
        at: Some(secs(1)),
        value: ParamValue::Number(5.0),
        interp: Interp::Linear,
    }
    .into();
    assert_eq!(
        try_apply(&p, vec![set(3.0)]).unwrap_err().code,
        "PARAM_UNKNOWN"
    );
    assert_eq!(
        try_apply(&p, vec![key.clone()]).unwrap_err().code,
        "PARAM_UNKNOWN"
    );
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let a = run(&p, vec![set(3.0)], mode).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        assert_eq!(effect_params(&a.project), json!({ "radius": 3.0 }));
        assert_eq!(undo(&a), p);
        let k = run(&p, vec![key.clone()], mode).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        assert_eq!(
            k.project.timelines[0].tracks[0].items[0].common.keyframes[&path].len(),
            1
        );
        assert_eq!(undo(&k), p);
        let e = run(&p, vec![set(f64::INFINITY)], mode).unwrap_err();
        assert_eq!(e.code, "INVALID_RANGE", "{mode:?}");
    }
}

fn add_with(params: Vec<(String, ParamValue)>) -> Op {
    EffectAdd {
        item: "c1".into(),
        id: "$fx".into(),
        kind: "@acme/fx:glow".into(),
        at: None,
        params: params.into_iter().collect(),
    }
    .into()
}

fn n(i: usize) -> (String, ParamValue) {
    (format!("p{i}"), ParamValue::Number(1.0))
}

fn pset(path: &str, v: f64) -> Op {
    ParamSet {
        item: "c1".into(),
        path: path.into(),
        value: Some(ParamValue::Number(v)),
    }
    .into()
}

fn pkey(path: &str, k: usize) -> Op {
    KeyframeSet {
        item: "c1".into(),
        path: path.into(),
        key: Some(format!("$k{k}")),
        at: Some(secs(1)),
        value: ParamValue::Number(1.0),
        interp: Interp::Linear,
    }
    .into()
}

fn over_cap(e: &CoreError) {
    assert_eq!(
        (e.code.as_str(), &e.details["max"]),
        ("INVALID_OP", &json!(256)),
        "{e:?}"
    );
}

/// The `effect.restore` that undoes a removal of effect `fx` of `p`, after `edit` changes it.
fn restore_of(p: &Project, fx: &str, edit: impl FnOnce(&mut fin_core::EffectRestore)) -> Op {
    let rm: Op = EffectRemove {
        item: "c1".into(),
        effect: fx.into(),
    }
    .into();
    let a = run(p, vec![rm], ApplyMode::Internal).unwrap();
    let mut inv = a.inverse.clone();
    let Op::EffectRestore(r) = &mut inv[0] else {
        panic!("not a restore: {inv:?}");
    };
    edit(r);
    inv.remove(0)
}

#[test]
fn pack_effect_param_bounds_are_structural_in_every_mode() {
    let (p, fx) = with_pack_effect();
    let long = "n".repeat(65);
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let fresh = with_clips(&[4]);
        // effect.add: names, count, finite floats and existing assets.
        for bad in [long.as_str(), "", "a.b", "a\u{7}"] {
            let e = run(
                &fresh,
                vec![add_with(vec![(bad.into(), ParamValue::Number(1.0))])],
                mode,
            )
            .unwrap_err();
            assert_eq!(e.code, "INVALID_OP", "{mode:?} {bad:?}: {e:?}");
        }
        let e = run(&fresh, vec![add_with((0..257).map(n).collect())], mode).unwrap_err();
        over_cap(&e);
        assert!(run(&fresh, vec![add_with((0..256).map(n).collect())], mode).is_ok());
        let missing = ("m".to_string(), ParamValue::Asset { asset: "a9".into() });
        let e = run(&fresh, vec![add_with(vec![missing.clone()])], mode).unwrap_err();
        assert_eq!(e.code, "NOT_FOUND", "{mode:?}");
        // effect.restore: the same bounds.
        let big = restore_of(&p, &fx, |r| r.effect.params = (0..257).map(n).collect());
        over_cap(
            &run(
                &p,
                vec![
                    EffectRemove {
                        item: "c1".into(),
                        effect: fx.clone(),
                    }
                    .into(),
                    big,
                ],
                mode,
            )
            .unwrap_err(),
        );
        let bad = restore_of(&p, &fx, |r| {
            r.effect
                .params
                .insert("a.b".into(), ParamValue::Number(1.0));
        });
        let e = run(
            &p,
            vec![
                EffectRemove {
                    item: "c1".into(),
                    effect: fx.clone(),
                }
                .into(),
                bad,
            ],
            mode,
        )
        .unwrap_err();
        assert_eq!(e.code, "INVALID_OP", "{mode:?}");
        let gone = restore_of(&p, &fx, |r| {
            r.effect.params.insert(missing.0.clone(), missing.1.clone());
        });
        let e = run(
            &p,
            vec![
                EffectRemove {
                    item: "c1".into(),
                    effect: fx.clone(),
                }
                .into(),
                gone,
            ],
            mode,
        )
        .unwrap_err();
        assert_eq!(e.code, "NOT_FOUND", "{mode:?}");
        // param.set and keyframe.set: the name, and the count with the new name.
        for bad in [
            format!("effects.{fx}.{long}"),
            format!("effects.{fx}.a\u{7}"),
        ] {
            let e = run(&p, vec![pset(&bad, 1.0)], mode).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details["path"]),
                ("INVALID_OP", &json!(bad))
            );
            let e = run(&p, vec![pkey(&bad, 0)], mode).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details["path"]),
                ("INVALID_OP", &json!(bad))
            );
        }
        // It holds `radius`: 255 more fill it.
        let fill: Vec<Op> = (0..255)
            .map(|i| pset(&format!("effects.{fx}.p{i}"), 1.0))
            .collect();
        let full = run(&p, fill, mode).unwrap().project;
        over_cap(&run(&full, vec![pset(&format!("effects.{fx}.extra"), 1.0)], mode).unwrap_err());
        over_cap(&run(&full, vec![pkey(&format!("effects.{fx}.extra"), 0)], mode).unwrap_err());
        assert!(run(&full, vec![pset(&format!("effects.{fx}.p0"), 2.0)], mode).is_ok());
        assert!(run(&full, vec![pkey(&format!("effects.{fx}.p0"), 0)], mode).is_ok());
    }
}

#[test]
fn keyframed_pack_effect_names_count_toward_the_cap() {
    let (p, fx) = with_pack_effect();
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        // `radius` plus 255 keyframed names is 256: a 257th name is refused by either op.
        let keys: Vec<Op> = (0..255)
            .map(|i| pkey(&format!("effects.{fx}.k{i}"), i))
            .collect();
        let full = run(&p, keys, mode).unwrap().project;
        over_cap(&run(&full, vec![pset(&format!("effects.{fx}.extra"), 1.0)], mode).unwrap_err());
        over_cap(&run(&full, vec![pkey(&format!("effects.{fx}.extra"), 0)], mode).unwrap_err());
        // A name it holds is not new.
        run(
            &full,
            vec![pset(&format!("effects.{fx}.radius"), 1.0)],
            mode,
        )
        .unwrap();
        // An effect.restore of 200 params and 57 keyframed names is refused.
        let big = restore_of(&full, &fx, |r| {
            r.effect.params = (0..200).map(n).collect();
            let keys = r.keyframes.values().next().unwrap().clone();
            r.keyframes = (0..57)
                .map(|i| {
                    let mut keys = keys.clone();
                    keys[0].id = format!("kf{}", 1000 + i);
                    (format!("effects.{fx}.k{i}"), keys)
                })
                .collect();
        });
        let rm: Op = EffectRemove {
            item: "c1".into(),
            effect: fx.clone(),
        }
        .into();
        over_cap(&run(&full, vec![rm, big], mode).unwrap_err());
        // So is an item.restore of an item whose pack effect has that many.
        let rm: Op = ItemRemove {
            id: "c1".into(),
            mode: DeleteMode::Lift,
        }
        .into();
        let a = run(&full, vec![rm.clone()], ApplyMode::Internal).unwrap();
        let mut inv = a.inverse.clone();
        let Op::ItemRestore(r) = &mut inv[0] else {
            panic!("not a restore: {inv:?}");
        };
        r.item.common.effects[0].params = (0..1).map(n).collect();
        assert!(run(&full, vec![rm.clone(), inv[0].clone()], mode).is_ok());
        let Op::ItemRestore(r) = &mut inv[0] else {
            unreachable!()
        };
        r.item.common.effects[0].params = (0..2).map(n).collect();
        over_cap(&run(&full, vec![rm, inv[0].clone()], mode).unwrap_err());
    }
}

/// Review A: the bounds refuse nothing history already holds. A record of the shapes written
/// before them (a known kind's effect with a param and a keyframe, client-written)
/// replays, and the undo of a track removal holding it puts it back; so does a pack effect at
/// the bounds' edge (256 names), the most this branch's own applies could write.
#[test]
fn records_of_existing_shapes_replay_and_undo() {
    let p = with_clips(&[4]);
    let blur: Op = EffectAdd {
        item: "c1".into(),
        id: "$fx".into(),
        kind: "blur".into(),
        at: None,
        params: [("radius".to_string(), ParamValue::Number(2.0))].into(),
    }
    .into();
    let written = try_apply(&p, vec![blur.clone()]).unwrap();
    let fx = written.bindings["$fx"].clone();
    let key = pkey(&format!("effects.{fx}.radius"), 0);
    let written = try_apply(&written.project, vec![key.clone()]).unwrap();
    let mut wide = (0..255).map(n).collect::<Vec<_>>();
    wide.push(("radius".into(), ParamValue::Number(1.0)));
    for (base, ops) in [
        (p.clone(), vec![blur]),
        (with_clips(&[4]), vec![add_with(wide)]),
    ] {
        let replayed = run(&base, ops, ApplyMode::Replay).unwrap();
        assert_eq!(undo(&replayed), base);
        let rm: Op = fin_core::TrackRemove {
            track: "t1".into(),
            with_items: true,
        }
        .into();
        let gone = run(&replayed.project, vec![rm], ApplyMode::Internal).unwrap();
        assert_eq!(undo(&gone), replayed.project);
    }
    let rm: Op = fin_core::TrackRemove {
        track: "t1".into(),
        with_items: true,
    }
    .into();
    let gone = run(&written.project, vec![rm], ApplyMode::Replay).unwrap();
    assert_eq!(undo(&gone), written.project);
}

/// An effect's `enabled` is its switch, not a kind param: a client switches a pack effect off
/// and on through the registry's bool rule, no mode keys or sets a non-bool on it
/// (`PARAM_TYPE`), and a client keys no switch (`PARAM_NOT_ANIMATABLE`).
#[test]
fn a_pack_effects_enabled_is_its_switch_in_every_mode() {
    let (p, fx) = with_pack_effect();
    let path = format!("effects.{fx}.enabled");
    let off: Op = ParamSet {
        item: "c1".into(),
        path: path.clone(),
        value: Some(ParamValue::Bool(false)),
    }
    .into();
    let a = apply(&p, vec![off]);
    assert!(!a.project.timelines[0].tracks[0].items[0].common.effects[0].enabled);
    assert_eq!(undo(&a), p);
    let key = |value: ParamValue| -> Op {
        KeyframeSet {
            item: "c1".into(),
            path: path.clone(),
            key: Some("$k".into()),
            at: Some(secs(1)),
            value,
            interp: Interp::Hold,
        }
        .into()
    };
    let text: Op = ParamSet {
        item: "c1".into(),
        path: path.clone(),
        value: Some(ParamValue::Text("off".into())),
    }
    .into();
    for mode in [ApplyMode::Client, ApplyMode::Internal, ApplyMode::Replay] {
        for op in [text.clone(), key(ParamValue::Number(1.0))] {
            let e = run(&p, vec![op], mode).expect_err("a non-bool enabled");
            assert_eq!(e.code, "PARAM_TYPE", "{mode:?}: {e:?}");
        }
    }
    // A client keys no switch: its spec is not animatable.
    let e = try_apply(&p, vec![key(ParamValue::Bool(false))]).expect_err("a keyed enabled");
    assert_eq!(e.code, "PARAM_NOT_ANIMATABLE", "{e:?}");
}

/// The client refusals of a pack effect say why: there is no spec yet (`reason: notYet`), which
/// a copy of a newer record maps to `NEWER_FORMAT`.
#[test]
fn pack_effect_refusals_are_not_yet() {
    let e = try_apply(&with_clips(&[4]), vec![add()]).unwrap_err();
    assert_eq!(e.details["reason"], json!("notYet"), "{e:?}");
    let (p, fx) = with_pack_effect();
    let set: Op = ParamSet {
        item: "c1".into(),
        path: format!("effects.{fx}.radius"),
        value: Some(ParamValue::Number(3.0)),
    }
    .into();
    let e = try_apply(&p, vec![set]).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("PARAM_UNKNOWN", &json!("notYet")),
        "{e:?}"
    );
}

/// A reserved `enabled` among an added effect's params is refused for itself in every mode,
/// before a client's `notYet` for the pack kind: no update makes it a param (#607).
#[test]
fn an_added_enabled_is_refused_before_not_yet() {
    let op = add_with(vec![("enabled".into(), ParamValue::Bool(false))]);
    for mode in [ApplyMode::Client, ApplyMode::Internal, ApplyMode::Replay] {
        let e = run(&with_clips(&[4]), vec![op.clone()], mode).expect_err("a reserved enabled");
        assert_eq!(e.code, "PARAM_UNKNOWN", "{mode:?}: {e:?}");
        assert_eq!(e.details["alternatives"], json!([]), "{mode:?}: {e:?}");
        assert!(e.details.get("reason").is_none(), "{mode:?}: {e:?}");
    }
}
