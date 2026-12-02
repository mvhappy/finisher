//! `asset.update` (plan 7G Task 9, OD3, Decision 11): an asset's file replaced in place under
//! the same id: a new `location`, `fingerprint` and probe fields, with the previous ones as the
//! inverse. Refused as `ASSET_UPDATE_INVALID` for a kind change, a media file too short for the
//! source ranges in use, a template missing a slot in use, or the same content.

use crate::common;

use std::collections::{BTreeMap, BTreeSet};

use common::memlog::MemLog;
use common::stale::{conflict_reason, rebase_over};
use common::*;
use fin_core::captions::{LayoutInputs, to_check};
use fin_core::rebase::{Touch, footprint, split_diff};
use fin_core::{
    ApplyMode, AssetAdd, AssetKind, AssetReprobe, AssetUpdate, AudioInfo, CaptionBlock, CoreError,
    Curve, Edge, EntityKind, FontFace, FontFile, FontFormat, FontPin, FontPinOp, FontRepin,
    FontSource, FontUnpin, ImageInfo, InsertMode, ItemBody, ItemInsert, KeyframeSet, LottieInfo,
    MemIds, Op, ParamValue, Project, Rational, Resolution, Rotation, SCHEMA_VERSION, SlotSpec,
    StyleAdd, TimelineAdd, Track, TrackAdd, TrackKind, TransitionKind, TransitionSet, VideoInfo,
    Word, apply_tx_mode, canonicalize, check_op_fields, font_key, normalize, upcast_record,
    upcast_snapshot,
};
use serde_json::{Value, json};

/// The schema version before `asset.update` (plan 6D Task 4's layers bump).
const PREVIOUS: u32 = 7;

fn video(width: u32) -> VideoInfo {
    VideoInfo::coded(width, width * 9 / 16, secs(25))
}

/// The picture of `common`'s media assets: 1920×1080 at 30 fps, rotation unknown.
fn av_video() -> VideoInfo {
    VideoInfo::coded(1920, 1080, secs(30))
}

/// Stereo at `rate` Hz (`common`'s media assets are at 48 kHz).
fn stereo(rate: u32) -> AudioInfo {
    AudioInfo {
        sample_rate: rate,
        channels: 2,
    }
}

/// A media file of `duration` seconds at `path` (fingerprint `fp_of(path)`) with the picture and
/// channels of `common`'s media assets, at another audio rate (44.1 kHz, which may change).
fn media_update(asset: &str, path: &str, duration: Rational) -> AssetUpdate {
    AssetUpdate {
        id: asset.into(),
        kind: AssetKind::Media,
        location: fin_core::AssetLocation::project(path.trim_start_matches('/')),
        fingerprint: fp_of(path),
        content_hash: None,
        duration: Some(duration),
        video: Some(av_video()),
        audio: Some(stereo(44_100)),
        image: None,
        lottie: None,
        font: None,
        lut: None,
        pins: BTreeMap::new(),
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
    assert_eq!(asset.location.path, "media/v2.mov");
    assert_eq!(asset.fingerprint, fp_of("/media/v2.mov"));
    assert_eq!(asset.duration, Some(secs(60)));
    assert_eq!(asset.video, Some(av_video()));
    assert_eq!(asset.audio, Some(stereo(44_100)));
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
            ("a1", "location"),
            ("a1", "fingerprint"),
            ("a1", "contentHash"),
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
    assert_eq!(q.project.assets["a1"].location.path, "media/x.mov");
}

#[test]
fn update_inverse_restores() {
    let p = base();
    let before = p.assets["a1"].clone();
    // The new file has another audio rate: the inverse puts the old one back with every other
    // field.
    let u = media_update("a1", "/media/v2.mov", secs(60));
    let a = golden_apply(&p, vec![u.into()]);
    assert_eq!(a.project.assets["a1"].audio, Some(stereo(44_100)));
    assert_eq!(
        a.inverse,
        [Op::from(AssetUpdate {
            id: "a1".into(),
            kind: AssetKind::Media,
            location: before.location.clone(),
            fingerprint: before.fingerprint.clone(),
            content_hash: None,
            duration: before.duration,
            video: before.video.clone(),
            audio: before.audio.clone(),
            image: None,
            lottie: None,
            font: None,
            lut: None,
            pins: BTreeMap::new(),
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
    assert_eq!(log.state("main").assets["a1"].location.path, "media/v2.mov");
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
    assert_eq!(updated.location.path, "media/v2.mov");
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
        ..AssetAdd::media(
            "$i",
            fin_core::AssetLocation::project("m/logo.png"),
            secs(1),
            None,
            None,
            "fp2:e75466c3656fd7110481eab7c94115647a80a11558e063405c8f609842c742b9",
        )
    };
    let pic = apply(&project(), vec![still.into()]).project;
    let svg = AssetUpdate {
        id: "a1".into(),
        kind: AssetKind::Svg,
        location: fin_core::AssetLocation::project("m/logo.svg"),
        fingerprint: "fp2:667c16c46a25230055a1e6dfe7cdf1199a5ed3b2fa1d1c8e515d082f561b642a".into(),
        content_hash: None,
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
        pins: BTreeMap::new(),
    };
    let e = try_apply(&pic, vec![svg.clone().into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "kindChanged"));
    assert_eq!(
        (&e.details["kind"], &e.details["to"]),
        (&json!("image"), &json!("svg"))
    );
    let png = AssetUpdate {
        kind: AssetKind::Image,
        location: fin_core::AssetLocation::project("m/logo-v2.png"),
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
        kind: TransitionKind::Dissolve.into(),
        duration: secs(2),
        curve: Curve::Linear,
        params: Default::default(),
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
                kind: TransitionKind::Dissolve.into(),
                duration: secs(2),
                curve: Curve::Linear,
                params: Default::default(),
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
                kind: TransitionKind::Dissolve.into(),
                duration: secs(2),
                curve: Curve::Linear,
                params: Default::default(),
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
    log.commit("main", "g1", BOB, vec![trim("c1", Edge::End, secs(146))]);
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
        location: fin_core::AssetLocation::project(format!("m/{fp}.lottie")),
        fingerprint: fp_of(fp),
        content_hash: None,
        duration: Some(secs(4)),
        video: None,
        audio: None,
        image: None,
        lottie: Some(template(slots)),
        font: None,
        lut: None,
        pins: BTreeMap::new(),
    }
}

/// A template `a1` with slots `tint` and `title`, shown by graphic `g1` that sets `tint` and
/// keys `slots.title`.
fn graphic_project() -> Project {
    let mut a = AssetAdd::media(
        "$lot",
        fin_core::AssetLocation::project("m/brand.lottie"),
        secs(4),
        None,
        None,
        "fp2:0143825b4c5335e1f4bc4b50e222f8a3902de09f578a9df7cc179f7b6d24b0a2",
    );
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
    // `with_clips`' asset has fingerprint `fp('0')`; another path with the same bytes is the
    // same content.
    let mut u = media_update("a1", "/media/copy.mov", secs(100));
    u.fingerprint = fp('0');
    let e = try_apply(&p, vec![u.into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "sameContent"));
    assert_eq!(e.details["fingerprint"], fp('0'));
}

fn decoded_check(input: &Value) -> Result<(), CoreError> {
    let op: Op = serde_json::from_value(input.clone()).unwrap();
    check_op_fields(0, input, &serde_json::to_value(&op).unwrap())
}

/// CORE-2's strict decoding: a key `asset.update` does not read is `INVALID_OP` naming it.
#[test]
fn update_unknown_field_refused() {
    let good = json!({ "op": "asset.update", "id": "a1", "kind": "media",
                       "location": { "root": { "kind": "project" }, "path": "m/v2.mov" },
                       "fingerprint": fp('2'), "duration": "10",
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
    for param in [
        "location",
        "fingerprint",
        "contentHash",
        "duration",
        "video",
        "audio",
    ] {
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

/// The face the default caption style uses (`preset:bold`, and a new project style).
const KEY: &str = "Inter|700|normal";

fn face(index: u32, weight: u16, scripts: &[&str]) -> FontFace {
    FontFace {
        index,
        family: "Inter".into(),
        weight,
        italic: false,
        scripts: scripts.iter().map(|s| (*s).to_string()).collect(),
    }
}

fn font_file(sha: char, faces: Vec<FontFace>) -> FontFile {
    FontFile {
        sha256: sha.to_string().repeat(64),
        size: 1000 + u64::from(sha),
        format: FontFormat::Ttf,
        faces,
    }
}

/// Inter 700 (face 0) and 400 (face 1).
fn file_a() -> FontFile {
    font_file('a', vec![face(0, 700, &["Latn"]), face(1, 400, &["Latn"])])
}

/// A newer Inter: 400 (face 0), 700 (face 1, now with Cyrillic) and 900 (face 2).
fn file_b() -> FontFile {
    font_file(
        'b',
        vec![
            face(0, 400, &["Latn"]),
            face(1, 700, &["Latn", "Cyrl"]),
            face(2, 900, &["Latn"]),
        ],
    )
}

fn font_update(file: FontFile) -> AssetUpdate {
    let tag = file.sha256[..1].to_string();
    AssetUpdate {
        id: "a1".into(),
        kind: AssetKind::Font,
        location: fin_core::AssetLocation::project(format!("fonts/inter-{tag}.ttf")),
        fingerprint: fp_of(&tag),
        content_hash: None,
        duration: None,
        video: None,
        audio: None,
        image: None,
        lottie: None,
        font: Some(file),
        lut: None,
        pins: BTreeMap::new(),
    }
}

/// The pin of face `index` of `file` (font asset `a1`), as `fin fonts pin --asset` makes it.
fn pin_on(file: &FontFile, index: u32) -> FontPin {
    let f = &file.faces[index as usize];
    FontPin {
        family: f.family.clone(),
        weight: f.weight,
        italic: f.italic,
        face: f.index,
        sha256: file.sha256.clone(),
        size: file.size,
        format: file.format,
        scripts: f.scripts.clone(),
        source: FontSource::Asset { asset: "a1".into() },
    }
}

fn pin_op(pin: FontPin) -> Op {
    FontPinOp {
        key: font_key(&pin.family, pin.weight, pin.italic),
        pin,
        fallback: None,
    }
    .into()
}

/// Font asset `a1` (file `a`) with `Inter|700|normal` pinned to its face 0.
fn pinned_font() -> Project {
    let mut add = AssetAdd::media(
        "$f",
        fin_core::AssetLocation::project("fonts/inter-a.ttf"),
        secs(1),
        None,
        None,
        "fp2:cdd4b177f8ace0216b4d633e403dd9b5fac90b934b623fae87ab3ec49f5a99aa",
    );
    add.kind = AssetKind::Font;
    add.duration = None;
    add.font = Some(file_a());
    apply(&project(), vec![add.into(), pin_op(pin_on(&file_a(), 0))]).project
}

fn moved(a: &fin_core::Applied, key: &str) -> bool {
    a.diff.changes.iter().any(|c| {
        c.kind == EntityKind::Font
            && c.id == format!("font/{key}")
            && c.path.as_deref() == Some("sha256")
    })
}

/// OD11: the pins naming a font asset follow its new file, each to the face with its family,
/// weight and slope (here face 0 → face 1), read from the new file's probe fields. The diff
/// records `font/<key>`'s `sha256`; the one inverse puts the old file and the old pins back,
/// exactly (a pin's scripts need not be its face's: the inverse carries the pin itself).
#[test]
fn update_moves_font_pins() {
    let p = pinned_font();
    let a = golden_apply(&p, vec![font_update(file_b()).into()]);
    assert_eq!(a.project.fonts.pins[KEY], pin_on(&file_b(), 1));
    assert!(moved(&a, KEY), "{:?}", a.diff.changes);
    assert_eq!(a.inverse.len(), 1);
    let Op::AssetUpdate(inv) = &a.inverse[0] else {
        panic!("{:?}", a.inverse)
    };
    assert_eq!(
        inv.pins,
        BTreeMap::from([(KEY.to_string(), pin_on(&file_a(), 0))])
    );
    // Replay moves them the same way (the move is read from the project, never stored).
    let replayed = apply_tx_mode(
        &p,
        &tx(vec![font_update(file_b()).into()]),
        &mut MemIds::after(&p),
        ApplyMode::Replay,
    )
    .unwrap();
    assert_eq!(replayed.project, a.project);
    // A pin whose scripts differ from its face's comes back as it was.
    let mut odd = pin_on(&file_a(), 0);
    odd.scripts = vec!["Grek".into(), "Latn".into()];
    let q = apply(
        &p,
        vec![
            FontRepin {
                key: KEY.into(),
                pin: odd,
            }
            .into(),
        ],
    )
    .project;
    golden_apply(&q, vec![font_update(file_b()).into()]);
    // An unpinned font asset updates with no pin change.
    let bare = apply(&p, vec![FontUnpin::new(KEY).into()]).project;
    let a = golden_apply(&bare, vec![font_update(file_b()).into()]);
    assert!(!moved(&a, KEY));
    // `pins` is the inverse's: a client may not send it.
    let mut u = font_update(file_b());
    u.pins.insert(KEY.into(), pin_on(&file_b(), 1));
    let e = try_apply(&p, vec![u.into()]).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["field"]),
        ("INVALID_OP", &json!("pins"))
    );
}

/// OD11: a face that styles and captions use moves too (no `FONT_IN_USE`), and the captions
/// using it are on the transaction's overflow check, which measures them with the new file.
#[test]
fn update_moves_a_pin_in_use() {
    let mut p = pinned_font();
    p.timelines[0]
        .tracks
        .push(Track::new("t3", TrackKind::Caption, "C1"));
    let style = StyleAdd {
        id: "$st".into(),
        name: "S".into(),
        from: None,
        set: BTreeMap::new(),
        safe_area: None,
        origin: None,
    };
    let caption: Op = ItemInsert {
        id: "$cap".into(),
        track: "t3".into(),
        at: secs(0),
        duration: secs(2),
        mode: InsertMode::Overwrite,
        body: ItemBody::Caption {
            block: CaptionBlock {
                words: vec![Word {
                    text: "hi".into(),
                    start: secs(0),
                    end: secs(1),
                }],
                style: "st1".into(),
                overrides: BTreeMap::new(),
                source: None,
            },
        },
    }
    .into();
    let used = apply(&p, vec![style.into(), caption]).project;
    let e = try_apply(&used, vec![FontUnpin::new(KEY).into()]).unwrap_err();
    assert_eq!(e.code, "FONT_IN_USE");
    let a = golden_apply(&used, vec![font_update(file_b()).into()]);
    assert_eq!(a.project.fonts.pins[KEY].sha256, file_b().sha256);
    let check = to_check(
        &LayoutInputs::of(&used),
        &a.project,
        &a.diff,
        &BTreeSet::new(),
    );
    assert_eq!(check, ["cap1"]);
}

/// OD11: refused only when the new file lacks a face a pin names: `fontPinned {keys,
/// missing}`. Undoing an update under a later pin of a face the old file lacks is refused the
/// same way, with undo's advice; a later pin of a face both files have moves back with it.
#[test]
fn update_font_pin_without_face_refused() {
    let p = pinned_font();
    let thin = font_file('c', vec![face(0, 400, &["Latn"])]);
    let e = try_apply(&p, vec![font_update(thin).into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "fontPinned"));
    assert_eq!(e.details["keys"], json!([KEY]));
    assert_eq!(
        e.details["missing"],
        json!([{ "family": "Inter", "weight": 700, "italic": false }])
    );
    let fix = e.fix.clone().unwrap();
    assert!(fix.contains("repin") && fix.contains("unpin"), "{fix}");
    // Replay refuses it too: the move is the op's own rule.
    let replayed = apply_tx_mode(
        &p,
        &tx(vec![
            font_update(font_file('c', vec![face(0, 400, &[])])).into(),
        ]),
        &mut MemIds::after(&p),
        ApplyMode::Replay,
    );
    assert_eq!(code_reason(&replayed.unwrap_err()).1, "fontPinned");

    // Bob pins Inter 900 of the new file; Alice's undo would need it in the old one.
    let mut log = MemLog::new(p.clone());
    log.commit("main", "u1", "alice", vec![font_update(file_b()).into()]);
    log.commit("main", "p1", BOB, vec![pin_op(pin_on(&file_b(), 2))]);
    let e = log.undo("main", "alice", "z1").unwrap_err();
    assert_eq!(conflict_reason(&e), "ASSET_UPDATE_INVALID", "{e:?}");
    let inner = &e.details["conflicts"][0]["details"];
    assert_eq!(
        (&inner["reason"], &inner["keys"]),
        (&json!("fontPinned"), &json!(["Inter|900|normal"]))
    );
    let fix = e.fix.clone().unwrap_or_default();
    assert!(fix.contains("undo the later pin"), "{fix}");
    // Bob pins Inter 400 of the new file instead: Alice's undo moves it to face 1 of the old.
    let mut log = MemLog::new(p);
    log.commit("main", "u1", "alice", vec![font_update(file_b()).into()]);
    log.commit("main", "p1", BOB, vec![pin_op(pin_on(&file_b(), 0))]);
    log.undo("main", "alice", "z1").unwrap();
    let s = log.state("main");
    assert_eq!(s.fonts.pins["Inter|400|normal"], pin_on(&file_a(), 1));
    assert_eq!(s.fonts.pins[KEY], pin_on(&file_a(), 0));
}

/// OD11: a moved pin is `font/<key>`'s `sha256`, so a concurrent `font.repin` of the key is
/// `SAME_PARAM` both ways; a merge carries the moved pin.
#[test]
fn moved_pin_conflicts_with_repin() {
    let p = pinned_font();
    let catalog = FontPin {
        source: FontSource::Catalog {
            entry: "inter".into(),
            style: "bold".into(),
            catalog: "2026.11".into(),
        },
        sha256: "d".repeat(64),
        ..pin_on(&file_a(), 0)
    };
    let repin: Op = FontRepin {
        key: KEY.into(),
        pin: catalog,
    }
    .into();
    let update: Op = font_update(file_b()).into();
    let e = rebase_over(&p, vec![repin.clone()], vec![update.clone()]).unwrap_err();
    assert_eq!(conflict_reason(&e), "SAME_PARAM", "{e:?}");
    let e = rebase_over(&p, vec![update.clone()], vec![repin]).unwrap_err();
    assert_eq!(conflict_reason(&e), "SAME_PARAM", "{e:?}");

    let mut log = MemLog::new(p);
    log.fork("br", "main", 0);
    log.commit("br", "u1", BOB, vec![update]);
    let plan = log.merge("br", "main", "carol", "m1", false).unwrap();
    assert_eq!(plan.merged, ["u1"]);
    assert_eq!(log.state("main").fonts.pins[KEY], pin_on(&file_b(), 1));
    log.revert("m1", "main", "carol", "v1").unwrap().unwrap();
    assert_eq!(log.state("main").fonts.pins[KEY], pin_on(&file_a(), 0));
}

/// OD12: a file changed on disk at the same path is an `asset.update` with that path and the
/// new fingerprint; the same fingerprint stays `sameContent`.
#[test]
fn update_same_path_new_content() {
    let p = base();
    let path = p.assets["a1"].location.path.clone();
    let mut u = media_update("a1", &path, secs(100));
    u.fingerprint = fp_of("changed");
    let a = golden_apply(&p, vec![u.clone().into()]);
    let asset = &a.project.assets["a1"];
    assert_eq!(
        (asset.location.path.as_str(), asset.fingerprint.as_str()),
        (path.as_str(), fp_of("changed").as_str())
    );
    u.fingerprint = p.assets["a1"].fingerprint.clone();
    let e = try_apply(&p, vec![u.into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "sameContent"));
}

/// OD12 (6E's refresh checks): a media asset keeps a video stream if it had one and an audio
/// stream if it had one (`streamsMissing {streams}`), whether or not an item plays it. It may
/// gain one; undoing that is no client edit and is judged per item: a clip on an audio track
/// that plays the gained stream keeps it (`TRACK_KIND_MISMATCH`, as `asset.reprobe`).
#[test]
fn update_keeps_streams() {
    let p = base();
    let mut u = media_update("a1", "/media/v2.mov", secs(100));
    u.audio = None;
    let e = try_apply(&p, vec![u.into()]).unwrap_err();
    assert_eq!(code_reason(&e), ("ASSET_UPDATE_INVALID", "streamsMissing"));
    assert_eq!(e.details["streams"], json!(["audio"]));
    let mut u = media_update("a1", "/media/v2.mov", secs(100));
    u.video = None;
    let e = try_apply(&p, vec![u.into()]).unwrap_err();
    assert_eq!(e.details["streams"], json!(["video"]));

    let silent = AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        secs(100),
        Some(av_video()),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    );
    let q = apply(&project(), vec![silent.into()]).project;
    let gain: Op = media_update("a1", "/media/v2.mov", secs(100)).into();
    let a = golden_apply(&q, vec![gain.clone()]);
    assert_eq!(a.project.assets["a1"].audio, Some(stereo(44_100)));
    let mut log = MemLog::new(q);
    log.commit("main", "u1", "alice", vec![gain]);
    log.commit(
        "main",
        "i1",
        BOB,
        vec![insert("$x", "t2", secs(0), "a1", secs(0), secs(4))],
    );
    let e = log.undo("main", "alice", "z1").unwrap_err();
    assert_eq!(conflict_reason(&e), "TRACK_KIND_MISMATCH", "{e:?}");
}

/// OD12 as corrected by the owner (2026-11-18): 6E's automatic refresh keys on the refusal
/// reasons, so each change of format has its own. Every fix points at adding the file as a new
/// asset. Audio rate may change; so may a stream the asset lacked before.
#[test]
fn update_format_changes_refused() {
    let p = base();
    let update = |video: VideoInfo, audio: AudioInfo| -> Op {
        AssetUpdate {
            video: Some(video),
            audio: Some(audio),
            ..media_update("a1", "/media/v2.mov", secs(100))
        }
        .into()
    };
    let refusal = |op: Op| {
        let e = try_apply(&p, vec![op]).unwrap_err();
        assert_eq!(e.code, "ASSET_UPDATE_INVALID");
        assert!(
            e.fix.as_deref().unwrap_or("").contains("fin asset add"),
            "{e:?}"
        );
        let mut d = e.details;
        d.as_object_mut().unwrap().remove("opIndex");
        d
    };
    let rate = refusal(update(
        VideoInfo::coded(1920, 1080, r("24000/1001")),
        stereo(48_000),
    ));
    assert_eq!(
        rate,
        json!({ "asset": "a1", "reason": "frameRateChanged",
                "from": secs(30), "to": r("24000/1001") })
    );
    let size = refusal(update(
        VideoInfo::coded(1280, 720, secs(30)),
        stereo(48_000),
    ));
    assert_eq!(
        size,
        json!({ "asset": "a1", "reason": "layoutChanged", "what": "dimensions",
                "from": { "width": 1920, "height": 1080 },
                "to": { "width": 1280, "height": 720 } })
    );
    let surround = AudioInfo {
        sample_rate: 48_000,
        channels: 6,
    };
    let channels = refusal(update(av_video(), surround));
    assert_eq!(
        channels,
        json!({ "asset": "a1", "reason": "layoutChanged", "what": "channelLayout",
                "from": 2, "to": 6 })
    );
    // Rotation, compared when both probes know it (an asset probed before schema 5 does not).
    let turned = |r: Rotation| VideoInfo {
        rotation: Some(r),
        ..av_video()
    };
    let known = apply(&p, vec![update(turned(Rotation::R0), stereo(48_000))]).project;
    let mut again = update(turned(Rotation::R90), stereo(48_000));
    if let Op::AssetUpdate(u) = &mut again {
        u.fingerprint = fp_of("v3");
    }
    let e = try_apply(&known, vec![again]).unwrap_err();
    let mut d = e.details;
    d.as_object_mut().unwrap().remove("opIndex");
    assert_eq!(
        d,
        json!({ "asset": "a1", "reason": "layoutChanged", "what": "rotation",
                "from": 0, "to": 90 })
    );
    // Allowed: the audio rate, and a rotation one side does not know.
    let a = golden_apply(&p, vec![update(turned(Rotation::R90), stereo(22_050))]);
    assert_eq!(a.project.assets["a1"].audio, Some(stereo(22_050)));
    // Policy: replay does not re-judge a committed record.
    let size = update(VideoInfo::coded(1280, 720, secs(30)), stereo(48_000));
    apply_tx_mode(
        &p,
        &tx(vec![size]),
        &mut MemIds::after(&p),
        ApplyMode::Replay,
    )
    .unwrap();
}

#[test]
fn merge_and_cherry_pick_carry_update() {
    let mut log = MemLog::new(base());
    log.fork("br", "main", 0);
    log.commit(
        "br",
        "u1",
        BOB,
        vec![media_update("a1", "/media/v2.mov", secs(60)).into()],
    );
    let plan = log.merge("br", "main", "carol", "m1", false).unwrap();
    assert_eq!(plan.merged, ["u1"]);
    assert_eq!(log.state("main").assets["a1"], log.state("br").assets["a1"]);
    assert_eq!(log.state("main").assets["a1"].location.path, "media/v2.mov");

    log.fork("br2", "main", log.head_seq("main"));
    log.commit(
        "br2",
        "u2",
        BOB,
        vec![media_update("a1", "/media/v3.mov", secs(30)).into()],
    );
    let picked = log.pick("u2", "main", "dave", "k1").unwrap();
    assert!(picked.is_some());
    let a = &log.state("main").assets["a1"];
    assert_eq!(
        (a.location.path.as_str(), a.duration),
        ("media/v3.mov", Some(secs(30)))
    );
    // Undoing the pick restores the merged file.
    log.undo("main", "dave", "z1").unwrap();
    assert_eq!(log.state("main").assets["a1"].location.path, "media/v2.mov");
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
        BOB,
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
        log.state("main").assets["a1"].location,
        base().assets["a1"].location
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

/// One version for the new op: 8, the previous one + 1. The step from the previous version is
/// an identity for snapshots and records, and a record labelled with the previous version that
/// holds `asset.update` (which that version never wrote) is `INVALID_FORMAT`.
#[test]
fn schema_version_bumped_once() {
    assert_eq!(PREVIOUS + 1, 8, "asset.update arrived at schema 8");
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

    let update = json!([{ "op": "asset.update", "id": "a1", "kind": "media",
                          "location": { "root": { "kind": "project" }, "path": "m/v2.mov" },
                          "fingerprint": fp('2'), "duration": "10",
                          "video": { "width": 1280, "height": 720, "rate": "25" } }]);
    let v8 = json!([{ "op": "asset.update", "id": "a1", "kind": "media", "path": "/m/v2.mov",
                      "fingerprint": "fp2", "duration": "10",
                      "video": { "width": 1280, "height": 720, "rate": "25" } }]);
    for at in ["/intent/ops", "/resolved", "/inverse"] {
        let mut v = record_at(PREVIOUS, json!([]));
        *v.pointer_mut(at).unwrap() = v8.clone();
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

/// CORE-3: a client tx written at the current version commits. One written at 7 or 8 crosses
/// the step to 9, which is not an identity for client txs (arch D40): the apply refuses it
/// `SCHEMA_VERSION` until the client adopts the client-op upcaster.
#[test]
fn client_tx_at_7_or_8_refused() {
    let p = base();
    let mut t = tx(vec![trim("c1", Edge::End, secs(-1))]);
    let c = canonicalize(&p, &normalize(t.clone()).unwrap()).unwrap();
    assert_eq!(c.schema_version, SCHEMA_VERSION);
    let a = fin_core::apply_tx(&p, &c, &mut MemIds::after(&p)).unwrap();
    assert_eq!(a.project.timelines[0].tracks[0].items[0].duration, secs(3));
    for old in [PREVIOUS, PREVIOUS + 1] {
        t.schema_version = old;
        let e = normalize(t.clone())
            .and_then(|t| fin_core::apply_tx(&p, &t, &mut MemIds::after(&p)))
            .unwrap_err();
        assert_eq!(e.code, "SCHEMA_VERSION", "{old}");
    }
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
        "location",
        "fingerprint",
        "contentHash",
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
    assert_eq!(required, ["fingerprint", "id", "kind", "location"]);

    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages/core-types");
    let ts = std::fs::read_to_string(format!("{root}/src/generated/index.ts")).unwrap();
    assert!(ts.contains("export interface AssetUpdate {"), "interface");
    assert!(ts.contains("op: \"asset.update\""), "Op union member");
    let checked_in: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}/schema/fin-core.schema.json")).unwrap(),
    )
    .unwrap();
    // The checked-in schema is generated without the test-only skew features (#317), whose
    // build is one synthetic step newer.
    let generated_at = if cfg!(any(
        feature = "test-skew-additive",
        feature = "test-skew-breaking"
    )) {
        SCHEMA_VERSION - 1
    } else {
        SCHEMA_VERSION
    };
    assert_eq!(checked_in["x-schemaVersion"], json!(generated_at));
    assert!(checked_in["$defs"]["AssetUpdate"].is_object());
}
