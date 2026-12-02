//! Generator params are policy-only (arch D47, #314; plan arch-vocabularies Task 3): until 8H
//! pins the pack whose `ParamSpec`s validate them, a client edit of `params.<name>` is
//! `INVALID_OP {reason: notYet}`, while replay and internal applies (undo, a later schema's
//! records) store any value of the shape. Only structural bounds hold in every mode: at most
//! 256 params, a name of 1 to 64 bytes without `.` or control characters, finite floats.
//! Ordinary timeline edits of a generator (a slip, an overwrite carve) are client edits.

use crate::common;

use common::*;
use fin_core::eval::eval_frame;
use fin_core::{
    Applied, ApplyMode, CoreError, DeleteMode, InsertMode, Interp, Item, ItemBody, ItemInsert,
    ItemRemove, ItemSlip, KeyframeRemove, KeyframeSet, MemIds, Op, ParamSet, ParamValue, Project,
    TrackRemove, apply_tx_mode,
};
use serde_json::json;

fn with_generator() -> Project {
    apply_inside(
        &with_clips(&[4]),
        vec![generator_insert(
            "$g",
            "t1",
            secs(4),
            secs(4),
            InsertMode::Ripple,
        )],
    )
    .project
}

fn generator(p: &Project) -> &Item {
    p.timelines[0].tracks[0]
        .items
        .iter()
        .find(|i| i.id == "gen1")
        .expect("gen1")
}

fn params(p: &Project) -> serde_json::Value {
    match &generator(p).body {
        ItemBody::Generator { params, .. } => serde_json::to_value(params).unwrap(),
        b => panic!("not a generator: {b:?}"),
    }
}

fn set(path: &str, v: Option<ParamValue>) -> Op {
    ParamSet {
        item: "gen1".into(),
        path: path.into(),
        value: v,
    }
    .into()
}

fn key(path: &str, at: i64, v: f64) -> Op {
    KeyframeSet {
        item: "gen1".into(),
        path: path.into(),
        key: Some("$k".into()),
        at: Some(secs(at)),
        value: ParamValue::Number(v),
        interp: Interp::Linear,
    }
    .into()
}

fn run(p: &Project, ops: Vec<Op>, mode: ApplyMode) -> Result<Applied, CoreError> {
    apply_tx_mode(p, &tx(ops), &mut MemIds::after(p), mode)
}

fn not_yet(e: &CoreError) {
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("INVALID_OP", &json!("notYet")),
        "{e:?}"
    );
}

#[test]
fn a_client_edit_of_generator_params_is_not_yet() {
    let p = with_generator();
    not_yet(&try_apply(&p, vec![set("params.scale", Some(ParamValue::Number(3.0)))]).unwrap_err());
    not_yet(&try_apply(&p, vec![key("params.x", 1, 2.0)]).unwrap_err());
    let k = apply_inside(&p, vec![key("params.x", 1, 2.0)]).project;
    let remove: Op = KeyframeRemove {
        item: "gen1".into(),
        path: "params.x".into(),
        key: Some("kf1".into()),
        at: None,
    }
    .into();
    not_yet(&try_apply(&k, vec![remove.clone()]).unwrap_err());
    assert_eq!(apply_inside(&k, vec![remove]).project, p);
}

#[test]
fn internal_and_replayed_sets_store_any_value_and_invert_exactly() {
    let p = with_generator();
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let a = run(
            &p,
            vec![
                set("params.scale", Some(ParamValue::Number(-0.0))),
                set("params.label", Some(ParamValue::Text("hi".into()))),
                set(
                    "params.matte",
                    Some(ParamValue::Asset { asset: "a1".into() }),
                ),
            ],
            mode,
        )
        .unwrap();
        assert_eq!(
            params(&a.project),
            json!({ "scale": 0.0, "label": "hi", "matte": { "asset": "a1" } }),
            "{mode:?}"
        );
        assert_eq!(undo(&a), p, "{mode:?}: the inverse restores");
        let cleared = run(&a.project, vec![set("params.scale", None)], mode).unwrap();
        assert_eq!(
            params(&cleared.project),
            json!({ "label": "hi", "matte": { "asset": "a1" } })
        );
        assert_eq!(undo(&cleared), a.project);
    }
}

#[test]
fn a_keyframed_generator_param_is_stored_and_evaluates() {
    let p = with_generator();
    let a = apply_inside(&p, vec![set("params.scale", Some(ParamValue::Number(1.0)))]);
    let k = apply_inside(
        &a.project,
        vec![key("params.scale", 0, 1.0), {
            let mut o = key("params.scale", 2, 3.0);
            if let Op::KeyframeSet(k) = &mut o {
                k.key = Some("$k2".into());
            }
            o
        }],
    );
    assert_eq!(
        generator(&k.project).common.keyframes["params.scale"].len(),
        2
    );
    for t in ["4", "5", "6", "7"] {
        let layers = eval_frame(&k.project, "tl1", r(t), None).unwrap().layers;
        assert_eq!(layers.len(), 1, "{t}");
    }
    assert_eq!(undo(&k), a.project);
}

#[test]
fn generator_param_bounds_are_structural_in_every_mode() {
    let p = with_generator();
    let long = format!("params.{}", "n".repeat(65));
    let at_limit = format!("params.{}", "n".repeat(64));
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let one = |path: &str, v: ParamValue| run(&p, vec![set(path, Some(v))], mode);
        assert!(one(&at_limit, ParamValue::Number(1.0)).is_ok());
        for bad in [long.as_str(), "params.", "params.a.b", "params.a\u{7}"] {
            let e = one(bad, ParamValue::Number(1.0)).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details["path"]),
                ("INVALID_OP", &json!(bad)),
                "{mode:?} {bad:?}"
            );
        }
        let e = one("params.scale", ParamValue::Number(f64::NAN)).unwrap_err();
        assert_eq!(e.code, "INVALID_RANGE");
        let e = one("params.matte", ParamValue::Asset { asset: "a9".into() }).unwrap_err();
        assert_eq!(e.code, "NOT_FOUND");
        // 255 more names fill the item (it holds `scale`); the 257th is refused, while
        // setting an existing name at the cap is not.
        let fill: Vec<Op> = (0..255)
            .map(|i| set(&format!("params.p{i}"), Some(ParamValue::Number(1.0))))
            .collect();
        let full = run(&p, fill, mode).unwrap().project;
        let e = run(
            &full,
            vec![set("params.extra", Some(ParamValue::Number(1.0)))],
            mode,
        )
        .unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["max"]),
            ("INVALID_OP", &json!(256))
        );
        assert!(
            run(
                &full,
                vec![set("params.p0", Some(ParamValue::Number(2.0)))],
                mode
            )
            .is_ok()
        );
    }
}

#[test]
fn an_embedded_generator_over_the_bounds_is_refused() {
    let mut params = serde_json::Map::new();
    for i in 0..257 {
        params.insert(format!("p{i}"), json!(1.0));
    }
    let insert = |params: serde_json::Value| -> Op {
        serde_json::from_value(json!({
            "op": "item.insert", "id": "$g", "track": "t1", "at": "4", "duration": "2",
            "mode": "ripple", "kind": "generator", "generator": "@acme/fx:Glow",
            "params": params
        }))
        .unwrap()
    };
    let p = with_clips(&[4]);
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let e = run(&p, vec![insert(json!(params.clone()))], mode).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["max"]),
            ("INVALID_OP", &json!(256))
        );
        let e = run(&p, vec![insert(json!({ "a.b": 1 }))], mode).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["path"]),
            ("INVALID_OP", &json!("params.a.b"))
        );
    }
}

fn over_cap(e: &CoreError) {
    assert_eq!(
        (e.code.as_str(), &e.details["max"]),
        ("INVALID_OP", &json!(256)),
        "{e:?}"
    );
}

#[test]
fn keyframed_generator_names_count_toward_the_cap() {
    let p = with_generator();
    let keyed = |i: usize, name: &str| -> Op {
        KeyframeSet {
            item: "gen1".into(),
            path: format!("params.{name}"),
            key: Some(format!("$k{i}")),
            at: Some(secs(1)),
            value: ParamValue::Number(1.0),
            interp: Interp::Linear,
        }
        .into()
    };
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        // `scale` plus 255 keyframed names is 256: a 257th name is refused by either op.
        let keys: Vec<Op> = (0..255).map(|i| keyed(i, &format!("k{i}"))).collect();
        let full = run(&p, keys, mode).unwrap().project;
        over_cap(&run(&full, vec![keyed(999, "extra")], mode).unwrap_err());
        let e = run(
            &full,
            vec![set("params.extra", Some(ParamValue::Number(1.0)))],
            mode,
        );
        over_cap(&e.unwrap_err());
        run(
            &full,
            vec![set("params.scale", Some(ParamValue::Number(1.0)))],
            mode,
        )
        .unwrap();
        // An item.restore (and a track.restore) of the generator with one more name.
        let rm: Op = ItemRemove {
            id: "gen1".into(),
            mode: DeleteMode::Lift,
        }
        .into();
        let mut inv = run(&full, vec![rm.clone()], ApplyMode::Internal)
            .unwrap()
            .inverse;
        assert!(run(&full, vec![rm.clone(), inv[0].clone()], mode).is_ok());
        let Op::ItemRestore(r) = &mut inv[0] else {
            panic!("not a restore: {inv:?}");
        };
        let ItemBody::Generator { params, .. } = &mut r.item.body else {
            panic!("not a generator");
        };
        params.insert("extra".into(), ParamValue::Number(1.0));
        let grown = r.item.clone();
        over_cap(&run(&full, vec![rm, inv[0].clone()], mode).unwrap_err());
        let rm: Op = TrackRemove {
            track: "t1".into(),
            with_items: true,
        }
        .into();
        let mut inv = run(&full, vec![rm.clone()], ApplyMode::Internal)
            .unwrap()
            .inverse;
        assert!(run(&full, vec![rm.clone(), inv[0].clone()], mode).is_ok());
        let Op::TrackRestore(r) = &mut inv[0] else {
            panic!("not a restore: {inv:?}");
        };
        let at = r.track.items.iter().position(|i| i.id == "gen1").unwrap();
        r.track.items[at] = grown;
        over_cap(&run(&full, vec![rm, inv[0].clone()], mode).unwrap_err());
    }
}

#[test]
fn a_client_slip_of_a_generator_moves_its_source_in() {
    let p = with_generator();
    let a = apply(
        &p,
        vec![
            ItemSlip {
                item: "gen1".into(),
                delta: secs(2),
            }
            .into(),
        ],
    );
    let g = generator(&a.project);
    assert!(matches!(&g.body, ItemBody::Generator { source_in, .. } if *source_in == secs(3)));
    assert_eq!(g.start, secs(4));
    assert_eq!(undo(&a), p);
}

#[test]
fn a_client_overwrite_carves_a_generator() {
    // The clip overwrites [3, 5): c1's tail and gen1's head, so gen1 starts at 5 and reads on
    // from where the carve leaves off (its sourceIn moves by the carved second).
    let p = with_generator();
    let a = apply(
        &p,
        vec![
            ItemInsert {
                id: "$c".into(),
                track: "t1".into(),
                at: secs(3),
                duration: secs(2),
                mode: InsertMode::Overwrite,
                body: ItemBody::Clip {
                    asset: "a1".into(),
                    source_in: secs(0),
                    speed: r("1"),
                },
            }
            .into(),
        ],
    );
    let g = generator(&a.project);
    assert_eq!((g.start, g.duration), (secs(5), secs(3)));
    assert!(
        matches!(&g.body, ItemBody::Generator { source_in, seed: 7, .. } if *source_in == secs(2)),
        "{:?}",
        g.body
    );
    assert_eq!(undo(&a), p);
}

/// Describing a generator's paths (`params::find`, what `fin param set` and `fin keyframe` look
/// a path up with): its registry paths resolve; only `params.<name>` answers `INVALID_OP
/// {reason: notYet}`, path by path, so no caller fails on the generator as a whole.
#[test]
fn describing_a_generator_refuses_only_its_kind_params() {
    use fin_core::params::{ScopeOf, find};
    let p = with_generator();
    let scope = ScopeOf::Item {
        item: generator(&p),
        template: None,
    };
    for path in ["opacity", "transform.position", "crop.left"] {
        find(&scope, path).unwrap_or_else(|e| panic!("{path}: {e:?}"));
    }
    let e = find(&scope, "params.scale").unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("INVALID_OP", &json!("notYet")),
        "{e:?}"
    );
}
