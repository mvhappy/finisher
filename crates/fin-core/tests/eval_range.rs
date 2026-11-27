//! `eval::range::references` (plan 6E Task 5, Decision 8): the assets, fonts, captions and
//! items a range reaches, by an interval walk that evaluates no frame. The corpus test holds it
//! to an exhaustive per-frame evaluation; the others pin the cases a sampled walk would miss.
//!
//! Corpus files are read relative to the package directory, so the wasm runner needs only
//! `--dir .` (as `eval_corpus.rs`).

mod eval_common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use eval_common::*;
use fin_core::captions::presets::preset;
use fin_core::eval::range::{RangeRefs, references};
use fin_core::eval::{Layer, MaskSourcePlan, PlanValue, UnmeasuredReason, eval_audio, eval_frame};
use fin_core::layout::testing::FakeMeasurer;
use fin_core::layout::{Measured, TextMeasurer, TextRequest};
use fin_core::view::timeline_end;
use fin_core::{
    Asset, CoreError, FontFormat, FontPin, FontSource, Interp, Item, ItemBody, Mask, ParamValue,
    Project, Rational, TrackKind, font_key, upcast_snapshot,
};
use serde_json::Value;

static FAKE: FakeMeasurer = FakeMeasurer {
    missing: Vec::new(),
};

fn asset_value(id: &str) -> ParamValue {
    ParamValue::Asset { asset: id.into() }
}

fn image(id: &str, asset: &str, start: Rational, duration: Rational) -> Item {
    Item::new(
        id,
        start,
        duration,
        ItemBody::Image {
            asset: asset.into(),
        },
    )
}

fn nested(id: &str, timeline: &str, start: Rational, source_in: Rational, d: Rational) -> Item {
    Item::new(
        id,
        start,
        d,
        ItemBody::Nested {
            timeline: timeline.into(),
            source_in,
        },
    )
}

fn refs(p: &Project, from: Rational, to: Rational) -> RangeRefs {
    references(p, "tl1", from, to, None).unwrap()
}

fn ids(set: &BTreeSet<String>) -> Vec<&str> {
    set.iter().map(String::as_str).collect()
}

fn item_ids(r: &RangeRefs) -> BTreeSet<String> {
    r.items.iter().map(|i| i.item.clone()).collect()
}

/// A media asset `id` (another `a1`).
fn media(p: &mut Project, id: &str) {
    let mut a: Asset = p.assets["a1"].clone();
    a.id = id.into();
    a.location = fin_core::AssetLocation::project(format!("{id}.bin"));
    a.fingerprint = format!("fp-{id}");
    p.assets.insert(id.into(), a);
}

// ---- the oracle: every frame evaluated -------------------------------------------------------

/// What one evaluated frame references (`inputs::referenced_assets`' collection, plus the
/// matte when it names an asset, each mask list matte, and the layers of the track mattes
/// planned for each timeline instance, hidden tracks' too), its items, and its unmeasured
/// captions.
#[derive(Default)]
struct Seen {
    assets: BTreeSet<String>,
    items: BTreeSet<String>,
    unmeasured: BTreeSet<(String, String, Vec<String>)>,
}

fn value_asset(v: &PlanValue, out: &mut BTreeSet<String>) {
    if let PlanValue::Asset { asset } = v {
        out.insert(asset.clone());
    }
}

fn seen_layer(p: &Project, l: &Layer, out: &mut Seen) {
    out.items.insert(l.item.clone());
    if let Some(s) = &l.source {
        out.assets.insert(s.asset.clone());
    }
    for e in &l.effects {
        e.params
            .values()
            .for_each(|v| value_asset(v, &mut out.assets));
    }
    if let Some(g) = &l.graphic {
        out.assets.insert(g.asset.clone());
        g.slots
            .values()
            .for_each(|v| value_asset(v, &mut out.assets));
    }
    if let Some(m) = l.mask.as_ref().filter(|m| p.assets.contains_key(&m.matte)) {
        out.assets.insert(m.matte.clone());
    }
    for m in &l.masks {
        if let MaskSourcePlan::Matte { matte, .. } = &m.source {
            out.assets.insert(matte.clone());
        }
    }
    if let Some(n) = &l.nested {
        n.mattes
            .values()
            .flatten()
            .for_each(|c| seen_layer(p, c, out));
    }
    if let Some(u) = l.caption.as_ref().and_then(|c| c.unmeasured.as_ref()) {
        let reason = format!("{:?}", u.reason);
        out.unmeasured
            .insert((l.item.clone(), reason, u.keys.clone()));
    }
    for c in l.children.iter().flatten() {
        seen_layer(p, c, out);
    }
}

/// The union over every frame of `[from, to)` at the timeline's rate, and the audio plan's
/// assets and items over the range.
fn exhaustive(
    p: &Project,
    timeline: &str,
    from: Rational,
    to: Rational,
    m: Option<&dyn TextMeasurer>,
) -> Seen {
    let tl = p.timelines.iter().find(|t| t.id == timeline).unwrap();
    let mut out = Seen::default();
    for k in 0.. {
        let t = Rational::from_int(k).checked_div(tl.rate).unwrap();
        if t >= to {
            break;
        }
        if t < from {
            continue;
        }
        let plan = eval_frame(p, timeline, t, m).unwrap();
        plan.layers.iter().for_each(|l| seen_layer(p, l, &mut out));
        plan.mattes
            .values()
            .flatten()
            .for_each(|l| seen_layer(p, l, &mut out));
    }
    for a in eval_audio(p, timeline, from, to).unwrap().items {
        out.assets.insert(a.asset.clone());
        for e in &a.effects {
            e.values
                .values()
                .for_each(|v| value_asset(v, &mut out.assets));
        }
        out.items.insert(a.item);
        out.items.extend(a.via);
    }
    out
}

fn reported(r: &RangeRefs) -> BTreeSet<(String, String, Vec<String>)> {
    r.unmeasured
        .iter()
        .map(|u| (u.item.clone(), format!("{:?}", u.reason), u.keys.clone()))
        .collect()
}

/// Every corpus project with its timeline and whether it measures captions.
fn corpus() -> Vec<(String, String, bool, Project)> {
    let dir = Path::new("tests/eval_corpus/projects");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e} (wasm runners need --dir .)", dir.display()))
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let case: Value =
                serde_json::from_str(&std::fs::read_to_string(dir.join(&name)).unwrap()).unwrap();
            let project = upcast_snapshot(case["project"].clone()).unwrap();
            let timeline = case["timeline"].as_str().unwrap().to_string();
            let measurer = case["measurer"].as_bool().unwrap_or(false);
            (name, timeline, measurer, project)
        })
        .collect()
}

#[test]
fn references_equal_exhaustive_eval_on_corpus() {
    let mut checked = 0;
    for (name, timeline, measurer, p) in corpus() {
        let m: Option<&dyn TextMeasurer> = measurer.then_some(&FAKE);
        let tl = p.timelines.iter().find(|t| t.id == timeline).unwrap();
        let end = timeline_end(tl).unwrap();
        assert!(end.is_positive(), "{name}: an empty timeline");
        let part = |n: i64, d: i64| end.checked_mul(Rational::new(n, d).unwrap()).unwrap();
        for (from, to) in [
            (r("0"), end),
            (r("0"), part(1, 2)),
            (part(1, 3), part(2, 3)),
        ] {
            let got = references(&p, &timeline, from, to, m).unwrap();
            let want = exhaustive(&p, &timeline, from, to, m);
            let at = format!("{name} [{from}, {to})");
            assert_eq!(got.assets, want.assets, "{at}: assets");
            assert_eq!(item_ids(&got), want.items, "{at}: items");
            assert_eq!(reported(&got), want.unmeasured, "{at}: unmeasured captions");
            checked += 1;
        }
    }
    assert!(checked >= 60, "the corpus shrank: {checked} ranges");
}

#[test]
fn references_include_between_samples() {
    // Samples at 0, 10 and 20 s would see only `a1`; the image lies wholly between two.
    let p = project_with(vec![timeline(
        "tl1",
        vec![
            track(
                "v1",
                TrackKind::Video,
                vec![clip("c1", secs(0), secs(0), secs(25))],
            ),
            track(
                "v2",
                TrackKind::Video,
                vec![image("i1", "a2", r("12"), r("1/2"))],
            ),
        ],
    )]);
    assert_eq!(ids(&refs(&p, secs(0), secs(25)).assets), ["a1", "a2"]);
    let half_open = refs(&p, secs(0), secs(12));
    assert_eq!(ids(&half_open.assets), ["a1"], "the range is half-open");
    assert_eq!(ids(&refs(&p, r("25/2"), secs(25)).assets), ["a1"]);
    let i1 = refs(&p, secs(0), secs(25))
        .items
        .into_iter()
        .find(|i| i.item == "i1")
        .unwrap();
    assert_eq!(i1.assets, ["a2"]);
}

#[test]
fn references_through_nested_offset() {
    // Outer [10, 15) shows inner [20, 25) (`sourceIn` 20): only the image there.
    let mut p = project_with(vec![
        timeline(
            "tl1",
            vec![track(
                "v1",
                TrackKind::Video,
                vec![nested("n1", "tl2", secs(10), secs(20), secs(5))],
            )],
        ),
        timeline(
            "tl2",
            vec![
                track(
                    "w1",
                    TrackKind::Video,
                    vec![clip("c1", secs(0), secs(0), secs(5))],
                ),
                track(
                    "w2",
                    TrackKind::Video,
                    vec![image("i1", "a2", secs(20), secs(5))],
                ),
                track(
                    "w3",
                    TrackKind::Video,
                    vec![image("i2", "a5", secs(24), secs(5))],
                ),
            ],
        ),
    ]);
    media(&mut p, "a5");
    let all = refs(&p, secs(0), secs(30));
    assert_eq!(ids(&all.assets), ["a2", "a5"]);
    assert_eq!(
        item_ids(&all).into_iter().collect::<Vec<_>>(),
        ["i1", "i2", "n1"]
    );
    // Outer [12, 13) is inner [22, 23): `i2` starts at inner 24.
    assert_eq!(ids(&refs(&p, secs(12), secs(13)).assets), ["a2"]);
    assert!(refs(&p, secs(0), secs(10)).assets.is_empty());
    // A missing nested timeline draws nothing; the nested item is still in the range.
    p.timelines.pop();
    let gone = refs(&p, secs(0), secs(30));
    assert!(gone.assets.is_empty());
    assert_eq!(item_ids(&gone).into_iter().collect::<Vec<_>>(), ["n1"]);
}

#[test]
fn references_nested_cycle_refused() {
    let p = project_with(vec![
        timeline(
            "tl1",
            vec![track(
                "v1",
                TrackKind::Video,
                vec![nested("n1", "tl2", secs(0), secs(0), secs(5))],
            )],
        ),
        timeline(
            "tl2",
            vec![track(
                "w1",
                TrackKind::Video,
                vec![nested("n2", "tl1", secs(0), secs(0), secs(5))],
            )],
        ),
    ]);
    let e = references(&p, "tl1", secs(0), secs(5), None).unwrap_err();
    assert_eq!(e.code, "NESTED_CYCLE");
}

#[test]
fn references_transition_handles() {
    // A crossfade of 2 s at the cut at 10 s: `c1` shows to 11 s, `i1` from 9 s.
    let mut tl = timeline(
        "tl1",
        vec![track(
            "v1",
            TrackKind::Video,
            vec![
                clip("c1", secs(0), secs(0), secs(10)),
                image("i1", "a2", secs(10), secs(10)),
            ],
        )],
    );
    tl.tracks[0].transitions.push(crossfade(
        "tr1",
        "c1",
        "i1",
        secs(2),
        fin_core::Curve::Linear,
    ));
    let p = project_with(vec![tl]);
    assert_eq!(ids(&refs(&p, r("21/2"), secs(20)).assets), ["a1", "a2"]);
    assert_eq!(ids(&refs(&p, secs(11), secs(20)).assets), ["a2"]);
    assert_eq!(ids(&refs(&p, secs(9), r("19/2")).assets), ["a1", "a2"]);
    assert_eq!(ids(&refs(&p, secs(8), secs(9)).assets), ["a1"]);
    // The walk agrees with a frame inside the outgoing handle.
    let plan = eval_frame(&p, "tl1", r("21/2"), None).unwrap();
    assert!(plan.layers.iter().any(|l| l.item == "c1"));
}

/// Arch D47 review (design E): the range lists each transition this build does not draw (a
/// pack's) whose window meets it, once, so an export preflight refuses it; built-ins are left
/// out, and a range with none serialises as before (no `transitions` key).
#[test]
fn references_list_pack_transitions_in_range() {
    let clips = vec![
        clip("c1", secs(0), secs(0), secs(10)),
        clip("c2", secs(10), secs(10), secs(10)),
        clip("c3", secs(20), secs(20), secs(10)),
    ];
    let mut tl = timeline("tl1", vec![track("v1", TrackKind::Video, clips)]);
    let pack = |id: &str, a: &str, b: &str| {
        let mut t = crossfade(id, a, b, secs(2), fin_core::Curve::Linear);
        t.kind = fin_core::TransitionKindName::parse("@acme/fx:Wipe").unwrap();
        t
    };
    tl.tracks[0].transitions = vec![
        crossfade("tr1", "c1", "c2", secs(2), fin_core::Curve::Linear),
        pack("tr2", "c2", "c3"),
    ];
    let p = project_with(vec![tl]);
    let all = refs(&p, secs(0), secs(30));
    assert_eq!(
        serde_json::to_value(&all.transitions).unwrap(),
        serde_json::json!([{ "id": "tr2", "kind": "@acme/fx:Wipe", "between": ["c2", "c3"] }]),
        "the pack transition once, the built-in left out"
    );
    // Its window is [19, 21): a range ending at 19 or starting at 21 does not meet it.
    assert!(refs(&p, secs(0), secs(19)).transitions.is_empty());
    assert!(refs(&p, secs(21), secs(30)).transitions.is_empty());
    assert_eq!(refs(&p, r("41/2"), secs(30)).transitions.len(), 1);
    let none = serde_json::to_value(refs(&p, secs(0), secs(5))).unwrap();
    assert!(none.get("transitions").is_none(), "{none}");
    // Another bare kind this build does not draw (`swirl`) is listed too.
    let mut swirl = p.clone();
    swirl.timelines[0].tracks[0].transitions[1].kind =
        fin_core::TransitionKindName::parse("swirl").unwrap();
    assert_eq!(
        serde_json::to_value(refs(&swirl, secs(0), secs(30)).transitions).unwrap(),
        serde_json::json!([{ "id": "tr2", "kind": "swirl", "between": ["c2", "c3"] }]),
    );
    // Through a nested timeline: `tl2` holds the cuts, `tl1` shows it from 0 for 30 s.
    let mut inner = p.timelines[0].clone();
    inner.id = "tl2".into();
    let outer = timeline(
        "tl1",
        vec![track(
            "w1",
            TrackKind::Video,
            vec![nested("n1", "tl2", secs(0), secs(0), secs(30))],
        )],
    );
    let nested_p = project_with(vec![outer, inner]);
    assert_eq!(
        serde_json::to_value(refs(&nested_p, secs(0), secs(30)).transitions).unwrap(),
        serde_json::json!([{ "id": "tr2", "kind": "@acme/fx:Wipe", "between": ["c2", "c3"] }]),
    );
    assert!(refs(&nested_p, secs(0), secs(19)).transitions.is_empty());
}

/// Arch D47 review: an asset a transition's params name is an input of the range its window
/// meets (`assets`), for any kind, through nested timelines; not outside the window.
#[test]
fn references_include_transition_param_assets() {
    let clips = vec![
        clip("c1", secs(0), secs(0), secs(10)),
        clip("c2", secs(10), secs(10), secs(10)),
    ];
    let mut tl = timeline("tl1", vec![track("v1", TrackKind::Video, clips)]);
    let mut t = crossfade("tr1", "c1", "c2", secs(2), fin_core::Curve::Linear);
    t.kind = fin_core::TransitionKindName::parse("@acme/fx:Wipe").unwrap();
    t.params.insert("mask".into(), asset_value("a2"));
    tl.tracks[0].transitions = vec![t];
    let p = project_with(vec![tl]);
    assert_eq!(ids(&refs(&p, secs(0), secs(30)).assets), ["a1", "a2"]);
    assert_eq!(ids(&refs(&p, r("19/2"), secs(10)).assets), ["a1", "a2"]);
    assert_eq!(ids(&refs(&p, secs(0), secs(9)).assets), ["a1"]);
    assert_eq!(ids(&refs(&p, secs(11), secs(20)).assets), ["a1"]);
    let mut inner = p.timelines[0].clone();
    inner.id = "tl2".into();
    let outer = timeline(
        "tl1",
        vec![track(
            "w1",
            TrackKind::Video,
            vec![nested("n1", "tl2", secs(0), secs(0), secs(20))],
        )],
    );
    let nested_p = project_with(vec![outer, inner]);
    assert_eq!(
        ids(&refs(&nested_p, secs(0), secs(20)).assets),
        ["a1", "a2"]
    );
}

/// An audio track's crossfade is not drawn but sounds: the assets its params name are the
/// range's while its window meets it (the audio evaluator's range, mute and solo rules), and
/// not outside the window or on a track that does not sound.
#[test]
fn references_include_audio_transition_param_assets() {
    let mut p = project_with(Vec::new());
    media(&mut p, "a4");
    let clips = vec![
        Item::clip("c1", "a4", secs(0), secs(5), secs(10)),
        Item::clip("c2", "a4", secs(10), secs(5), secs(10)),
    ];
    let mut au = track("au1", TrackKind::Audio, clips);
    let mut t = crossfade("tr1", "c1", "c2", secs(2), fin_core::Curve::Linear);
    t.params.insert("asset".into(), asset_value("a2"));
    au.transitions = vec![t];
    p.timelines = vec![timeline("tl1", vec![au])];
    assert_eq!(ids(&refs(&p, secs(0), secs(20)).assets), ["a2", "a4"]);
    assert_eq!(ids(&refs(&p, r("19/2"), secs(10)).assets), ["a2", "a4"]);
    assert_eq!(ids(&refs(&p, secs(0), secs(9)).assets), ["a4"]);
    assert_eq!(ids(&refs(&p, secs(11), secs(20)).assets), ["a4"]);
    // A muted track, or one another track's solo silences, does not sound.
    let mut muted = p.clone();
    muted.timelines[0].tracks[0].mute = true;
    assert!(refs(&muted, secs(0), secs(20)).assets.is_empty());
    let mut soloed = p.clone();
    let mut other = track("au2", TrackKind::Audio, Vec::new());
    other.solo = true;
    soloed.timelines[0].tracks.push(other);
    assert!(refs(&soloed, secs(0), secs(20)).assets.is_empty());
}

/// Arch D47 re-check: a transition of a kind this build does not mix on an audio track (only
/// replay or an internal apply puts one there) is listed in `transitions` while its window
/// meets the range, by the audio evaluator's range, mute and solo rules, through nested
/// timelines, once however often it is met.
#[test]
fn references_list_audio_track_pack_transitions() {
    let mut p = project_with(Vec::new());
    media(&mut p, "a4");
    let clips = vec![
        Item::clip("c1", "a4", secs(0), secs(5), secs(10)),
        Item::clip("c2", "a4", secs(10), secs(5), secs(10)),
    ];
    let mut au = track("au1", TrackKind::Audio, clips);
    let mut t = crossfade("tr1", "c1", "c2", secs(2), fin_core::Curve::Linear);
    t.kind = fin_core::TransitionKindName::parse("@acme/fx:Whoosh").unwrap();
    au.transitions = vec![t];
    p.timelines = vec![timeline("tl1", vec![au])];
    let listed = serde_json::json!([
        { "id": "tr1", "kind": "@acme/fx:Whoosh", "between": ["c1", "c2"] }
    ]);
    for (from, to) in [
        (secs(0), secs(20)),
        (r("19/2"), secs(10)),
        (secs(9), r("21/2")),
    ] {
        let t = refs(&p, from, to).transitions;
        assert_eq!(serde_json::to_value(t).unwrap(), listed, "{from} to {to}");
    }
    assert!(refs(&p, secs(0), secs(9)).transitions.is_empty());
    assert!(refs(&p, secs(11), secs(20)).transitions.is_empty());
    // A built-in on the same cut is mixed: not listed.
    let mut builtin = p.clone();
    builtin.timelines[0].tracks[0].transitions[0].kind = fin_core::TransitionKind::Crossfade.into();
    assert!(refs(&builtin, secs(0), secs(20)).transitions.is_empty());
    // A muted track, or one another track's solo silences, does not sound.
    let mut muted = p.clone();
    muted.timelines[0].tracks[0].mute = true;
    assert!(refs(&muted, secs(0), secs(20)).transitions.is_empty());
    let mut soloed = p.clone();
    let mut other = track("au2", TrackKind::Audio, Vec::new());
    other.solo = true;
    soloed.timelines[0].tracks.push(other);
    assert!(refs(&soloed, secs(0), secs(20)).transitions.is_empty());
    // Through nested timelines: `tl2` holds the cut and is shown twice; listed once.
    let mut inner = p.timelines[0].clone();
    inner.id = "tl2".into();
    let outer = timeline(
        "tl1",
        vec![track(
            "w1",
            TrackKind::Video,
            vec![
                nested("n1", "tl2", secs(0), secs(0), secs(20)),
                nested("n2", "tl2", secs(20), secs(0), secs(20)),
            ],
        )],
    );
    let nested_p = project_with(vec![outer, inner]);
    let t = refs(&nested_p, secs(0), secs(40)).transitions;
    assert_eq!(serde_json::to_value(t).unwrap(), listed);
    assert!(refs(&nested_p, secs(0), secs(9)).transitions.is_empty());
}

#[test]
fn references_collect_mask_matte() {
    let mut p = project_with(Vec::new());
    let mut matte: Asset = p.assets["a2"].clone();
    matte.id = "m1".into();
    p.assets.insert("m1".into(), matte);
    let mask = |matte: &str| Mask {
        matte: matte.into(),
        feather: 0.0,
        choke: 0.0,
        invert: false,
    };
    let mut c1 = clip("c1", secs(0), secs(0), secs(5));
    c1.common.mask = Some(mask("m1"));
    // A matte that names no asset (an artifact reference) is not an input.
    let mut c2 = clip("c2", secs(5), secs(0), secs(5));
    c2.common.mask = Some(mask("art1"));
    p.timelines = vec![timeline(
        "tl1",
        vec![track("v1", TrackKind::Video, vec![c1, c2])],
    )];
    let all = refs(&p, secs(0), secs(10));
    assert_eq!(ids(&all.assets), ["a1", "m1"]);
    assert_eq!(all.items[0].assets, ["a1", "m1"]);
    assert_eq!(ids(&refs(&p, secs(5), secs(10)).assets), ["a1"]);
}

/// `item` with its `masks` set from JSON, as a record carries them.
fn with_masks(item: Item, masks: Value) -> Item {
    let mut v = serde_json::to_value(&item).unwrap();
    v["masks"] = masks;
    serde_json::from_value(v).unwrap()
}

fn track_mask(id: &str, track: &str) -> Value {
    serde_json::json!([{ "id": id, "source": { "kind": "track", "track": track, "channel": "alpha" } }])
}

#[test]
fn references_include_hidden_matte_track_items() {
    let mut p = project_with(Vec::new());
    media(&mut p, "a4");
    // c1 (0..2) reads muted t3, whose c3 (0..5) reads muted t4 in turn; c5 on t3 is never
    // under a reader, and c4 on t4 only while c3 reads it.
    let c1 = with_masks(
        clip("c1", secs(0), secs(0), secs(2)),
        track_mask("mk1", "t3"),
    );
    let c3 = with_masks(image("c3", "a2", secs(0), secs(5)), track_mask("mk2", "t4"));
    let c5 = image("c5", "a3", secs(8), secs(2));
    let mut t3 = track("t3", TrackKind::Video, vec![c3, c5]);
    t3.mute = true;
    let c4 = Item::clip("c4", "a4", secs(1), secs(0), secs(9));
    let mut t4 = track("t4", TrackKind::Video, vec![c4]);
    t4.mute = true;
    let filler = clip("c6", secs(0), secs(0), secs(10));
    p.timelines = vec![timeline(
        "tl1",
        vec![
            track("t1", TrackKind::Video, vec![c1]),
            t3,
            t4,
            track("t2", TrackKind::Video, vec![filler]),
        ],
    )];
    let first = refs(&p, secs(0), secs(2));
    assert_eq!(
        ids(&first.assets),
        ["a1", "a2", "a4"],
        "the matte tracks' items are inputs"
    );
    assert_eq!(
        item_ids(&first),
        ["c1", "c3", "c4", "c6"].map(String::from).into()
    );
    // Only while c1 reads it: before c4 starts, t4 adds nothing.
    assert_eq!(ids(&refs(&p, secs(0), secs(1)).assets), ["a1", "a2"]);
    // Past c1 no reader: hidden tracks stay out.
    let later = refs(&p, secs(2), secs(10));
    assert_eq!(ids(&later.assets), ["a1"]);
    assert_eq!(item_ids(&later), ["c6"].map(String::from).into());
    for (from, to) in [(secs(0), secs(10)), (secs(0), secs(2)), (secs(1), secs(3))] {
        let want = exhaustive(&p, "tl1", from, to, None);
        let got = refs(&p, from, to);
        assert_eq!(got.assets, want.assets, "[{from}, {to}): assets");
        assert_eq!(item_ids(&got), want.items, "[{from}, {to}): items");
    }
}

#[test]
fn references_keyframed_effect_and_slot_assets() {
    // The LUT switches from `l1` to `l2` at 5 s and to `l3` at 20 s (past the item's end:
    // never reached); the slot from `s1` to `s2` at 2 s. Keyframes on one time: the later wins.
    let lut = effect("fx1", "lut", &[("asset", asset_value("l0"))], true);
    let mut c1 = clip("c1", secs(0), secs(0), secs(10));
    c1.common.effects.push(lut);
    let off = effect("fx2", "lut", &[("asset", asset_value("off"))], false);
    c1.common.effects.push(off);
    let c1 = keyed(
        c1,
        "effects.fx1.asset",
        vec![
            kf(secs(0), asset_value("l1"), Interp::Hold),
            kf(secs(5), asset_value("lx"), Interp::Hold),
            kf(secs(5), asset_value("l2"), Interp::Hold),
            kf(secs(20), asset_value("l3"), Interp::Hold),
        ],
    );
    let mut g = Item::new(
        "g1",
        secs(10),
        secs(3),
        ItemBody::Graphic {
            asset: "a3".into(),
            slots: [("title".to_string(), asset_value("s0"))].into(),
            source_in: secs(0),
        },
    );
    g = keyed(
        g,
        "slots.title",
        vec![
            kf(secs(0), asset_value("s1"), Interp::Linear),
            kf(secs(2), asset_value("s2"), Interp::Linear),
        ],
    );
    let p = project_with(vec![timeline(
        "tl1",
        vec![track("v1", TrackKind::Video, vec![c1, g])],
    )]);
    assert_eq!(ids(&refs(&p, secs(0), secs(5)).assets), ["a1", "l1"]);
    assert_eq!(ids(&refs(&p, secs(4), secs(6)).assets), ["a1", "l1", "l2"]);
    assert_eq!(ids(&refs(&p, secs(6), secs(10)).assets), ["a1", "l2"]);
    assert_eq!(ids(&refs(&p, secs(10), secs(12)).assets), ["a3", "s1"]);
    assert_eq!(
        ids(&refs(&p, secs(11), secs(13)).assets),
        ["a3", "s1", "s2"]
    );
    let want = exhaustive(&p, "tl1", secs(0), secs(13), None).assets;
    assert_eq!(refs(&p, secs(0), secs(13)).assets, want);
}

/// A generator reads no asset of its own; the assets its params name, stored or keyframed
/// (`params.<name>`), are inputs (#314 re-check).
#[test]
fn references_keyframed_generator_param_assets() {
    let body: ItemBody = serde_json::from_value(serde_json::json!({
        "kind": "generator", "generator": "@acme/fx:noise",
        "params": { "matte": { "asset": "g0" }, "fill": { "asset": "f0" } }
    }))
    .unwrap();
    let g = keyed(
        Item::new("g1", secs(0), secs(10), body),
        "params.matte",
        vec![
            kf(secs(0), asset_value("g1"), Interp::Hold),
            kf(secs(5), asset_value("g2"), Interp::Hold),
        ],
    );
    let g = keyed(
        g,
        "params.extra",
        vec![kf(secs(8), asset_value("e1"), Interp::Hold)],
    );
    let p = project_with(vec![timeline(
        "tl1",
        vec![track("v1", TrackKind::Video, vec![g])],
    )]);
    assert_eq!(ids(&refs(&p, secs(0), secs(4)).assets), ["e1", "f0", "g1"]);
    assert_eq!(
        ids(&refs(&p, secs(4), secs(6)).assets),
        ["e1", "f0", "g1", "g2"]
    );
    assert_eq!(ids(&refs(&p, secs(6), secs(10)).assets), ["e1", "f0", "g2"]);
}

#[test]
fn references_include_sounded_assets() {
    // An audio track's clip is not drawn but the render mixes it; a muted track is neither.
    let mut p = project_with(Vec::new());
    media(&mut p, "a4");
    media(&mut p, "a5");
    let mut muted = track(
        "v2",
        TrackKind::Video,
        vec![Item::clip("c3", "a5", secs(0), secs(0), secs(5))],
    );
    muted.mute = true;
    p.timelines = vec![timeline(
        "tl1",
        vec![
            track(
                "v1",
                TrackKind::Video,
                vec![clip("c1", secs(0), secs(0), secs(5))],
            ),
            track(
                "au1",
                TrackKind::Audio,
                vec![Item::clip("c2", "a4", secs(1), secs(0), secs(2))],
            ),
            muted,
        ],
    )];
    let all = refs(&p, secs(0), secs(5));
    assert_eq!(ids(&all.assets), ["a1", "a4"]);
    assert_eq!(item_ids(&all).into_iter().collect::<Vec<_>>(), ["c1", "c2"]);
    assert_eq!(ids(&refs(&p, secs(3), secs(5)).assets), ["a1"]);
}

// ---- captions --------------------------------------------------------------------------------

fn sha(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

fn pin(family: &str, weight: u16, italic: bool, sha256: &str, scripts: &[&str]) -> FontPin {
    FontPin {
        family: family.into(),
        weight,
        italic,
        face: 0,
        sha256: sha256.into(),
        size: 10,
        format: FontFormat::Ttf,
        scripts: scripts.iter().map(|s| (*s).to_string()).collect(),
        source: FontSource::Catalog {
            entry: family.to_lowercase().replace(' ', "-"),
            style: weight.to_string(),
            catalog: "2026.11.1".into(),
        },
    }
}

/// Counts the requests it measures.
struct Counting {
    inner: FakeMeasurer,
    calls: AtomicUsize,
}

impl TextMeasurer for Counting {
    fn measure(&self, req: &TextRequest) -> Result<Measured, CoreError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.inner.measure(req)
    }

    fn fingerprint(&self) -> String {
        self.inner.fingerprint()
    }
}

/// `cap1` (Latin, the style's pinned face `a`), `cap2` (Arabic, a fallback face `c`), `cap3`
/// (a style with no pin) in `[0, 30)`, and `cap4` past the range, on a 60 s clip.
fn captioned() -> Project {
    let mut p = project_with(Vec::new());
    let bold = &preset("preset:bold").unwrap().text;
    let primary = pin(&bold.family, bold.weight, bold.italic, &sha('a'), &["Latn"]);
    p.fonts.pins.insert(
        font_key(&primary.family, primary.weight, primary.italic),
        primary,
    );
    let arabic = pin("Noto Sans Arabic", bold.weight, false, &sha('c'), &["Arab"]);
    let arabic_key = font_key(&arabic.family, arabic.weight, arabic.italic);
    p.fonts.pins.insert(arabic_key.clone(), arabic);
    p.fonts.fallback.push(arabic_key);
    let mut cap3 = caption("cap3", secs(20), secs(5), &[("Hi", "0", "1")]);
    if let ItemBody::Caption { block } = &mut cap3.body {
        block
            .overrides
            .insert("text.weight".into(), ParamValue::Number(100.0));
    }
    let caps = vec![
        caption(
            "cap1",
            secs(0),
            secs(5),
            &[("Hi", "0", "1"), ("there", "1", "2")],
        ),
        caption("cap2", secs(10), secs(5), &[("مرحبا", "0", "1")]),
        cap3,
        caption("cap4", secs(40), secs(5), &[("Late", "0", "1")]),
    ];
    p.timelines = vec![timeline(
        "tl1",
        vec![
            track(
                "v1",
                TrackKind::Video,
                vec![clip("c1", secs(0), secs(0), secs(60))],
            ),
            track("t1", TrackKind::Caption, caps),
        ],
    )];
    p
}

#[test]
fn references_unmeasured_caption_keys() {
    let p = captioned();
    let m = Counting {
        inner: FakeMeasurer::lacking(&[&sha('c')]),
        calls: AtomicUsize::new(0),
    };
    let got = references(&p, "tl1", secs(0), secs(30), Some(&m)).unwrap();
    // Each block measured once, however many frames it spans; the unpinned one never asks.
    assert_eq!(m.calls.load(Ordering::Relaxed), 2);
    let arabic_key = p.fonts.fallback[0].clone();
    let rows: Vec<(&str, UnmeasuredReason, Vec<String>)> = got
        .unmeasured
        .iter()
        .map(|u| (u.item.as_str(), u.reason, u.keys.clone()))
        .collect();
    let bold = &preset("preset:bold").unwrap().text;
    assert_eq!(
        rows,
        [
            ("cap2", UnmeasuredReason::FontMissing, vec![arabic_key]),
            (
                "cap3",
                UnmeasuredReason::FontUnpinned,
                vec![
                    font_key(&bold.family, 100, bold.italic),
                    "script:Latn".into()
                ]
            ),
        ]
    );
    // The fonts the blocks' requests name, measured or not.
    assert_eq!(ids(&got.fonts), [sha('a'), sha('c')]);
    // Against every frame of the range with the same measurer.
    let want = exhaustive(&p, "tl1", secs(0), secs(30), Some(&m));
    assert_eq!(reported(&got), want.unmeasured);
    assert_eq!(got.assets, want.assets);

    // Without a measurer every caption in the range is `noMeasurer`, with no keys.
    let none = references(&p, "tl1", secs(0), secs(30), None).unwrap();
    let rows: Vec<(&str, UnmeasuredReason, usize)> = none
        .unmeasured
        .iter()
        .map(|u| (u.item.as_str(), u.reason, u.keys.len()))
        .collect();
    let nm = UnmeasuredReason::NoMeasurer;
    assert_eq!(rows, [("cap1", nm, 0), ("cap2", nm, 0), ("cap3", nm, 0)]);
    assert_eq!(ids(&none.fonts), [sha('a'), sha('c')]);
}

#[test]
fn references_empty_range_refused() {
    let p = captioned();
    for (from, to) in [(secs(5), secs(5)), (secs(6), secs(5)), (secs(-1), secs(5))] {
        let e = references(&p, "tl1", from, to, None).unwrap_err();
        assert_eq!(e.code, "INVALID_RANGE", "[{from}, {to})");
        assert_eq!(e.details["timeline"], "tl1");
    }
    let e = references(&p, "nope", secs(0), secs(5), None).unwrap_err();
    assert_eq!(e.code, "NOT_FOUND");
}

/// `tl1` holds `outer` one-second nested items over `tl2`, which holds 1,000 images of 1/1000 s
/// each over `[0, 1)`: the walk meets `outer × 1000` items inside nested timelines.
fn fan_out(outer: i64) -> Project {
    let shown = (0..outer)
        .map(|i| nested(&format!("n{i}"), "tl2", secs(i), secs(0), secs(1)))
        .collect();
    let ms = |n: i64| Rational::new(n, 1000).unwrap();
    let tiles = (0..1000)
        .map(|i| image(&format!("i{i}"), "a2", ms(i), ms(1)))
        .collect();
    project_with(vec![
        timeline("tl1", vec![track("v1", TrackKind::Video, shown)]),
        timeline("tl2", vec![track("w1", TrackKind::Video, tiles)]),
    ])
}

#[test]
fn references_nested_visits_capped() {
    // 1,000 × 1,000 visits is the cap itself: allowed.
    let ok = fan_out(1000);
    let end = secs(1000);
    assert_eq!(
        ids(&references(&ok, "tl1", secs(0), end, None).unwrap().assets),
        ["a2"]
    );
    // One more nested item passes it: refused with the cap in the details.
    let big = fan_out(1001);
    let e = references(&big, "tl1", secs(0), secs(1001), None).unwrap_err();
    assert_eq!(e.code, "NESTED_TOO_LARGE");
    assert_eq!(e.details["max"], 1_000_000);
}

// ---- the mask list's facts for an export preflight (arch D47, #314) ----------------------------

fn shape_entry(id: &str) -> Value {
    serde_json::json!({ "id": id, "source": { "kind": "shape", "shape": "rect", "center": [0.5, 0.5], "size": [1.0, 1.0] } })
}

fn track_entry(id: &str, track: &str) -> Value {
    serde_json::json!({ "id": id, "source": { "kind": "track", "track": track, "channel": "alpha" } })
}

fn hidden(id: &str, items: Vec<Item>) -> fin_core::Track {
    let mut t = track(id, TrackKind::Video, items);
    t.mute = true;
    t
}

fn read(r: &RangeRefs, item: &str, track: &str) -> Option<(String, Vec<String>)> {
    r.mattes
        .iter()
        .find(|m| m.item == item && m.track == track)
        .map(|m| (m.mask.clone(), m.items.clone()))
}

/// Each item's enabled list entries (the plan's, in order) with their matte or track; each
/// track a folded list reads (hidden or drawn) with the items it holds over the reader's part
/// of the range, through nested matte tracks.
#[test]
fn references_list_mask_entries_and_track_reads() {
    let mut p = project_with(Vec::new());
    let masks = serde_json::json!([
        shape_entry("mk0"),
        { "id": "mk1", "source": { "kind": "matte", "matte": "m1" } },
        track_entry("mk2", "t3"),
        { "id": "mk3", "source": { "kind": "matte", "matte": "m2" }, "enabled": false },
        track_entry("mk4", "t2")
    ]);
    let c1 = with_masks(clip("c1", secs(0), secs(0), secs(2)), masks);
    let c3 = with_masks(image("c3", "a2", secs(0), secs(5)), track_mask("mk5", "t4"));
    let c4 = Item::clip("c4", "a1", secs(1), secs(0), secs(9));
    let c6 = clip("c6", secs(0), secs(0), secs(10));
    let c7 = clip("c7", secs(5), secs(0), secs(5));
    p.timelines = vec![timeline(
        "tl1",
        vec![
            track("t1", TrackKind::Video, vec![c1]),
            hidden("t3", vec![c3]),
            hidden("t4", vec![c4]),
            track("t2", TrackKind::Video, vec![c6, c7]),
        ],
    )];
    let r = refs(&p, secs(0), secs(10));
    let c1 = r.items.iter().find(|i| i.item == "c1").unwrap();
    assert_eq!(
        serde_json::to_value(&c1.masks).unwrap(),
        serde_json::json!([
            { "mask": "mk0" },
            { "mask": "mk1", "matte": "m1" },
            { "mask": "mk2", "track": "t3" },
            { "mask": "mk4", "track": "t2" }
        ])
    );
    assert_eq!(
        read(&r, "c1", "t3"),
        Some(("mk2".into(), vec!["c3".into()]))
    );
    assert_eq!(
        read(&r, "c3", "t4"),
        Some(("mk5".into(), vec!["c4".into()]))
    );
    // A drawn track read: only its items under the reader (c7 starts after c1 ends).
    assert_eq!(
        read(&r, "c1", "t2"),
        Some(("mk4".into(), vec!["c6".into()]))
    );
    assert_eq!(r.composites, 3);
    // Before c4 starts, t4 holds nothing under c3.
    let early = refs(&p, secs(0), secs(1));
    assert_eq!(read(&early, "c3", "t4"), Some(("mk5".into(), vec![])));
    // Past c1 nothing is read.
    let later = refs(&p, secs(2), secs(10));
    assert!(
        later.mattes.is_empty() && later.composites == 0,
        "{later:?}"
    );
    // A range without masks keeps its bytes.
    let bare = serde_json::to_value(refs(
        &project_with(vec![timeline(
            "tl1",
            vec![track(
                "t1",
                TrackKind::Video,
                vec![clip("c1", secs(0), secs(0), secs(2))],
            )],
        )]),
        secs(0),
        secs(2),
    ))
    .unwrap();
    assert!(
        bare.get("mattes").is_none() && bare.get("composites").is_none(),
        "{bare}"
    );
    assert!(bare["items"][0].get("masks").is_none(), "{bare}");
}

/// The most composites any instant of the range makes, as the compositor counts a frame's:
/// one a track an instance reads (two readers share it, a nested instance has its own), the
/// tracks a matte track's layers read too, none for a list past 16 entries.
#[test]
fn references_count_the_peak_composites() {
    let mut p = project_with(Vec::new());
    // r1..r3 read t3, t4, t5 over 0..4; r4 reads t3 too (shared) over 2..6; r5 reads t6 over
    // 5..8, after r1..r3 end.
    let reader = |id: &str, track: &str, start: i64, d: i64| {
        with_masks(
            clip(id, secs(start), secs(0), secs(d)),
            track_mask(&format!("{id}m"), track),
        )
    };
    let mattes: Vec<_> = ["t3", "t4", "t5", "t6"]
        .into_iter()
        .map(|t| hidden(t, vec![clip(&format!("{t}c"), secs(0), secs(0), secs(10))]))
        .collect();
    let mut tracks = vec![
        track(
            "v1",
            TrackKind::Video,
            vec![reader("r1", "t3", 0, 4), reader("r5", "t6", 5, 3)],
        ),
        track("v2", TrackKind::Video, vec![reader("r2", "t4", 0, 4)]),
        track("v3", TrackKind::Video, vec![reader("r3", "t5", 0, 4)]),
        track("v4", TrackKind::Video, vec![reader("r4", "t3", 2, 4)]),
    ];
    tracks.extend(mattes);
    p.timelines = vec![timeline("tl1", tracks)];
    assert_eq!(refs(&p, secs(0), secs(10)).composites, 3);
    assert_eq!(
        refs(&p, secs(4), secs(10)).composites,
        2,
        "r4 and r5 meet over 5..6"
    );
    // t3's layer reads t7: one more wherever t3 is made.
    let t7 = hidden("t7", vec![clip("t7c", secs(0), secs(0), secs(10))]);
    let tl = &mut p.timelines[0];
    let t3 = tl.tracks.iter_mut().find(|t| t.id == "t3").unwrap();
    t3.items[0] = with_masks(t3.items[0].clone(), track_mask("t3m", "t7"));
    tl.tracks.push(t7);
    assert_eq!(refs(&p, secs(0), secs(10)).composites, 4);
    // A list past 16 entries is not folded: its tracks make no composite and are not read.
    let mut over: Vec<Value> = (0..16).map(|i| shape_entry(&format!("s{i}"))).collect();
    over.push(track_entry("big", "t5"));
    let tl = &mut p.timelines[0];
    let v3 = tl.tracks.iter_mut().find(|t| t.id == "v3").unwrap();
    v3.items[0] = with_masks(clip("r3", secs(0), secs(0), secs(4)), Value::Array(over));
    let r = refs(&p, secs(0), secs(10));
    assert_eq!(r.composites, 3);
    assert!(read(&r, "r3", "t5").is_none(), "{:?}", r.mattes);
    assert_eq!(
        r.items.iter().find(|i| i.item == "r3").unwrap().masks.len(),
        17
    );
}

/// A nested timeline is an instance of its own: its reads of a track id the outer timeline
/// also reads are separate composites, at the nested item's place in the outer time.
#[test]
fn references_count_a_nested_instances_composites() {
    let mut p = project_with(Vec::new());
    let reads = |id: &str, start: i64| {
        with_masks(
            clip(id, secs(start), secs(0), secs(2)),
            track_mask(&format!("{id}m"), "t3"),
        )
    };
    let matte = || hidden("t3", vec![clip("t3c", secs(0), secs(0), secs(20))]);
    // Inside n1 the reader sits at 10..12 of tl2; n1 starts at 0 with sourceIn 10, so at 0..2.
    let inner = timeline(
        "tl2",
        vec![
            track("w1", TrackKind::Video, vec![reads("in1", 10)]),
            matte(),
        ],
    );
    let outer = timeline(
        "tl1",
        vec![
            track("v1", TrackKind::Video, vec![reads("out1", 1)]),
            track(
                "v2",
                TrackKind::Video,
                vec![nested("n1", "tl2", secs(0), secs(10), secs(5))],
            ),
            matte(),
        ],
    );
    p.timelines = vec![outer, inner];
    assert_eq!(refs(&p, secs(0), secs(5)).composites, 2);
    // Moved past the outer reader, they never meet.
    p.timelines[0].tracks[1].items[0] = nested("n1", "tl2", secs(3), secs(10), secs(2));
    assert_eq!(refs(&p, secs(0), secs(5)).composites, 1);
}

fn graphic(id: &str, start: Rational, duration: Rational) -> Item {
    Item::new(
        id,
        start,
        duration,
        ItemBody::Graphic {
            asset: "t1".into(),
            slots: Default::default(),
            source_in: Rational::zero(),
        },
    )
}

fn vec2(v: f64) -> ParamValue {
    ParamValue::Vec2([v, -v])
}

/// 6E Task 19: a Lottie graphic's raster bound is the supremum of its larger `|scale|` over the
/// span the range shows, a bézier overshoot included, the largest over its nested visits, in
/// its own timeline's resolution; no other item has one.
#[test]
fn references_bound_a_graphics_scale() {
    let ease = Interp::Bezier {
        x1: 0.3,
        y1: 3.0,
        x2: 0.7,
        y2: 1.0,
    };
    // `g1` 0–4 s: scale 1 → 2 over 0–2 s with an overshoot to 130/49, then 2 held.
    let g1 = keyed(
        graphic("g1", secs(0), secs(4)),
        "transform.scale",
        vec![
            kf(secs(0), vec2(1.0), ease),
            kf(secs(2), vec2(2.0), Interp::Linear),
        ],
    );
    let mut inner = timeline("tl2", vec![track("w1", TrackKind::Video, vec![g1])]);
    inner.resolution = fin_core::Resolution {
        width: 640,
        height: 360,
    };
    let mut static_g = graphic("g2", secs(0), secs(4));
    static_g.common.transform.scale = [0.5, -3.0];
    let p = project_with(vec![
        timeline(
            "tl1",
            vec![
                track(
                    "v1",
                    TrackKind::Video,
                    vec![nested("n1", "tl2", secs(0), secs(3), secs(1))],
                ),
                track(
                    "v2",
                    TrackKind::Video,
                    vec![static_g, clip("c1", secs(0), secs(0), secs(4))],
                ),
                track(
                    "v3",
                    TrackKind::Video,
                    vec![nested("n2", "tl2", secs(0), secs(0), secs(4))],
                ),
            ],
        ),
        inner,
    ]);
    let r = refs(&p, secs(0), secs(4));
    let raster = |id: &str| r.items.iter().find(|i| i.item == id).unwrap().raster;
    let g1 = raster("g1").expect("a graphic has a bound");
    // `n1` shows only the held 2 (inner 3–4 s); `n2` the overshoot: the larger is kept.
    assert_eq!(g1.scale, (130.0f64 / 49.0 * 1e6).ceil() as u64);
    assert_eq!((g1.resolution.width, g1.resolution.height), (640, 360));
    // On the nested timeline; `g2` on the root.
    assert!(g1.nested && !raster("g2").unwrap().nested);
    assert_eq!(raster("g2").unwrap().scale, 3_000_000);
    assert!(raster("c1").is_none() && raster("n1").is_none());
    // Ranges without a graphic keep their bytes: no `raster` key.
    let plain = refs(
        &project_with(vec![timeline(
            "tl1",
            vec![track(
                "v1",
                TrackKind::Video,
                vec![clip("c1", secs(0), secs(0), secs(4))],
            )],
        )]),
        secs(0),
        secs(4),
    );
    assert!(!serde_json::to_string(&plain).unwrap().contains("raster"));
}
