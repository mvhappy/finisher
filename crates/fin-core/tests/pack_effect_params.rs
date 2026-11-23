//! An effect of a kind this build has no spec for (a pack's, `@acme/fx:glow`, until 8H pins
//! it) is policy-only, as generator params are (plan arch-vocabularies review, design H): a
//! client may not add one or edit its params (`PARAM_UNKNOWN`), while replay and internal
//! applies store them with their shape checked, so a later schema's records never fail or
//! skip on them.

mod common;

use common::*;
use fin_core::{
    Applied, ApplyMode, CoreError, EffectAdd, Interp, KeyframeSet, MemIds, Op, ParamSet,
    ParamValue, Project, apply_tx_mode,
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
