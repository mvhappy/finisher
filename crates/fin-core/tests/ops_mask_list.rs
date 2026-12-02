//! A list of masks per item (arch D47, #314; plan arch-vocabularies Task 6): `mask.add`,
//! `mask.update`, `mask.move` and `mask.drop` beside the legacy `mask`, their exact inverses,
//! the `masks.<mk>.<param>` paths, the track-matte rules (not the item's own track, a video
//! track of its timeline, no cycle; checked on the final graph) and a source kind this build
//! does not know kept verbatim. Ops are built from JSON, as a client or a record carries them.

use crate::common;

use common::ids_json::ids_cover_every_id_in_json;
use common::*;
use fin_core::{
    AssetAdd, AssetKind, CoreError, Item, MemIds, Op, Project, VideoInfo, apply_internal,
};
use serde_json::{Value, json};

fn op(v: Value) -> Op {
    serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"))
}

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

fn add(item: &str, id: &str, mask: Value) -> Op {
    op(json!({ "op": "mask.add", "item": item, "id": id, "mask": mask }))
}

fn add_at(item: &str, id: &str, mask: Value, at: u32) -> Op {
    op(json!({ "op": "mask.add", "item": item, "id": id, "mask": mask, "at": at }))
}

fn drop_mask(item: &str, mask: &str) -> Op {
    op(json!({ "op": "mask.drop", "item": item, "mask": mask }))
}

fn update(item: &str, mask: &str, source: Value) -> Op {
    op(json!({ "op": "mask.update", "item": item, "mask": mask, "source": source }))
}

fn move_mask(item: &str, mask: &str, to: u32) -> Op {
    op(json!({ "op": "mask.move", "item": item, "mask": mask, "to": to }))
}

fn key(item: &str, path: &str, at: i64, v: Value) -> Op {
    op(
        json!({ "op": "keyframe.set", "item": item, "path": path, "at": secs(at),
               "value": v, "interp": { "type": "linear" } }),
    )
}

fn set(item: &str, path: &str, v: Value) -> Op {
    op(json!({ "op": "param.set", "item": item, "path": path, "value": v }))
}

fn matte(id: &str) -> Value {
    json!({ "source": { "kind": "matte", "matte": id } })
}

fn rect() -> Value {
    json!({ "source": { "kind": "shape", "shape": "rect", "center": [0.25, 0.5],
                        "size": [0.5, 0.5], "radius": 0.1 }, "mode": "add", "feather": 2.0 })
}

fn track_src(track: &str) -> Value {
    json!({ "source": { "kind": "track", "track": track, "channel": "luma" } })
}

fn item<'a>(p: &'a Project, id: &str) -> &'a Item {
    p.timelines
        .iter()
        .flat_map(|t| &t.tracks)
        .flat_map(|t| &t.items)
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("no item {id}"))
}

/// The item's JSON, as stored.
fn json_of(p: &Project, id: &str) -> Value {
    serde_json::to_value(item(p, id)).unwrap()
}

fn masks(p: &Project, id: &str) -> Value {
    json_of(p, id).get("masks").cloned().unwrap_or(json!([]))
}

fn ids(p: &Project, id: &str) -> Vec<String> {
    masks(p, id)
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_string())
        .collect()
}

fn keys(p: &Project, id: &str) -> Vec<String> {
    json_of(p, id)
        .get("keyframes")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default()
}

fn code<T: std::fmt::Debug>(r: Result<T, CoreError>) -> String {
    r.unwrap_err().code
}

/// Clips `c1`, `c2` of `a1` on video `t1`; matte asset `a2`; video track `t3` with clip `c3`.
fn base() -> Project {
    let p = with_clips(&[4, 4]);
    let p = apply(
        &p,
        vec![
            matte_add("$m"),
            op(json!({ "op": "track.add", "id": "$v", "timeline": "tl1", "kind": "video" })),
        ],
    )
    .project;
    apply(
        &p,
        vec![insert("$c", "t3", secs(0), "a1", secs(0), secs(4))],
    )
    .project
}

#[test]
fn add_shape_matte_and_track_masks() {
    let p = base();
    assert_eq!(item(&p, "c3").id, "c3");
    let ops = vec![
        add("c1", "$k1", matte("a2")),
        add("c1", "$k2", rect()),
        add("c1", "$k3", track_src("t3")),
    ];
    for o in &ops {
        ids_cover_every_id_in_json(o);
    }
    let a = golden_apply(&p, ops);
    assert_eq!(
        masks(&a.project, "c1"),
        json!([
            { "id": "mk1", "source": { "kind": "matte", "matte": "a2" } },
            { "id": "mk2", "source": { "kind": "shape", "shape": "rect", "center": [0.25, 0.5],
              "size": [0.5, 0.5], "radius": 0.1 }, "mode": "add", "feather": 2.0 },
            { "id": "mk3", "source": { "kind": "track", "track": "t3", "channel": "luma" } },
        ])
    );
    assert_eq!(
        a.inverse,
        vec![
            drop_mask("c1", "mk3"),
            drop_mask("c1", "mk2"),
            drop_mask("c1", "mk1")
        ]
    );
    // The legacy slot is untouched, and so is every other item.
    assert!(json_of(&a.project, "c1").get("mask").is_none());
    assert_eq!(item(&a.project, "c2"), item(&p, "c2"));
    // `at` places it; past the end is INVALID_RANGE; a matte of another kind is refused.
    let b = apply(&a.project, vec![add_at("c1", "$k", matte("a2"), 0)]).project;
    assert_eq!(ids(&b, "c1"), ["mk4", "mk1", "mk2", "mk3"]);
    let far = try_apply(&a.project, vec![add_at("c1", "$k", matte("a2"), 9)]);
    assert_eq!(code(far), "INVALID_RANGE");
    assert_eq!(
        code(try_apply(&a.project, vec![add("c1", "$k", matte("a1"))])),
        "INVALID_OP"
    );
    assert_eq!(
        code(try_apply(&a.project, vec![add("c1", "$k", matte("a9"))])),
        "NOT_FOUND"
    );
}

#[test]
fn add_then_drop_restores_keyframes() {
    let p = base();
    let p = apply(
        &p,
        vec![
            add("c1", "$k", rect()),
            key("c1", "masks.$k.center", 1, json!([0.1, 0.1])),
            key("c1", "masks.$k.center", 2, json!([0.9, 0.9])),
            key("c1", "opacity", 1, json!(0.5)),
        ],
    )
    .project;
    assert_eq!(keys(&p, "c1"), ["masks.mk1.center", "opacity"]);
    let a = golden_apply(&p, vec![drop_mask("c1", "mk1")]);
    assert_eq!(masks(&a.project, "c1"), json!([]));
    assert!(
        json_of(&a.project, "c1").get("masks").is_none(),
        "omitted when empty"
    );
    assert_eq!(keys(&a.project, "c1"), ["opacity"]);
    assert_eq!(a.inverse.len(), 1);
    assert_eq!(a.inverse[0].name(), "mask.add");
    assert!(a.inverse[0].is_internal() || !a.inverse[0].ids().is_empty());
    // A client may not send the keyframes an undo carries.
    let mut inv = serde_json::to_value(&a.inverse[0]).unwrap();
    inv["id"] = json!("$x");
    assert_eq!(code(try_apply(&a.project, vec![op(inv)])), "INVALID_OP");
}

#[test]
fn update_keeps_id_and_keyframes() {
    let p = base();
    let p = apply(
        &p,
        vec![
            add("c1", "$k", rect()),
            key("c1", "masks.$k.feather", 1, json!(4.0)),
            key("c1", "masks.$k.size", 1, json!([0.2, 0.2])),
        ],
    )
    .project;
    let ellipse = json!({ "kind": "shape", "shape": "ellipse", "center": [0.5, 0.5],
                          "size": [0.3, 0.6] });
    let a = golden_apply(&p, vec![update("c1", "mk1", ellipse.clone())]);
    let m = &masks(&a.project, "c1")[0];
    assert_eq!(m["id"], "mk1");
    assert_eq!(m["source"], ellipse);
    assert_eq!(
        (m["mode"].clone(), m["feather"].clone()),
        (json!("add"), json!(2.0))
    );
    assert_eq!(
        keys(&a.project, "c1"),
        ["masks.mk1.feather", "masks.mk1.size"]
    );
    assert_eq!(a.inverse.len(), 1);
    assert_eq!(a.inverse[0].name(), "mask.update");
}

#[test]
fn move_reorders_and_inverts() {
    let p = base();
    let p = apply(
        &p,
        vec![
            add("c1", "$a", matte("a2")),
            add("c1", "$b", rect()),
            add("c1", "$c", track_src("t3")),
        ],
    )
    .project;
    let a = golden_apply(&p, vec![move_mask("c1", "mk3", 0)]);
    assert_eq!(ids(&a.project, "c1"), ["mk3", "mk1", "mk2"]);
    assert_eq!(a.inverse, vec![move_mask("c1", "mk3", 2)]);
    assert_eq!(
        code(try_apply(&p, vec![move_mask("c1", "mk3", 3)])),
        "INVALID_RANGE"
    );
    assert_eq!(
        code(try_apply(&p, vec![move_mask("c1", "mk9", 0)])),
        "NOT_FOUND"
    );
}

#[test]
fn legacy_mask_set_is_unchanged() {
    let p = base();
    let a = golden_apply(
        &p,
        vec![op(json!({ "op": "mask.set", "item": "c1",
                         "mask": { "matte": "a2", "feather": 3.0 } }))],
    );
    let v = json_of(&a.project, "c1");
    assert_eq!(v["mask"], json!({ "matte": "a2", "feather": 3.0 }));
    assert!(v.get("masks").is_none());
    let mut want = json_of(&p, "c1");
    want["mask"] = json!({ "matte": "a2", "feather": 3.0 });
    assert_eq!(
        serde_json::to_string(&v).unwrap(),
        serde_json::to_string(&want).unwrap()
    );
    // A list beside it leaves the slot's bytes as they were.
    let b = apply(&a.project, vec![add("c1", "$k", rect())]).project;
    assert_eq!(
        json_of(&b, "c1")["mask"],
        json!({ "matte": "a2", "feather": 3.0 })
    );
}

#[test]
fn track_mask_on_own_track_is_refused() {
    let p = base();
    assert_eq!(
        code(try_apply(&p, vec![add("c1", "$k", track_src("t1"))])),
        "INVALID_OP"
    );
    // An audio track is no matte, nor a track that is not there.
    assert_eq!(
        code(try_apply(&p, vec![add("c1", "$k", track_src("t2"))])),
        "INVALID_OP"
    );
    assert_eq!(
        code(try_apply(&p, vec![add("c1", "$k", track_src("t9"))])),
        "INVALID_OP"
    );
    // Moving the masked item onto its matte track is the same rule on the final graph.
    let m = apply(&p, vec![add("c1", "$k", track_src("t3"))]).project;
    let mv = op(
        json!({ "op": "item.move", "item": "c1", "track": "t3", "at": secs(10),
                         "mode": "overwrite" }),
    );
    assert_eq!(code(try_apply(&m, vec![mv])), "INVALID_OP");
    // So is updating an entry to its own track.
    let other = apply(&p, vec![add("c1", "$k", matte("a2"))]).project;
    let own = json!({ "kind": "track", "track": "t1", "channel": "alpha" });
    assert_eq!(
        code(try_apply(&other, vec![update("c1", "mk1", own)])),
        "INVALID_OP"
    );
}

#[test]
fn track_mask_cycle_is_refused() {
    let p = base();
    let p = apply(&p, vec![add("c1", "$k", track_src("t3"))]).project;
    let e = try_apply(&p, vec![add("c3", "$k", track_src("t1"))]).unwrap_err();
    assert_eq!(e.code, "MASK_CYCLE");
    let tracks = e.details["tracks"].clone();
    assert_eq!(e.details["timeline"], "tl1");
    assert_eq!(tracks, json!(["t1", "t3", "t1"]));
    // A disabled entry still counts: the graph is structural.
    let mut off = track_src("t1");
    off["enabled"] = json!(false);
    assert_eq!(
        code(try_apply(&p, vec![add("c3", "$k", off)])),
        "MASK_CYCLE"
    );
}

/// A matte asset an entry names is in use: `asset.remove` is `ASSET_IN_USE`, as for the
/// legacy mask; after the drop it goes.
#[test]
fn removing_a_matte_asset_in_use_is_refused() {
    let p = base();
    let p = apply(&p, vec![add("c1", "$k", matte("a2"))]).project;
    let rm = op(json!({ "op": "asset.remove", "id": "a2" }));
    let e = try_apply(&p, vec![rm.clone()]).unwrap_err();
    assert_eq!(e.code, "ASSET_IN_USE");
    assert_eq!(e.details["items"], json!(["c1"]));
    let q = apply(&p, vec![drop_mask("c1", "mk1")]).project;
    assert!(try_apply(&q, vec![rm]).is_ok());
}

/// The undo of a delete (`item.restore`) whose item's track mask closes a loop made since.
#[test]
fn item_restore_closing_a_cycle_is_refused() {
    let p = base();
    let p = apply(&p, vec![add("c3", "$k", track_src("t1"))]).project;
    let gone = apply(&p, vec![delete("c3")]);
    let p = apply(&gone.project, vec![add("c1", "$k", track_src("t3"))]);
    let restore = gone.inverse.clone();
    let e = apply_internal(&p.project, &tx(restore), &mut MemIds::after(&p.project)).unwrap_err();
    assert_eq!(e.code, "MASK_CYCLE");
    assert_eq!(e.details["tracks"], json!(["t1", "t3", "t1"]));
}

/// A move across tracks whose item's track mask closes a loop through another item's mask.
#[test]
fn item_move_closing_a_cycle_through_another_mask_is_refused() {
    let p = base();
    let p = apply(
        &p,
        vec![op(
            json!({ "op": "track.add", "id": "$w", "timeline": "tl1", "kind": "video" }),
        )],
    )
    .project;
    let p = apply(
        &p,
        vec![insert("$d", "t4", secs(0), "a1", secs(0), secs(4))],
    )
    .project;
    assert_eq!(item(&p, "c4").id, "c4");
    let p = apply(
        &p,
        vec![
            add("c1", "$k", track_src("t3")),
            add("c4", "$k2", track_src("t1")),
        ],
    )
    .project;
    let mv = op(
        json!({ "op": "item.move", "item": "c4", "track": "t3", "at": secs(10),
                        "mode": "overwrite" }),
    );
    let e = try_apply(&p, vec![mv]).unwrap_err();
    assert_eq!(e.code, "MASK_CYCLE");
    assert_eq!(e.details["tracks"], json!(["t1", "t3", "t1"]));
}

#[test]
fn removing_a_matte_track_in_use_is_refused() {
    let p = base();
    let p = apply(&p, vec![add("c1", "$k", track_src("t3"))]).project;
    let rm = op(json!({ "op": "track.remove", "track": "t3", "withItems": true }));
    let e = try_apply(&p, vec![rm.clone()]).unwrap_err();
    assert_eq!(e.code, "MASK_SOURCE_IN_USE");
    assert_eq!(
        (
            e.details["item"].clone(),
            e.details["mask"].clone(),
            e.details["track"].clone()
        ),
        (json!("c1"), json!("mk1"), json!("t3"))
    );
    // Structural: an internal apply is refused too; after the drop the removal goes.
    assert!(apply_internal(&p, &tx(vec![rm.clone()]), &mut MemIds::after(&p)).is_err());
    let q = apply(&p, vec![drop_mask("c1", "mk1")]).project;
    golden_apply(&q, vec![rm]);
}

#[test]
fn split_copies_masks_and_shifts_their_keyframes() {
    let p = base();
    let p = apply(
        &p,
        vec![
            add("c1", "$k", rect()),
            key("c1", "masks.$k.radius", 1, json!(0.0)),
            key("c1", "masks.$k.radius", 3, json!(0.5)),
        ],
    )
    .project;
    let a = golden_apply(
        &p,
        vec![op(
            json!({ "op": "item.split", "item": "c1", "offset": secs(2), "id": "$r" }),
        )],
    );
    let right = a.project.timelines[0].tracks[0].items[1].id.clone();
    assert_eq!(ids(&a.project, &right), ["mk1"]);
    assert_eq!(masks(&a.project, &right), masks(&a.project, "c1"));
    let k = &json_of(&a.project, &right)["keyframes"]["masks.mk1.radius"];
    let at: Vec<Value> = k
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["at"].clone())
        .collect();
    assert!(at.contains(&json!(secs(1))), "{k}");
}

#[test]
fn param_set_on_a_mask_path() {
    let p = base();
    let p = apply(
        &p,
        vec![add("c1", "$a", rect()), add("c1", "$b", matte("a2"))],
    )
    .project;
    let a = golden_apply(
        &p,
        vec![
            set("c1", "masks.mk1.feather", json!(7.5)),
            set("c1", "masks.mk1.center", json!([0.4, 0.6])),
            set("c1", "masks.mk2.mode", json!("subtract")),
            set("c1", "masks.mk2.enabled", json!(false)),
            set("c1", "masks.mk2.invert", json!(true)),
        ],
    );
    let m = masks(&a.project, "c1");
    assert_eq!(m[0]["feather"], json!(7.5));
    assert_eq!(m[0]["source"]["center"], json!([0.4, 0.6]));
    assert_eq!(
        (
            m[1]["mode"].clone(),
            m[1]["enabled"].clone(),
            m[1]["invert"].clone()
        ),
        (json!("subtract"), json!(false), json!(true))
    );
    let bad = try_apply(&p, vec![set("c1", "masks.mk1.feather", json!(-1.0))]);
    assert_eq!(code(bad), "INVALID_RANGE");
    // A matte has no shape params; an entry that is not there has none.
    let c = try_apply(&p, vec![set("c1", "masks.mk2.center", json!([0.5, 0.5]))]);
    assert_eq!(code(c), "PARAM_UNKNOWN");
    let c = try_apply(&p, vec![set("c1", "masks.mk9.feather", json!(1.0))]);
    assert_eq!(code(c), "PARAM_UNKNOWN");
}

#[test]
fn update_to_another_kind_drops_shape_keys_and_undo_restores_them() {
    let p = base();
    let p = apply(
        &p,
        vec![
            add("c1", "$k", rect()),
            key("c1", "masks.$k.center", 1, json!([0.1, 0.2])),
            key("c1", "masks.$k.rotation", 1, json!(45.0)),
            key("c1", "masks.$k.choke", 1, json!(3.0)),
        ],
    )
    .project;
    let a = golden_apply(
        &p,
        vec![update(
            "c1",
            "mk1",
            json!({ "kind": "matte", "matte": "a2" }),
        )],
    );
    assert_eq!(keys(&a.project, "c1"), ["masks.mk1.choke"]);
    assert_eq!(
        masks(&a.project, "c1")[0]["source"],
        json!({ "kind": "matte", "matte": "a2" })
    );
    assert_eq!(masks(&a.project, "c1")[0]["mode"], json!("add"));
}

#[test]
fn mask_on_an_audio_item_is_refused() {
    let p = base();
    let p = apply(
        &p,
        vec![insert("$s", "t2", secs(0), "a1", secs(0), secs(2))],
    )
    .project;
    let audio = p.timelines[0].tracks[1].items[0].id.clone();
    assert_eq!(
        code(try_apply(&p, vec![add(&audio, "$k", rect())])),
        "INVALID_OP"
    );
}

#[test]
fn track_restore_that_closes_a_cycle_is_refused() {
    let p = base();
    // Timeline tl2 with video tracks t4, t5, a clip on each, the one on t4 masked by t5.
    let p = apply(
        &p,
        vec![op(
            json!({ "op": "timeline.add", "id": "$tl", "name": "Two", "rate": "30",
                         "resolution": { "width": 1920, "height": 1080 } }),
        )],
    )
    .project;
    let tl2 = p.timelines[1].id.clone();
    let p = apply(
        &p,
        vec![
            op(json!({ "op": "track.add", "id": "$x", "timeline": tl2, "kind": "video" })),
            op(json!({ "op": "track.add", "id": "$y", "timeline": tl2, "kind": "video" })),
        ],
    )
    .project;
    let (x, y) = (
        p.timelines[1].tracks[0].id.clone(),
        p.timelines[1].tracks[1].id.clone(),
    );
    let p = apply(
        &p,
        vec![
            insert("$p", &x, secs(0), "a1", secs(0), secs(2)),
            insert("$q", &y, secs(0), "a1", secs(0), secs(2)),
        ],
    )
    .project;
    let (px, qy) = (
        p.timelines[1].tracks[0].items[0].id.clone(),
        p.timelines[1].tracks[1].items[0].id.clone(),
    );
    // A track mask of another timeline's track is refused.
    assert_eq!(
        code(try_apply(&p, vec![add(&px, "$k", track_src("t3"))])),
        "INVALID_OP"
    );
    let p = apply(&p, vec![add(&px, "$k", track_src(&y))]).project;
    // Remove the timeline, then tamper its restore so the clip on y is masked by x: a cycle.
    let gone = apply(
        &p,
        vec![op(json!({ "op": "timeline.remove", "timeline": tl2 }))],
    );
    let mut restore = serde_json::to_value(&gone.inverse[0]).unwrap();
    let back = |r: &Value| {
        apply_internal(
            &gone.project,
            &tx(vec![op(r.clone())]),
            &mut MemIds::after(&gone.project),
        )
    };
    assert!(back(&restore).is_ok(), "the untampered restore applies");
    let tracks = restore["timeline"]["tracks"].as_array_mut().unwrap();
    let ty = tracks.iter_mut().find(|t| t["id"] == json!(y)).unwrap();
    ty["items"][0]["masks"] = json!([{ "id": "mk99",
        "source": { "kind": "track", "track": x, "channel": "alpha" } }]);
    assert_eq!(ty["items"][0]["id"], json!(qy));
    assert_eq!(code(back(&restore)), "MASK_CYCLE");
    // A track restore whose item masks by the restored track itself is the own-track rule.
    let q = apply(&p, vec![drop_mask(&px, "mk1")]).project;
    let q = apply(&q, vec![add(&qy, "$k", track_src(&x))]).project;
    let gone = apply(
        &q,
        vec![op(
            json!({ "op": "track.remove", "track": y, "withItems": true }),
        )],
    );
    let mut restore = serde_json::to_value(&gone.inverse[0]).unwrap();
    restore["track"]["items"][0]["masks"][0]["source"]["track"] = json!(y);
    let r = apply_internal(
        &gone.project,
        &tx(vec![op(restore)]),
        &mut MemIds::after(&gone.project),
    );
    assert_eq!(code(r), "INVALID_OP");
}

#[test]
fn unknown_source_kind_is_kept_verbatim() {
    let p = base();
    let later = json!({ "kind": "bezier", "points": [[0, 0], [1, 1]], "closed": true });
    let entry = json!({ "source": later });
    // A client may not add a kind this build does not know ...
    assert_eq!(
        code(try_apply(&p, vec![add("c1", "$k", entry.clone())])),
        "INVALID_OP"
    );
    // ... but a record or an undo that carries one applies, and keeps its bytes.
    let a = apply_internal(
        &p,
        &tx(vec![add("c1", "mk1", entry)]),
        &mut MemIds::after(&p),
    )
    .unwrap();
    assert_eq!(
        masks(&a.project, "c1"),
        json!([{ "id": "mk1", "source": later }])
    );
    let item: Item = serde_json::from_value(json_of(&a.project, "c1")).unwrap();
    assert_eq!(
        serde_json::to_value(&item).unwrap()["masks"][0]["source"],
        later
    );
    // Its common params still set; it is dropped like any entry.
    let b = golden_apply(&a.project, vec![set("c1", "masks.mk1.feather", json!(1.0))]);
    golden_apply(&b.project, vec![drop_mask("c1", "mk1")]);
}

fn rebase_ops(base: &Project, theirs: Vec<Op>, ours: Vec<Op>) -> Result<Project, CoreError> {
    let mut t = tx(theirs);
    t.tx_id = "tx-a".into();
    let t = fin_core::canonicalize(base, &t).unwrap();
    let a = fin_core::apply_tx(base, &t, &mut MemIds::after(base)).unwrap();
    let c = fin_core::CommittedTx {
        min_schema_version: None,
        rev: 1,
        tx: t,
        diff: a.diff,
        bindings: a.bindings,
        link: None,
    };
    let head = a.project;
    let mut t = tx(ours);
    t.tx_id = "tx-b".into();
    fin_core::rebase_tx(base, &head, &t, &[c], &mut MemIds::after(&head)).map(|r| r.applied.project)
}

fn reason<T: std::fmt::Debug>(r: Result<T, CoreError>) -> String {
    let e = r.unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    e.details["reason"].as_str().unwrap().to_string()
}

/// Concurrent `mask.add`s on one item conflict on its mask order; on two items they merge. A
/// matte track's removal meets a concurrent track mask reading it.
#[test]
fn concurrent_mask_adds_conflict_on_one_item_and_merge_on_two() {
    let p = base();
    let e = rebase_ops(
        &p,
        vec![add("c1", "$a", rect())],
        vec![add("c1", "$b", matte("a2"))],
    );
    assert_eq!(reason(e), "SAME_PARAM");
    let got = rebase_ops(
        &p,
        vec![add("c1", "$a", rect())],
        vec![add("c2", "$b", matte("a2"))],
    )
    .unwrap();
    assert_eq!((ids(&got, "c1").len(), ids(&got, "c2").len()), (1, 1));
    // A param of one entry and a concurrent drop of it: the re-run fails on the gone entry.
    let one = apply(&p, vec![add("c1", "$a", rect())]).project;
    let e = rebase_ops(
        &one,
        vec![drop_mask("c1", "mk1")],
        vec![set("c1", "masks.mk1.feather", json!(4.0))],
    );
    assert!(e.is_err());
    // Their track removal, our track mask reading it.
    let rm = op(json!({ "op": "track.remove", "track": "t3", "withItems": true }));
    let e = rebase_ops(&p, vec![rm], vec![add("c1", "$k", track_src("t3"))]);
    assert_eq!(reason(e), "REMOVED");
}
