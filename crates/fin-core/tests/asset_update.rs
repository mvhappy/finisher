//! `asset.update` (plan 7G Task 9, OD3, Decision 11): an asset's file replaced in place under
//! the same id: a new `path`, `fingerprint` and probe fields, with the previous ones as the
//! inverse. Refused as `ASSET_UPDATE_INVALID` for a kind change, a media file too short for the
//! source ranges in use, a template missing a slot in use, or the same content.

mod common;

use std::collections::BTreeMap;

use common::memlog::MemLog;
use common::stale::{conflict_reason, rebase_over};
use common::*;
use fin_core::rebase::{Touch, footprint, split_diff};
use fin_core::{
    ApplyMode, AssetAdd, AssetKind, AssetReprobe, AssetUpdate, AudioInfo, CoreError, Curve, Edge,
    FontFace, FontFile, FontFormat, FontPin, FontPinOp, FontSource, FontUnpin, ImageInfo,
    InsertMode, ItemBody, ItemInsert, KeyframeSet, LottieInfo, MemIds, Op, ParamValue, Project,
    Rational, Resolution, SCHEMA_VERSION, SlotSpec, TimelineAdd, TrackAdd, TrackKind,
    TransitionKind, TransitionSet, VideoInfo, apply_tx_mode, canonicalize, check_op_fields,
    font_key, normalize, upcast_record, upcast_snapshot,
};
use serde_json::{Value, json};

/// The schema version before `asset.update` (plan 6D Task 4's layers bump).
const PREVIOUS: u32 = 7;

fn video(width: u32) -> VideoInfo {
    VideoInfo::coded(width, width * 9 / 16, secs(25))
}

fn mono() -> AudioInfo {
    AudioInfo {
        sample_rate: 44_100,
        channels: 1,
    }
}

/// A media file of `duration` seconds at `path` (fingerprint `fp-<path>`), 1280 px at 25 fps,
/// mono.
fn media_update(asset: &str, path: &str, duration: Rational) -> AssetUpdate {
    AssetUpdate {
        id: asset.into(),
        kind: AssetKind::Media,
        path: path.into(),
        fingerprint: format!("fp-{path}"),
        duration: Some(duration),
        video: Some(video(1280)),
        audio: Some(mono()),
        image: None,
        lottie: None,
        font: None,
        lut: None,
    }
}

fn code_reason(e: &CoreError) -> (&str, &str) {
    (e.code.as_str(), e.details["reason"].as_str().unwrap_or(""))
}

/// `a1` (100 s) shown by a 4 s clip on `t1`.
fn base() -> Project {
    with_clips(&[4])
}

#[test]
fn update_replaces_fields_keeps_id() {
    let p = base();
    let op: Op = media_update("a1", "/media/v2.mov", secs(60)).into();
    let a = golden_apply(&p, vec![op.clone()]);
    let asset = &a.project.assets["a1"];
    assert_eq!(asset.id, "a1");
    assert_eq!(asset.kind, AssetKind::Media);
    assert_eq!(asset.path, "/media/v2.mov");
    assert_eq!(asset.fingerprint, "fp-/media/v2.mov");
    assert_eq!(asset.duration, Some(secs(60)));
    assert_eq!(asset.video, Some(video(1280)));
    assert_eq!(asset.audio, Some(mono()));
    assert_eq!(a.project.assets.len(), 1, "no new asset");
    // The clip still shows the same asset id.
    let c = &a.project.timelines[0].tracks[0].items[0];
    assert_eq!(c.asset(), Some("a1"));
    // Every field the kind carries is recorded as a parameter of the asset.
    let paths: Vec<_> = a
        .diff
        .changes
        .iter()
        .map(|c| (c.id.as_str(), c.path.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(
        paths,
        [
            ("a1", "path"),
            ("a1", "fingerprint"),
            ("a1", "duration"),
            ("a1", "video"),
            ("a1", "audio")
        ]
    );
    // A `$` binding of an asset added in the same tx resolves.
    let q = apply(
        &project(),
        vec![
            av_asset("$a", secs(10)),
            media_update("$a", "/media/x.mov", secs(20)).into(),
        ],
    );
    assert_eq!(q.project.assets["a1"].path, "/media/x.mov");
}

#[test]
fn update_inverse_restores() {
    let p = base();
    let before = p.assets["a1"].clone();
    // The new file drops the audio stream: the inverse puts it back with every other field.
    let mut u = media_update("a1", "/media/v2.mov", secs(60));
    u.audio = None;
    let a = golden_apply(&p, vec![u.into()]);
    assert_eq!(a.project.assets["a1"].audio, None);
    assert_eq!(
        a.inverse,
        [Op::from(AssetUpdate {
            id: "a1".into(),
            kind: AssetKind::Media,
            path: before.path.clone(),
            fingerprint: before.fingerprint.clone(),
            duration: before.duration,
            video: before.video.clone(),
            audio: before.audio.clone(),
            image: None,
            lottie: None,
            font: None,
            lut: None,
        })]
    );
    assert_eq!(undo(&a).assets["a1"], before);
    // The inverse replays as history does.
    let back = apply_tx_mode(
        &a.project,
        &tx(a.inverse.clone()),
        &mut MemIds::after(&a.project),
        ApplyMode::Replay,
    )
    .unwrap();
    assert_eq!(back.project, p);
    // Undo through the history planner restores the old file too.
    let mut log = MemLog::new(p.clone());
    log.commit(
        "main",
        "u1",
        "alice",
        vec![media_update("a1", "/media/v2.mov", secs(60)).into()],
    );
    assert_eq!(log.state("main").assets["a1"].path, "/media/v2.mov");
    log.undo("main", "alice", "z1").unwrap();
    assert_eq!(log.state("main").assets["a1"], before);
}

/// `asset.remove`'s inverse rebuilds the asset as it is when removed (the updated fields), not
/// as its `asset.add` first made it.
#[test]
fn remove_after_update_then_undo_restores_updated() {
    let mut log = MemLog::new(apply(&project(), vec![av_asset("$a", secs(100))]).project);
    log.commit(
        "main",
        "u1",
        "alice",
        vec![media_update("a1", "/media/v2.mov", secs(60)).into()],
    );
    let updated = log.state("main").assets["a1"].clone();
    log.commit(
        "main",
        "r1",
        "alice",
        vec![Op::AssetRemove { id: "a1".into() }],
    );
    assert!(log.state("main").assets.is_empty());
    log.undo("main", "alice", "z1").unwrap();
    assert_eq!(log.state("main").assets["a1"], updated);
    assert_eq!(updated.path, "/media/v2.mov");
    assert_eq!(updated.duration, Some(secs(60)));
}

#[test]
fn update_kind_change_refused() {
    let p = base();
    // Probe fields of another kind (an image's).
    let image = AssetUpdate {
        duration: None,
        video: None,
        audio: None,
        image: Some(ImageInfo {
            width: 640,
            height: 480,
        }),
        ..media_update("a1", "/media/still.png", secs(1))
    };
    let e = try_apply(&p, vec![image.into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "kindChanged"));
    assert_eq!(e.details["asset"], "a1");
    assert_eq!(e.details["kind"], "media");
    // The same fields under another declared kind (media → matte).
    let matte = AssetUpdate {
        kind: AssetKind::Matte,
        audio: None,
        ..media_update("a1", "/media/matte.mov", secs(10))
    };
    let e = try_apply(&p, vec![matte.into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "kindChanged"));
    assert_eq!(e.details["to"], "matte");
    // The asset's own kind, declared, is no change.
    try_apply(
        &p,
        vec![media_update("a1", "/media/v2.mov", secs(10)).into()],
    )
    .unwrap();
    // An image replaced by an SVG (the same probe fields, another kind) is a kind change too.
    let still = AssetAdd {
        kind: AssetKind::Image,
        duration: None,
        video: None,
        image: Some(ImageInfo {
            width: 640,
            height: 480,
        }),
        ..AssetAdd::media("$i", "/m/logo.png", secs(1), None, None, "fp-png")
    };
    let pic = apply(&project(), vec![still.into()]).project;
    let svg = AssetUpdate {
        id: "a1".into(),
        kind: AssetKind::Svg,
        path: "/m/logo.svg".into(),
        fingerprint: "fp-svg".into(),
        duration: None,
        video: None,
        audio: None,
        image: Some(ImageInfo {
            width: 640,
            height: 480,
        }),
        lottie: None,
        font: None,
        lut: None,
    };
    let e = try_apply(&pic, vec![svg.clone().into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "kindChanged"));
    assert_eq!(
        (&e.details["kind"], &e.details["to"]),
        (&json!("image"), &json!("svg"))
    );
    let png = AssetUpdate {
        kind: AssetKind::Image,
        path: "/m/logo-v2.png".into(),
        ..svg
    };
    try_apply(&pic, vec![png.into()]).unwrap();
    // Unknown asset.
    let e = try_apply(&p, vec![media_update("a9", "/x.mov", secs(10)).into()]).unwrap_err();
    assert_eq!(e.code, "NOT_FOUND");
    // A field the kind needs but the update lacks is the shape error, not a kind change.
    let e = try_apply(
        &p,
        vec![
            AssetUpdate {
                duration: None,
                ..media_update("a1", "/media/v2.mov", secs(10))
            }
            .into(),
        ],
    )
    .unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
}

/// An item using 0–12 s of a 10 s replacement: `tooShort {needed: 12, got: 10}`, compared with
/// the replacement's duration, never the asset's current one (100 s).
#[test]
fn update_too_short_refused() {
    let p = with_sourced(&[(4, 0), (8, 4)]);
    // c2 shows [4, 12) of a1.
    let e = try_apply(
        &p,
        vec![media_update("a1", "/media/v2.mov", secs(10)).into()],
    )
    .unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "tooShort"));
    assert_eq!(e.details["needed"], json!(secs(12)));
    assert_eq!(e.details["got"], json!(secs(10)));
    assert_eq!(e.details["asset"], "a1");
    assert!(e.fix.is_some());
    // Exactly long enough is accepted.
    try_apply(
        &p,
        vec![media_update("a1", "/media/v2.mov", secs(12)).into()],
    )
    .unwrap();
    // Speed counts: a 4 s clip at 2× from 0 needs 8 s.
    let fast: Op = ItemInsert {
        id: "$f".into(),
        track: "t1".into(),
        at: secs(0),
        duration: secs(4),
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: "$a".into(),
            source_in: Rational::zero(),
            speed: secs(2),
        },
    }
    .into();
    let sped = apply(&project(), vec![av_asset("$a", secs(100)), fast]).project;
    let e = try_apply(&sped, vec![media_update("a1", "/m.mov", r("15/2")).into()]).unwrap_err();
    assert_eq!(e.details["needed"], json!(secs(8)));
    try_apply(&sped, vec![media_update("a1", "/m.mov", secs(8)).into()]).unwrap();
    // Every clip of the asset counts, wherever it lies: one on the audio track reaching 55 s.
    let wide = apply(
        &base(),
        vec![insert("$x", "t2", secs(0), "a1", secs(50), secs(5))],
    )
    .project;
    let e = try_apply(&wide, vec![media_update("a1", "/m.mov", secs(54)).into()]).unwrap_err();
    assert_eq!(e.details["needed"], json!(secs(55)));
    // Every timeline counts: a clip on a second timeline reaching 30 s, with c1 [0, 4) on the
    // first; `items` names only the clips past the new end.
    let two = apply(
        &base(),
        vec![
            TimelineAdd {
                id: "$tl".into(),
                name: "B-roll".into(),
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
            insert("$b", "$tk", secs(0), "a1", secs(20), secs(10)),
        ],
    )
    .project;
    let b = two.timelines[1].tracks[0].items[0].id.clone();
    let e = try_apply(&two, vec![media_update("a1", "/m.mov", secs(25)).into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "tooShort"));
    assert_eq!(e.details["needed"], json!(secs(30)));
    assert_eq!(e.details["items"], json!([b]));
    try_apply(&two, vec![media_update("a1", "/m.mov", secs(30)).into()]).unwrap();
}

/// A centred transition reads `duration / 2 × speed` past the outgoing clip's end
/// (`TRANSITION_NO_HANDLES`): c1 shows [10, 14) of `a1` and a 2 s dissolve to c2 reads 1 s
/// more, so a 14 s file is too short; the incoming side reads before its `sourceIn`, which
/// the file's length does not change.
#[test]
fn update_too_short_counts_transition_handles() {
    let p = with_sourced(&[(4, 10), (4, 20)]);
    let dissolve: Op = TransitionSet {
        id: "$x".into(),
        track: "t1".into(),
        between: ["c1".into(), "c2".into()],
        kind: TransitionKind::Dissolve,
        duration: secs(2),
        curve: Curve::Linear,
    }
    .into();
    let p = apply(&p, vec![dissolve]).project;
    // c2 shows [20, 24) and reads [19, 20) before it: 24 s is what it needs.
    let e = try_apply(&p, vec![media_update("a1", "/m.mov", secs(14)).into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "tooShort"));
    assert_eq!(e.details["items"], json!(["c1", "c2"]));
    // Without c2's range in the way (it starts at 0 of the file), c1's handle alone decides.
    let p = apply(
        &with_sourced(&[(4, 10), (4, 1)]),
        vec![
            TransitionSet {
                id: "$x".into(),
                track: "t1".into(),
                between: ["c1".into(), "c2".into()],
                kind: TransitionKind::Dissolve,
                duration: secs(2),
                curve: Curve::Linear,
            }
            .into(),
        ],
    )
    .project;
    let e = try_apply(&p, vec![media_update("a1", "/m.mov", secs(14)).into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "tooShort"));
    assert_eq!(
        (&e.details["needed"], &e.details["items"]),
        (&json!(secs(15)), &json!(["c1"]))
    );
    let x = p.timelines[0].tracks[0].transitions[0].id.clone();
    assert_eq!(e.details["transitions"], json!([x]));
    let fix = e.fix.clone().unwrap();
    assert!(fix.contains("transition") && fix.contains(&x), "{fix}");
    try_apply(&p, vec![media_update("a1", "/m.mov", secs(15)).into()]).unwrap();
    // A clip past the end with no transition: `transitions` is empty, the fix names none.
    let e = try_apply(
        &with_sourced(&[(4, 10)]),
        vec![media_update("a1", "/m.mov", secs(13)).into()],
    )
    .unwrap_err();
    assert_eq!(e.details["transitions"], json!([]));
    assert!(!e.fix.unwrap().contains("transition"));

    // Speed scales the handle: c1 reads [0, 8) at 2×, and a 2 s dissolve reads 1 s × 2 more.
    let fast: Op = ItemInsert {
        id: "$f".into(),
        track: "t1".into(),
        at: secs(0),
        duration: secs(4),
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: "$a".into(),
            source_in: Rational::zero(),
            speed: secs(2),
        },
    }
    .into();
    let sped = apply(
        &project(),
        vec![
            av_asset("$a", secs(100)),
            fast,
            insert("$g", "t1", secs(4), "$a", secs(1), secs(4)),
            TransitionSet {
                id: "$x".into(),
                track: "t1".into(),
                between: ["$f".into(), "$g".into()],
                kind: TransitionKind::Dissolve,
                duration: secs(2),
                curve: Curve::Linear,
            }
            .into(),
        ],
    )
    .project;
    let e = try_apply(&sped, vec![media_update("a1", "/m.mov", secs(9)).into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "tooShort"));
    assert_eq!(
        (&e.details["needed"], &e.details["items"]),
        (&json!(secs(10)), &json!(["c1"]))
    );
    try_apply(&sped, vec![media_update("a1", "/m.mov", secs(10)).into()]).unwrap();
}

/// Undoing an older update whose file is shorter than what the clips now use: the fix names
/// the clips to shorten, not a file to pick (the inverse restores a file that exists already).
#[test]
fn undo_too_short_names_items() {
    let mut log = MemLog::new(base());
    log.commit(
        "main",
        "u1",
        "alice",
        vec![media_update("a1", "/media/v2.mov", secs(200)).into()],
    );
    // Bob grows c1 to [0, 150): past the old file's 100 s.
    log.commit("main", "g1", "bob", vec![trim("c1", Edge::End, secs(146))]);
    let e = log.undo("main", "alice", "z1").unwrap_err();
    assert_eq!(conflict_reason(&e), "ASSET_UPDATE_INVALID", "{e:?}");
    let inner = &e.details["conflicts"][0]["details"];
    assert_eq!(
        (&inner["reason"], &inner["items"]),
        (&json!("tooShort"), &json!(["c1"]))
    );
    let fix = e.fix.clone().unwrap_or_default();
    assert!(!fix.contains("use a file"), "{fix}");
    assert!(fix.contains("c1") && fix.contains("100"), "{fix}");
    // A client update gets the file-length advice.
    let head = log.state("main");
    let e = try_apply(
        &head,
        vec![media_update("a1", "/media/v3.mov", secs(120)).into()],
    )
    .unwrap_err();
    assert!(e.fix.unwrap().contains("at least 150s"));
}

fn template(slots: &[&str]) -> LottieInfo {
    LottieInfo {
        width: 1080,
        height: 1920,
        rate: secs(30),
        duration: secs(4),
        slots: slots
            .iter()
            .map(|s| SlotSpec {
                id: (*s).into(),
                kind: "color".into(),
            })
            .collect(),
        fonts: Vec::new(),
    }
}

fn lottie_update(slots: &[&str], fp: &str) -> AssetUpdate {
    AssetUpdate {
        id: "a1".into(),
        kind: AssetKind::LottieTemplate,
        path: format!("/m/{fp}.lottie"),
        fingerprint: fp.into(),
        duration: Some(secs(4)),
        video: None,
        audio: None,
        image: None,
        lottie: Some(template(slots)),
        font: None,
        lut: None,
    }
}

/// A template `a1` with slots `tint` and `title`, shown by graphic `g1` that sets `tint` and
/// keys `slots.title`.
fn graphic_project() -> Project {
    let mut a = AssetAdd::media("$lot", "/m/brand.lottie", secs(4), None, None, "fp0");
    a.kind = AssetKind::LottieTemplate;
    a.lottie = Some(template(&["tint", "title", "spare"]));
    let mut slots = BTreeMap::new();
    slots.insert("tint".to_string(), ParamValue::Text("#00ff00".into()));
    let ops: Vec<Op> = vec![
        a.into(),
        ItemInsert {
            id: "$g".into(),
            track: "t1".into(),
            at: secs(0),
            duration: secs(4),
            mode: InsertMode::Ripple,
            body: ItemBody::Graphic {
                asset: "$lot".into(),
                slots,
                source_in: Rational::zero(),
            },
        }
        .into(),
        KeyframeSet::timed(
            "$g",
            "slots.title",
            secs(0),
            ParamValue::Text("#ff0000".into()),
            fin_core::Interp::Linear,
        )
        .into(),
    ];
    apply(&project(), ops).project
}

#[test]
fn update_lottie_slots_missing() {
    let p = graphic_project();
    let e = try_apply(&p, vec![lottie_update(&["tint"], "fp1").into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "slotsMissing"));
    assert_eq!(e.details["slots"], json!(["title"]));
    let e = try_apply(&p, vec![lottie_update(&["other"], "fp1").into()]).unwrap_err();
    assert_eq!(e.details["slots"], json!(["tint", "title"]));
    assert_eq!(
        e.details["bySlot"],
        json!({ "tint": "missing", "title": "missing" })
    );
    // A slot no item sets may go.
    let a = golden_apply(&p, vec![lottie_update(&["title", "tint"], "fp1").into()]);
    assert_eq!(
        a.project.assets["a1"].lottie,
        Some(template(&["title", "tint"]))
    );
}

/// A slot in use that keeps its id but changes kind (`color` → `text`) is refused as a missing
/// one, the detail naming the kinds; a slot no item sets may change kind.
#[test]
fn update_lottie_slot_kind_changed() {
    let p = graphic_project();
    let retyped = |kinds: &[(&str, &str)]| {
        let mut u = lottie_update(&[], "fp1");
        u.lottie = Some(LottieInfo {
            slots: kinds
                .iter()
                .map(|(id, kind)| SlotSpec {
                    id: (*id).into(),
                    kind: (*kind).into(),
                })
                .collect(),
            ..template(&[])
        });
        Op::from(u)
    };
    let e = try_apply(&p, vec![retyped(&[("tint", "text"), ("title", "color")])]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "slotsMissing"));
    assert_eq!(e.details["slots"], json!(["tint"]));
    assert_eq!(
        e.details["bySlot"],
        json!({ "tint": { "expected": "color", "got": "text" } })
    );
    // A keyed slot counts too, and a missing one is listed with it.
    let e = try_apply(&p, vec![retyped(&[("tint", "color"), ("title", "text")])]).unwrap_err();
    assert_eq!(e.details["slots"], json!(["title"]));
    let e = try_apply(&p, vec![retyped(&[("tint", "text")])]).unwrap_err();
    assert_eq!(e.details["slots"], json!(["tint", "title"]));
    assert_eq!(
        e.details["bySlot"],
        json!({ "tint": { "expected": "color", "got": "text" }, "title": "missing" })
    );
    // `spare` is set by no item: its kind may change.
    let ok = retyped(&[("tint", "color"), ("title", "color"), ("spare", "text")]);
    golden_apply(&p, vec![ok]);
}

#[test]
fn update_same_content_refused() {
    let p = base();
    // `with_clips`' asset has fingerprint `fp`; another path with the same bytes is the same
    // content.
    let mut u = media_update("a1", "/media/copy.mov", secs(100));
    u.fingerprint = "fp".into();
    let e = try_apply(&p, vec![u.into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "sameContent"));
    assert_eq!(e.details["fingerprint"], "fp");
}

fn decoded_check(input: &Value) -> Result<(), CoreError> {
    let op: Op = serde_json::from_value(input.clone()).unwrap();
    check_op_fields(0, input, &serde_json::to_value(&op).unwrap())
}

/// CORE-2's strict decoding: a key `asset.update` does not read is `INVALID_OP` naming it.
#[test]
fn update_unknown_field_refused() {
    let good = json!({ "op": "asset.update", "id": "a1", "kind": "media", "path": "/m/v2.mov",
                       "fingerprint": "fp2", "duration": "10",
                       "video": { "width": 1280, "height": 720, "rate": "25" } });
    decoded_check(&good).unwrap();
    let mut typo = good.clone();
    typo["vidoe"] = json!({ "width": 1280, "height": 720, "rate": "25" });
    let e = decoded_check(&typo).unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
    assert!(e.to_string().contains("vidoe") || e.details.to_string().contains("vidoe"));
    let mut nested = good.clone();
    nested["video"]["widht"] = json!(1);
    assert_eq!(decoded_check(&nested).unwrap_err().code, "INVALID_OP");
    // `bin` belongs to `asset.add` and `asset.move`, not here.
    let mut bin = good.clone();
    bin["bin"] = json!("b1");
    assert_eq!(decoded_check(&bin).unwrap_err().code, "INVALID_OP");
    // `kind` is required, as in `asset.add`.
    let mut kindless = good;
    kindless.as_object_mut().unwrap().remove("kind");
    assert!(serde_json::from_value::<Op>(kindless).is_err());
}

/// The footprint is the asset's file parameters; a concurrent trim of an item using the asset
/// meets the update at the head (CORE-1: the re-run is judged where it lands).
#[test]
fn update_rebase_footprint() {
    let p = base();
    let op: Op = media_update("a1", "/media/v2.mov", secs(10)).into();
    let a = apply(&p, vec![op.clone()]);
    let f = footprint(
        &op,
        &split_diff(std::slice::from_ref(&op), &a.diff).unwrap()[0],
    );
    let touched: Vec<_> = f
        .touches
        .iter()
        .map(|(id, t)| (id.as_str(), t.clone()))
        .collect();
    for param in ["path", "fingerprint", "duration", "video", "audio"] {
        assert!(
            touched.contains(&("a1", Touch::Param(param.into()))),
            "{param}: {touched:?}"
        );
    }
    assert!(f.tracks.is_empty() && f.removes.is_empty() && f.creates.is_empty());

    // Their trim grows c1 to [0, 12): our 10 s file no longer covers it.
    let grow = trim("c1", Edge::End, secs(8));
    let e = rebase_over(&p, vec![grow.clone()], vec![op.clone()]).unwrap_err();
    assert_eq!(conflict_reason(&e), "ASSET_UPDATE_INVALID", "{e:?}");
    let inner = &e.details["conflicts"][0]["details"];
    assert_eq!(
        (&inner["reason"], &inner["needed"]),
        (&json!("tooShort"), &json!(secs(12)))
    );
    // Our trim to 12 s after their 10 s file: the source runs past the new end.
    let e = rebase_over(&p, vec![op.clone()], vec![grow]).unwrap_err();
    assert_eq!(conflict_reason(&e), "INVALID_RANGE", "{e:?}");
    // A trim that stays within the new file merges both ways.
    let shrink = trim("c1", Edge::End, secs(-1));
    let r = rebase_over(&p, vec![shrink.clone()], vec![op.clone()]).unwrap();
    assert_eq!(r.applied.project.assets["a1"].duration, Some(secs(10)));
    rebase_over(&p, vec![op.clone()], vec![shrink]).unwrap();
    // The same asset's file changed by both: SAME_PARAM; removed by them: REMOVED.
    let other: Op = media_update("a1", "/media/v3.mov", secs(20)).into();
    let e = rebase_over(&p, vec![other], vec![op.clone()]).unwrap_err();
    assert_eq!(conflict_reason(&e), "SAME_PARAM");
    let reprobe: Op = AssetReprobe {
        asset: "a1".into(),
        video: Some(video(640)),
        audio: None,
    }
    .into();
    let e = rebase_over(&p, vec![reprobe], vec![op.clone()]).unwrap_err();
    assert_eq!(conflict_reason(&e), "SAME_PARAM");
    let bare = apply(&project(), vec![av_asset("$a", secs(100))]).project;
    let e = rebase_over(&bare, vec![Op::AssetRemove { id: "a1".into() }], vec![op]).unwrap_err();
    assert_eq!(conflict_reason(&e), "REMOVED");
}

fn font_file(sha: char, family: &str) -> FontFile {
    FontFile {
        sha256: sha.to_string().repeat(64),
        size: 1234,
        format: FontFormat::Ttf,
        faces: vec![FontFace {
            index: 0,
            family: family.into(),
            weight: 400,
            italic: false,
            scripts: vec!["Latn".into()],
        }],
    }
}

fn font_update(sha: char) -> AssetUpdate {
    AssetUpdate {
        id: "a1".into(),
        kind: AssetKind::Font,
        path: format!("/fonts/brand-{sha}.ttf"),
        fingerprint: format!("fp-{sha}"),
        duration: None,
        video: None,
        audio: None,
        image: None,
        lottie: None,
        font: Some(font_file(sha, "Brand")),
        lut: None,
    }
}

/// A `font.pin` of face 0 of font asset `a1` with file `sha`.
fn pin_face(sha: char) -> Op {
    let f = font_file(sha, "Brand");
    FontPinOp {
        key: font_key("Brand", 400, false),
        pin: FontPin {
            family: "Brand".into(),
            weight: 400,
            italic: false,
            face: 0,
            sha256: f.sha256,
            size: f.size,
            format: f.format,
            scripts: f.faces[0].scripts.clone(),
            source: FontSource::Asset { asset: "a1".into() },
        },
        fallback: None,
    }
    .into()
}

/// Font asset `a1` (file `a…a`) with face `Brand|400|normal` pinned to it.
fn pinned_font() -> Project {
    let mut add = AssetAdd::media("$f", "/fonts/brand-a.ttf", secs(1), None, None, "fp-a");
    add.kind = AssetKind::Font;
    add.duration = None;
    add.font = Some(font_file('a', "Brand"));
    apply(&project(), vec![add.into(), pin_face('a')]).project
}

/// A pin freezes a face's file (`font.pin` checks an asset pin's SHA-256 against the asset's
/// file): an update to another file is `fontPinned`, never a silent re-point. Unpinning first,
/// updating, then pinning the new file works, in one transaction (one `fin batch`).
#[test]
fn update_font_pinned_refused() {
    let p = pinned_font();
    let key = font_key("Brand", 400, false);
    let e = try_apply(&p, vec![font_update('b').into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "fontPinned"));
    assert_eq!(e.details["keys"], json!([key]));
    let fix = e.fix.clone().unwrap();
    assert!(fix.contains("unpin") && fix.contains("pin"), "{fix}");
    // The batch is not promised for a face in use: `font.unpin` refuses it (`FONT_IN_USE`).
    assert!(fix.contains("styles or captions"), "{fix}");
    // Replay refuses it too: valid history cannot produce a pin naming another file.
    let replayed = apply_tx_mode(
        &p,
        &tx(vec![font_update('b').into()]),
        &mut MemIds::after(&p),
        ApplyMode::Replay,
    );
    assert_eq!(code_reason(&replayed.unwrap_err()).1, "fontPinned");
    // The fix's sequence, in one tx; undo puts the old file and pin back.
    let a = golden_apply(
        &p,
        vec![
            FontUnpin::new(key.clone()).into(),
            font_update('b').into(),
            pin_face('b'),
        ],
    );
    assert_eq!(a.project.fonts.pins[&key].sha256, "b".repeat(64));
    assert_eq!(
        a.project.assets["a1"].font.as_ref().unwrap().sha256,
        "b".repeat(64)
    );
    // An unpinned font asset updates freely.
    let bare = apply(&p, vec![FontUnpin::new(key.clone()).into()]).project;
    try_apply(&bare, vec![font_update('b').into()]).unwrap();
    // A pin made concurrently meets the update at the head: the re-run is refused.
    let e = rebase_over(&bare, vec![pin_face('a')], vec![font_update('b').into()]).unwrap_err();
    assert_eq!(conflict_reason(&e), "ASSET_UPDATE_INVALID", "{e:?}");

    // Undoing an update under a later pin of the new file: the fix is to undo that pin first.
    let mut log = MemLog::new(bare);
    log.commit("main", "u1", "alice", vec![font_update('b').into()]);
    log.commit("main", "p1", "bob", vec![pin_face('b')]);
    let e = log.undo("main", "alice", "z1").unwrap_err();
    assert_eq!(conflict_reason(&e), "ASSET_UPDATE_INVALID", "{e:?}");
    let inner = &e.details["conflicts"][0]["details"];
    assert_eq!(
        (&inner["reason"], &inner["keys"]),
        (&json!("fontPinned"), &json!([key]))
    );
    let fix = e.fix.clone().unwrap_or_default();
    assert!(fix.contains("undo the later pin"), "{fix}");
    assert!(!fix.contains("fin batch"), "{fix}");
    // Once the pin is undone, the update undoes.
    log.undo("main", "bob", "z2").unwrap();
    log.undo("main", "alice", "z3").unwrap();
    assert_eq!(
        log.state("main").assets["a1"].font.as_ref().unwrap().sha256,
        "a".repeat(64)
    );
}

#[test]
fn merge_and_cherry_pick_carry_update() {
    let mut log = MemLog::new(base());
    log.fork("br", "main", 0);
    log.commit(
        "br",
        "u1",
        "bob",
        vec![media_update("a1", "/media/v2.mov", secs(60)).into()],
    );
    let plan = log.merge("br", "main", "carol", "m1", false).unwrap();
    assert_eq!(plan.merged, ["u1"]);
    assert_eq!(log.state("main").assets["a1"], log.state("br").assets["a1"]);
    assert_eq!(log.state("main").assets["a1"].path, "/media/v2.mov");

    log.fork("br2", "main", log.head_seq("main"));
    log.commit(
        "br2",
        "u2",
        "bob",
        vec![media_update("a1", "/media/v3.mov", secs(30)).into()],
    );
    let picked = log.pick("u2", "main", "dave", "k1").unwrap();
    assert!(picked.is_some());
    let a = &log.state("main").assets["a1"];
    assert_eq!(
        (a.path.as_str(), a.duration),
        ("/media/v3.mov", Some(secs(30)))
    );
    // Undoing the pick restores the merged file.
    log.undo("main", "dave", "z1").unwrap();
    assert_eq!(log.state("main").assets["a1"].path, "/media/v2.mov");
    // Reverting the merge puts the original file back.
    let original = base().assets["a1"].clone();
    log.revert("m1", "main", "carol", "v1").unwrap().unwrap();
    assert_eq!(log.state("main").assets["a1"], original);
}

/// `main` moves after the fork: a commit there grows c1 to [0, 40), past the branch's 30 s
/// file. The merge re-runs the update at `main`'s head and refuses it (CORE-1).
#[test]
fn merge_into_moved_main_refuses_too_short() {
    let mut log = MemLog::new(base());
    log.fork("br", "main", 0);
    log.commit(
        "br",
        "u1",
        "bob",
        vec![media_update("a1", "/media/v2.mov", secs(30)).into()],
    );
    log.commit("main", "g1", "alice", vec![trim("c1", Edge::End, secs(36))]);
    let e = log.merge("br", "main", "carol", "m1", false).unwrap_err();
    assert_eq!(conflict_reason(&e), "ASSET_UPDATE_INVALID", "{e:?}");
    let inner = &e.details["conflicts"][0]["details"];
    assert_eq!(
        (&inner["reason"], &inner["needed"], &inner["items"]),
        (&json!("tooShort"), &json!(secs(40)), &json!(["c1"]))
    );
    assert_eq!(
        log.state("main").assets["a1"].path,
        base().assets["a1"].path
    );
    // Skipping conflicting records merges nothing of it; a trim on main that stays within the
    // new file lets it through.
    let plan = log.merge("br", "main", "carol", "m2", true).unwrap();
    assert!(plan.merged.is_empty(), "{:?}", plan.merged);
    log.commit(
        "main",
        "s1",
        "alice",
        vec![trim("c1", Edge::End, secs(-15))],
    );
    let plan = log.merge("br", "main", "carol", "m3", false).unwrap();
    assert_eq!(plan.merged, ["u1"]);
    assert_eq!(log.state("main").assets["a1"].duration, Some(secs(30)));
}

fn record_at(version: u32, ops: Value) -> Value {
    json!({
        "txId": "01JC0000000000000000000001", "seq": 1, "kind": "edit",
        "schemaVersion": version, "parentHash": null, "author": "fixture",
        "committedAt": 1_700_000_000_000_i64,
        "intent": { "txId": "01JC0000000000000000000001", "author": "fixture",
                    "branch": "main", "baseRev": 0, "schemaVersion": version, "ops": ops },
        "resolved": ops, "inverse": [], "bindings": {}
    })
}

/// One version for the new op: the previous one + 1. The step from the previous version is an
/// identity for snapshots and records, and a record labelled with the previous version that
/// holds `asset.update` (which that version never wrote) is `INVALID_FORMAT`.
#[test]
fn schema_version_bumped_once() {
    assert_eq!(SCHEMA_VERSION, PREVIOUS + 1);
    let schema = fin_core::json_schema();
    assert_eq!(schema["x-schemaVersion"], json!(SCHEMA_VERSION));

    let mut snap = serde_json::to_value(base()).unwrap();
    snap["schemaVersion"] = json!(PREVIOUS);
    let up = upcast_snapshot(snap).unwrap();
    assert_eq!(up, base());

    let plain = json!([{ "op": "param.set", "item": "c1", "path": "opacity", "value": 0.5 }]);
    let r = upcast_record(record_at(PREVIOUS, plain.clone())).unwrap();
    assert_eq!(
        (r.schema_version, r.intent.schema_version),
        (SCHEMA_VERSION, SCHEMA_VERSION)
    );
    let back = serde_json::to_value(&r).unwrap();
    assert_eq!(back["resolved"], plain);

    let update = json!([{ "op": "asset.update", "id": "a1", "kind": "media", "path": "/m/v2.mov",
                          "fingerprint": "fp2", "duration": "10",
                          "video": { "width": 1280, "height": 720, "rate": "25" } }]);
    for at in ["/intent/ops", "/resolved", "/inverse"] {
        let mut v = record_at(PREVIOUS, json!([]));
        *v.pointer_mut(at).unwrap() = update.clone();
        let e = upcast_record(v).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["schemaVersion"]),
            ("INVALID_FORMAT", &json!(PREVIOUS)),
            "{at}"
        );
    }
    let r = upcast_record(record_at(SCHEMA_VERSION, update)).unwrap();
    assert_eq!(r.resolved[0].name(), "asset.update");
    // A newer record than this reader is refused.
    let e = upcast_record(record_at(SCHEMA_VERSION + 1, json!([]))).unwrap_err();
    assert_eq!(e.code, "NEWER_FORMAT");
}

/// CORE-3: a client tx written at the previous version is committed at the current one (the
/// step is an identity for client txs).
#[test]
fn client_tx_at_7_accepted() {
    let p = base();
    let mut t = tx(vec![trim("c1", Edge::End, secs(-1))]);
    t.schema_version = PREVIOUS;
    let c = canonicalize(&p, &normalize(t.clone()).unwrap()).unwrap();
    assert_eq!(c.schema_version, SCHEMA_VERSION);
    let a = fin_core::apply_tx(&p, &c, &mut MemIds::after(&p)).unwrap();
    assert_eq!(a.project.timelines[0].tracks[0].items[0].duration, secs(3));
    // One below that is still accepted (every step from 2 up is an identity for clients).
    t.schema_version = PREVIOUS - 1;
    assert_eq!(normalize(t.clone()).unwrap().schema_version, SCHEMA_VERSION);
    // A version above the current one is not.
    t.schema_version = SCHEMA_VERSION + 1;
    let e = normalize(t.clone())
        .and_then(|t| fin_core::apply_tx(&p, &t, &mut MemIds::after(&p)))
        .unwrap_err();
    assert_eq!(e.code, "SCHEMA_VERSION");
}

/// The op is in the schema document and in the checked-in generated TypeScript (the drift gate
/// `scripts/check-generated-types.mjs` keeps the files equal to a fresh generation).
#[test]
fn generated_types_have_asset_update() {
    let schema = fin_core::json_schema();
    let def = &schema["$defs"]["AssetUpdate"];
    let props = def["properties"]
        .as_object()
        .expect("AssetUpdate is defined");
    for key in [
        "id",
        "kind",
        "path",
        "fingerprint",
        "duration",
        "video",
        "audio",
        "image",
        "lottie",
        "font",
        "lut",
    ] {
        assert!(props.contains_key(key), "{key}");
    }
    let mut required: Vec<&str> = def["required"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    required.sort_unstable();
    assert_eq!(required, ["fingerprint", "id", "kind", "path"]);

    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages/core-types");
    let ts = std::fs::read_to_string(format!("{root}/src/generated/index.ts")).unwrap();
    assert!(ts.contains("export interface AssetUpdate {"), "interface");
    assert!(ts.contains("op: \"asset.update\""), "Op union member");
    let checked_in: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}/schema/fin-core.schema.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(checked_in["x-schemaVersion"], json!(SCHEMA_VERSION));
    assert!(checked_in["$defs"]["AssetUpdate"].is_object());
}
