//! `eval_frame` of an item's mask list (arch D47, #314; plan arch-vocabularies Task 6 point
//! 6): `Layer.masks` beside the legacy `Layer.mask`, in list order, enabled entries only, each
//! resolved at the frame's time; a track matte's layers planned once per evaluated timeline
//! instance (`FramePlan.mattes`, a nested instance's `NestedPlan.mattes`). Plans without masks
//! keep their bytes (the eval corpus is unchanged).

use crate::eval_common;

use eval_common::*;
use fin_core::eval::eval_frame;
use fin_core::{Interp, Item, ItemBody, ParamValue, Project, Rational, TrackKind};
use serde_json::{Value, json};

/// `item` with its `masks` set from JSON, as a record carries them.
fn with_masks(item: Item, masks: Value) -> Item {
    let mut v = serde_json::to_value(&item).unwrap();
    v["masks"] = masks;
    serde_json::from_value(v).unwrap()
}

fn with_legacy(item: Item, matte: &str) -> Item {
    let mut v = serde_json::to_value(&item).unwrap();
    v["mask"] = json!({ "matte": matte, "feather": 1.0 });
    serde_json::from_value(v).unwrap()
}

fn plan(p: &Project, t: Rational) -> Value {
    serde_json::to_value(eval_frame(p, "tl1", t, None).unwrap()).unwrap()
}

fn track_mask(id: &str, track: &str) -> Value {
    json!({ "id": id, "source": { "kind": "track", "track": track, "channel": "alpha" } })
}

fn nested(id: &str, start: Rational, duration: Rational, tl: &str, source_in: Rational) -> Item {
    let body = ItemBody::Nested {
        timeline: tl.into(),
        source_in,
    };
    Item::new(id, start, duration, body)
}

#[test]
fn masks_resolve_in_list_order_after_the_legacy_mask() {
    let c = clip("c1", secs(0), secs(2), secs(10));
    let c = with_legacy(c, "ar0");
    let c = with_masks(
        c,
        json!([
            { "id": "mk2", "source": { "kind": "matte", "matte": "ar1" }, "mode": "subtract",
              "invert": true },
            { "id": "mk1", "source": { "kind": "shape", "shape": "ellipse",
              "center": [0.5, 0.5], "size": [0.4, 0.2], "rotation": 30.0, "radius": 0.25 },
              "mode": "add", "feather": 3.0, "choke": 5000.0 },
        ]),
    );
    let c = keyed(
        c,
        "masks.mk1.center",
        vec![
            kf(secs(0), ParamValue::Vec2([0.0, 0.0]), Interp::Linear),
            kf(secs(4), ParamValue::Vec2([1.0, 1.0]), Interp::Linear),
        ],
    );
    let c = keyed(
        c,
        "masks.mk1.feather",
        vec![kf(secs(0), ParamValue::Number(-2.0), Interp::Linear)],
    );
    let p = project_with(vec![timeline(
        "tl1",
        vec![track("t1", TrackKind::Video, vec![c])],
    )]);
    let v = plan(&p, secs(1));
    let l = &v["layers"][0];
    assert_eq!(l["mask"]["matte"], "ar0", "the legacy mask stays first");
    assert_eq!(
        l["masks"],
        json!([
            { "id": "mk2", "mode": "subtract", "feather": 0.0, "choke": 0.0, "invert": true,
              "source": { "kind": "matte", "matte": "ar1", "time": "3" } },
            { "id": "mk1", "mode": "add", "feather": 0.0, "choke": 1000.0, "invert": false,
              "source": { "kind": "shape", "shape": "ellipse", "center": [0.25, 0.25],
                          "size": [0.4, 0.2], "rotation": 30.0, "radius": 0.25 } },
        ])
    );
    assert!(v.get("mattes").is_none(), "no track matte, no mattes");
}

#[test]
fn track_matte_is_planned_once_per_instance() {
    let user1 = with_masks(
        clip("c1", secs(0), secs(0), secs(5)),
        json!([track_mask("mk1", "t3")]),
    );
    let user2 = with_masks(
        clip("c4", secs(0), secs(0), secs(5)),
        json!([track_mask("mk2", "t3")]),
    );
    let mut matte = track(
        "t3",
        TrackKind::Video,
        vec![clip("c3", secs(0), secs(7), secs(5))],
    );
    matte.mute = true;
    let p = project_with(vec![timeline(
        "tl1",
        vec![
            track("t1", TrackKind::Video, vec![user1]),
            matte,
            track("t4", TrackKind::Video, vec![user2]),
        ],
    )]);
    let v = plan(&p, secs(2));
    let layers: Vec<&str> = v["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["item"].as_str().unwrap())
        .collect();
    assert_eq!(layers, ["c1", "c4"], "a hidden matte track does not draw");
    let mattes = v["mattes"].as_object().unwrap();
    assert_eq!(mattes.keys().collect::<Vec<_>>(), ["t3"]);
    assert_eq!(mattes["t3"].as_array().unwrap().len(), 1);
    assert_eq!(mattes["t3"][0]["item"], "c3");
    assert_eq!(mattes["t3"][0]["source"]["time"], "9");
    assert_eq!(
        v["layers"][0]["masks"][0]["source"],
        json!({ "kind": "track", "track": "t3", "channel": "alpha" })
    );
    // Past the matte track's item, the matte is empty: no layers, still planned.
    let short = {
        let mut p = p.clone();
        p.timelines[0].tracks[1].items[0].duration = secs(1);
        p
    };
    assert_eq!(plan(&short, secs(2))["mattes"]["t3"], json!([]));
}

#[test]
fn nested_timeline_twice_at_two_times_has_two_matte_plans() {
    let user = with_masks(
        clip("c8", secs(0), secs(0), secs(20)),
        json!([track_mask("mk1", "t9")]),
    );
    let inner = timeline(
        "tl2",
        vec![
            track("t8", TrackKind::Video, vec![user]),
            track(
                "t9",
                TrackKind::Video,
                vec![clip("c9", secs(0), secs(10), secs(20))],
            ),
        ],
    );
    let outer = timeline(
        "tl1",
        vec![
            track(
                "t1",
                TrackKind::Video,
                vec![nested("n1", secs(0), secs(5), "tl2", secs(0))],
            ),
            track(
                "t2",
                TrackKind::Video,
                vec![nested("n2", secs(0), secs(5), "tl2", secs(3))],
            ),
        ],
    );
    let p = project_with(vec![outer, inner]);
    let v = plan(&p, secs(1));
    assert!(
        v.get("mattes").is_none(),
        "the root timeline has no track matte"
    );
    let times: Vec<Value> = v["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["nested"]["mattes"]["t9"][0]["source"]["time"].clone())
        .collect();
    // n1 evaluates tl2 at 1 (c9 reads 11); n2 at 4 (c9 reads 14).
    assert_eq!(times, [json!("11"), json!("14")]);
}

#[test]
fn non_finite_mask_number_fails_the_plan_check() {
    let c = with_masks(
        clip("c1", secs(0), secs(0), secs(5)),
        json!([{ "id": "mk1", "source": { "kind": "shape", "shape": "rect",
                 "center": [0.5, 0.5], "size": [1.0, 1.0] } }]),
    );
    let c = keyed(
        c,
        "masks.mk1.center",
        vec![kf(secs(0), ParamValue::Vec2([f64::NAN, 0.0]), Interp::Hold)],
    );
    let p = project_with(vec![timeline(
        "tl1",
        vec![track("t1", TrackKind::Video, vec![c])],
    )]);
    let e = eval_frame(&p, "tl1", secs(1), None).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.details["path"].as_str()),
        ("INTERNAL", Some("/layers/0/masks/0"))
    );
}

#[test]
fn disabled_mask_is_absent() {
    let c = with_masks(
        clip("c1", secs(0), secs(0), secs(5)),
        json!([
            { "id": "mk1", "source": { "kind": "matte", "matte": "ar1" }, "enabled": false },
            { "id": "mk2", "source": { "kind": "matte", "matte": "ar2" } },
            { "id": "mk3", "source": { "kind": "track", "track": "t3", "channel": "luma" },
              "enabled": false },
        ]),
    );
    let p = project_with(vec![timeline(
        "tl1",
        vec![
            track("t1", TrackKind::Video, vec![c]),
            track(
                "t3",
                TrackKind::Video,
                vec![clip("c3", secs(0), secs(0), secs(5))],
            ),
        ],
    )]);
    let v = plan(&p, secs(1));
    let ids: Vec<&str> = v["layers"][0]["masks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["mk2"]);
    assert!(
        v.get("mattes").is_none(),
        "a disabled track mask plans no matte"
    );
    // All disabled: no `masks` key at all, the plan's bytes as without the list.
    let mut q = p.clone();
    let mut bare = p.clone();
    bare.timelines[0].tracks[0].items[0] = clip("c1", secs(0), secs(0), secs(5));
    let v2 = serde_json::to_value(&q.timelines[0].tracks[0].items[0]).unwrap();
    let mut v2 = v2;
    for m in v2["masks"].as_array_mut().unwrap() {
        m["enabled"] = json!(false);
    }
    q.timelines[0].tracks[0].items[0] = serde_json::from_value(v2).unwrap();
    assert_eq!(plan(&q, secs(1)), plan(&bare, secs(1)));
}
