//! The determinism corpus (plan 4C Task 17, spec §5.4): frame and audio plans of the projects
//! in `eval_corpus/projects/`, hashed as BLAKE3 of their compact JSON and compared with
//! `eval_corpus/expected.json` on every OS and on wasm32 (`wasm32-wasip1` under
//! `wasmtime --dir .`).
//!
//! The files are read relative to the package directory (where `cargo test` runs), so the
//! wasm runner needs only `--dir .`. `FIN_EVAL_CORPUS_BLESS=1` rewrites `expected.json`
//! (natively) after review, and is refused when `CI` is set; a mismatch prints the first
//! differing plan.
// Some tests here pin the real schema's bytes and are off in the test-only skew builds (#317),
// which leaves their helpers unused there.
#![cfg_attr(
    any(feature = "test-skew-additive", feature = "test-skew-breaking"),
    allow(unused_imports, dead_code)
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use fin_core::eval::{AudioPlan, FramePlan, Layer, eval_audio, eval_frame};
use fin_core::layout::TextMeasurer;
use fin_core::layout::testing::FakeMeasurer;
use fin_core::params::{ParamType, Scope, specs};
use fin_core::{Curve, Interp, Item, ItemBody, Project, Rational, Timeline, upcast_snapshot};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const DIR: &str = "tests/eval_corpus";

/// Fixed advances (`layout::testing`), so the corpus pins plan shapes, not a font engine.
static FAKE: FakeMeasurer = FakeMeasurer {
    missing: Vec::new(),
};

/// One corpus file: a project and the times and ranges evaluated on `timeline`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Case {
    #[allow(dead_code)]
    what: String,
    timeline: String,
    /// Evaluate frames with [`FakeMeasurer`] instead of no measurer.
    #[serde(default)]
    measurer: bool,
    /// Whether some caption layer of the case's frames has a layout. Required on every case
    /// with a measurer and checked both ways, so the case says what its plans hold (captions are
    /// measured once their faces resolve to pins, plan 4C Task 20).
    #[serde(default)]
    requires_measured_caption: Option<bool>,
    frames: Vec<Rational>,
    audio: Vec<[Rational; 2]>,
    project: Value,
}

/// One line of `expected.json`: a frame (`t`) or an audio range (`range`) of a case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    case: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    t: Option<Rational>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    range: Option<[Rational; 2]>,
    blake3: String,
}

impl Entry {
    fn key(&self) -> String {
        match (&self.t, &self.range) {
            (Some(t), _) => format!("{} t={t}", self.case),
            (_, Some([a, b])) => format!("{} range={a}..{b}", self.case),
            _ => format!("{} ?", self.case),
        }
    }
}

/// Every corpus file, by name (sorted), with its project read through the snapshot upcaster.
fn cases() -> Vec<(String, Case, Project)> {
    let dir = Path::new(DIR).join("projects");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e} (wasm runners need --dir .)", dir.display()))
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let text = std::fs::read_to_string(dir.join(&name)).unwrap();
            let case: Case = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let project =
                upcast_snapshot(case.project.clone()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let id = name.trim_end_matches(".json").to_string();
            (id, case, project)
        })
        .collect()
}

fn hash(plan: &impl Serialize) -> (String, String) {
    let json = serde_json::to_string(plan).unwrap();
    (blake3::hash(json.as_bytes()).to_hex().to_string(), json)
}

/// Every plan of the corpus: its entry and its compact JSON, in file then list order (frames,
/// then audio ranges).
fn computed() -> Vec<(Entry, String)> {
    let mut out = Vec::new();
    for (id, case, project) in cases() {
        let m: Option<&dyn TextMeasurer> = case.measurer.then_some(&FAKE);
        for &t in &case.frames {
            let plan = eval_frame(&project, &case.timeline, t, m)
                .unwrap_or_else(|e| panic!("{id} t={t}: {e:?}"));
            let (blake3, json) = hash(&plan);
            let entry = Entry {
                case: id.clone(),
                t: Some(t),
                range: None,
                blake3,
            };
            out.push((entry, json));
        }
        for &[from, to] in &case.audio {
            let plan = eval_audio(&project, &case.timeline, from, to)
                .unwrap_or_else(|e| panic!("{id} {from}..{to}: {e:?}"));
            let (blake3, json) = hash(&plan);
            let entry = Entry {
                case: id.clone(),
                t: None,
                range: Some([from, to]),
                blake3,
            };
            out.push((entry, json));
        }
    }
    out
}

fn bless() -> bool {
    let bless = std::env::var("FIN_EVAL_CORPUS_BLESS").is_ok_and(|v| v == "1");
    assert!(
        !(bless && std::env::var_os("CI").is_some()),
        "FIN_EVAL_CORPUS_BLESS is refused under CI: bless locally after review and commit"
    );
    bless
}

/// The cross-machine check: every plan hash equals the committed one.
#[test]
fn corpus_plans_match_expected() {
    let plans = computed();
    let entries: Vec<Entry> = plans.iter().map(|(e, _)| e.clone()).collect();
    let path = Path::new(DIR).join("expected.json");
    if bless() {
        let text = serde_json::to_string_pretty(&entries).unwrap() + "\n";
        std::fs::write(&path, text).unwrap();
        return;
    }
    // One line per plan, for comparing runs across machines (`--nocapture`).
    for (e, _) in &plans {
        println!("{} {}", e.key(), e.blake3);
    }
    let expected: Vec<Entry> =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let want: BTreeMap<String, &str> = expected
        .iter()
        .map(|e| (e.key(), e.blake3.as_str()))
        .collect();
    assert_eq!(want.len(), expected.len(), "expected.json repeats a plan");
    for (e, json) in &plans {
        let key = e.key();
        if want.get(&key) != Some(&e.blake3.as_str()) {
            let pretty =
                serde_json::to_string_pretty(&serde_json::from_str::<Value>(json).unwrap())
                    .unwrap();
            panic!(
                "{key}: expected {:?}, computed {}; {} plans computed, {} expected.\n\
                 The plan:\n{pretty}\n\
                 Rerun with FIN_EVAL_CORPUS_BLESS=1 after review.",
                want.get(&key),
                e.blake3,
                plans.len(),
                expected.len()
            );
        }
    }
    let computed: BTreeSet<String> = plans.iter().map(|(e, _)| e.key()).collect();
    let stale: Vec<&String> = want.keys().filter(|k| !computed.contains(*k)).collect();
    assert!(
        stale.is_empty(),
        "expected.json lists plans the corpus no longer has: {stale:?}"
    );
}

/// The corpus files are model JSON exactly: a field the model does not know (dropped on read)
/// or one at its default (omitted on write) would make the file say something the plan does
/// not.
#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn corpus_projects_round_trip() {
    for (id, case, project) in cases() {
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            case.project,
            "{id}: the project does not round-trip"
        );
    }
}

/// Every item of a timeline, nested ones included (each timeline once).
fn items(p: &Project) -> impl Iterator<Item = (&Timeline, &Item)> {
    p.timelines.iter().flat_map(|tl| {
        tl.tracks
            .iter()
            .flat_map(move |t| t.items.iter().map(move |i| (tl, i)))
    })
}

fn is_bezier(kfs: &[fin_core::Keyframe]) -> bool {
    kfs.iter()
        .any(|k| matches!(k.interp, Interp::Bezier { .. }))
}

/// The corpus covers what plan 4C Task 17 lists: bézier keyframes on every animatable number,
/// `vec2` and colour path (items, effects and graphic slots), transitions with both curves,
/// the three speeds, nesting two deep, an adjustment layer, masks, captions with a measurer
/// and audio ranges. Audio effects' numbers count too: they reach the audio plan as segments
/// (plan 6C Task 6).
#[test]
fn corpus_covers_the_plan() {
    let cases = cases();
    let mut keyed: BTreeSet<String> = BTreeSet::new();
    let mut curves = BTreeSet::new();
    let mut speeds = BTreeSet::new();
    let (mut depth2, mut adjustment, mut mask, mut captions, mut audio) =
        (false, false, false, false, false);
    for (_, case, p) in &cases {
        audio |= !case.audio.is_empty();
        for (tl, item) in items(p) {
            for (path, kfs) in &item.common.keyframes {
                if !is_bezier(kfs) {
                    continue;
                }
                // Registry form: `effects.<fx>.<param>` is `<kind>.<param>`; a slot is keyed
                // by its template's slot kind; a mask list entry's `masks.<mk>.<param>` is
                // `masks.<id>.<param>` (arch D47).
                let name = match path.split_once('.') {
                    Some(("effects", rest)) => {
                        let (fx, param) = rest.split_once('.').unwrap();
                        let e = item.common.effects.iter().find(|e| e.id == fx).unwrap();
                        format!("{}.{param}", e.kind)
                    }
                    Some(("slots", slot)) => {
                        let ItemBody::Graphic { asset, .. } = &item.body else {
                            panic!("slot keyframes on a non-graphic")
                        };
                        let lottie = p.assets[asset].lottie.as_ref().unwrap();
                        let s = lottie.slots.iter().find(|s| s.id == slot).unwrap();
                        format!("slots.<{}>", s.kind)
                    }
                    Some(("masks", rest)) => {
                        let (mk, param) = rest.split_once('.').unwrap();
                        assert!(item.common.masks.iter().any(|m| m.id == mk), "{path}");
                        format!("masks.<id>.{param}")
                    }
                    _ => path.clone(),
                };
                keyed.insert(name);
            }
            match &item.body {
                ItemBody::Clip { speed, .. } => {
                    speeds.insert(speed.to_string());
                }
                ItemBody::Adjustment {} => adjustment = true,
                ItemBody::Caption { .. } => captions |= case.measurer,
                ItemBody::Nested { timeline, .. } => {
                    let inner = p.timelines.iter().find(|t| &t.id == timeline).unwrap();
                    depth2 |= tl.id != *timeline
                        && inner
                            .tracks
                            .iter()
                            .flat_map(|t| &t.items)
                            .any(|i| matches!(i.body, ItemBody::Nested { .. }));
                }
                _ => {}
            }
            mask |= item.common.mask.is_some();
        }
        for t in p.timelines.iter().flat_map(|tl| &tl.tracks) {
            curves.extend(t.transitions.iter().map(|tr| format!("{:?}", tr.curve)));
        }
    }
    let mut want: BTreeSet<String> = BTreeSet::new();
    for s in specs() {
        let numeric = matches!(
            s.ty,
            ParamType::Number { .. } | ParamType::Vec2 { .. } | ParamType::Color
        );
        if !(s.animatable && numeric) {
            continue;
        }
        match s.scope {
            Scope::Item { .. } if s.path == "slots.<id>" => {
                let kind = if s.ty == ParamType::Color {
                    "color"
                } else {
                    "number"
                };
                want.insert(format!("slots.<{kind}>"));
            }
            Scope::Item { .. } | Scope::Effect { .. } => {
                want.insert(s.path.to_string());
            }
            _ => panic!("{}: an animatable path outside items and effects", s.path),
        }
    }
    let missing: Vec<&String> = want.difference(&keyed).collect();
    assert!(missing.is_empty(), "no bézier keyframes on {missing:?}");
    let both = [Curve::Linear, Curve::EqualPower].map(|c| format!("{c:?}"));
    assert_eq!(curves, BTreeSet::from(both));
    for s in ["1/2", "3/2", "30000/1001"] {
        assert!(speeds.contains(s), "no clip at speed {s}");
    }
    assert!(depth2 && adjustment && mask && captions && audio);
    assert!(
        (15..=25).contains(&cases.len()),
        "{} cases (the plan asks for about 20)",
        cases.len()
    );
}

/// Plan 6C Task 6: the audio-effects case is pinned (its rows are in `expected.json`, one per
/// range, compared by [`corpus_plans_match_expected`]) and its plans carry what it is for:
/// effects of all four kinds, keyframed numbers cut into several segments, and effects of an
/// item inside a nested timeline.
#[test]
fn corpus_21_hash() {
    const CASE: &str = "21-audio-effects";
    let (_, case, project) = cases()
        .into_iter()
        .find(|(id, ..)| id == CASE)
        .expect("the audio-effects corpus case");
    let expected: Vec<Entry> = serde_json::from_str(
        &std::fs::read_to_string(Path::new(DIR).join("expected.json")).unwrap(),
    )
    .unwrap();
    let rows = expected.iter().filter(|e| e.case == CASE).count();
    assert!(!case.audio.is_empty());
    assert_eq!(rows, case.frames.len() + case.audio.len());
    let (mut kinds, mut cut, mut nested) = (BTreeSet::new(), false, false);
    for &[from, to] in &case.audio {
        let plan = eval_audio(&project, &case.timeline, from, to).unwrap();
        for item in &plan.items {
            for e in &item.effects {
                kinds.insert(e.kind.clone());
                cut |= e.numbers.values().any(|s| s.len() > 1);
                nested |= !item.via.is_empty();
            }
        }
    }
    let want = ["compressor", "deEsser", "eq", "gate"].map(String::from);
    assert_eq!(kinds, BTreeSet::from(want));
    assert!(cut && nested, "cut segments {cut}, nested effects {nested}");
}

/// Every layer of a frame plan, children (adjustment and nested groups) included.
fn layers(plan: &FramePlan) -> Vec<&Layer> {
    fn walk<'a>(ls: &'a [Layer], out: &mut Vec<&'a Layer>) {
        for l in ls {
            out.push(l);
            walk(l.children.as_deref().unwrap_or_default(), out);
        }
    }
    let mut out = Vec::new();
    walk(&plan.layers, &mut out);
    out
}

/// A case with a measurer says whether its captions are measured, and its plans agree: once
/// a measurer lays captions out (Task 20) at least one caption plan has a layout.
#[test]
fn measured_caption_flag_matches_the_plans() {
    let mut declared = false;
    for (id, case, project) in cases() {
        let Some(want) = case.requires_measured_caption else {
            assert!(
                !case.measurer,
                "{id}: a measurer case must set requiresMeasuredCaption"
            );
            continue;
        };
        assert!(
            case.measurer,
            "{id}: requiresMeasuredCaption without a measurer"
        );
        declared = true;
        let mut captions = 0;
        let mut measured = false;
        for &t in &case.frames {
            let plan = eval_frame(&project, &case.timeline, t, Some(&FAKE)).unwrap();
            for c in layers(&plan).into_iter().filter_map(|l| l.caption.as_ref()) {
                captions += 1;
                measured |= c.layout.is_some();
            }
        }
        assert!(captions > 0, "{id}: no caption plans");
        assert_eq!(
            measured,
            want,
            "{id}: requiresMeasuredCaption is {want} but a caption layout is {}",
            if measured { "present" } else { "absent" }
        );
    }
    assert!(declared, "no corpus case declares requiresMeasuredCaption");
}

/// The audio ranges test clipping: in every case with ranges over sounding items (a range
/// over a silent timeline only checks the empty plan), some range starts or ends strictly
/// inside a gain segment of the whole timeline's plan, and every range's plan keeps the whole
/// plan's gain and pan segments that meet each item's span, uncut (audit RENDER-9).
#[test]
fn audio_ranges_keep_whole_segments() {
    let whole = |p: &Project, tl: &str| -> AudioPlan {
        eval_audio(p, tl, Rational::zero(), Rational::from_int(1_000_000)).unwrap()
    };
    let mut cases_with_audio = 0;
    for (id, case, project) in cases() {
        let full = whole(&project, &case.timeline);
        if case.audio.is_empty() || full.items.is_empty() {
            continue;
        }
        cases_with_audio += 1;
        let mut cut = false;
        for &[from, to] in &case.audio {
            let plan = eval_audio(&project, &case.timeline, from, to).unwrap();
            for part in &plan.items {
                let key = (&part.item, &part.track, &part.via);
                let item = (full.items.iter())
                    .find(|i| (&i.item, &i.track, &i.via) == key)
                    .unwrap_or_else(|| panic!("{id} {from}..{to}: {} not in the whole", part.item));
                let meets = |a: Rational, b: Rational| a < part.to && part.from < b;
                let gain: Vec<_> = (item.gain.iter())
                    .filter(|s| meets(s.from, s.to))
                    .cloned()
                    .collect();
                let pan: Vec<_> = (item.pan.iter())
                    .filter(|s| meets(s.from, s.to))
                    .cloned()
                    .collect();
                let what = format!("{id} {from}..{to}: {}", part.item);
                assert_eq!(part.gain, gain, "{what}: gain");
                assert_eq!(part.pan, pan, "{what}: pan");
                cut |=
                    (item.gain.iter()).any(|s| [from, to].iter().any(|&e| s.from < e && e < s.to));
            }
        }
        assert!(cut, "{id}: no audio range falls inside a gain segment");
    }
    assert!(cases_with_audio > 0);
}

/// Whether a case's project holds a caption item (on any timeline).
fn has_captions(p: &Project) -> bool {
    items(p).any(|(_, i)| matches!(i.body, ItemBody::Caption { .. }))
}

/// BLAKE3 of the `key hash` lines of `rows` whose case is in `cases`, in order.
fn digest<'a>(rows: impl Iterator<Item = &'a Entry>, cases: &BTreeSet<String>) -> String {
    let mut text = String::new();
    for e in rows.filter(|e| cases.contains(&e.case)) {
        text.push_str(&format!("{} {}\n", e.key(), e.blake3));
    }
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

/// The plan rows of every case without captions, as they were before plan 6D Task 7 grew the
/// caption plan: those plans hold no caption, so their bytes must not move. Re-pinned by audit
/// RENDER-3, whose `preRoll` moved the audio plans of ranges that clip an item's start (and
/// those items' effect segments, now planned from the pre-roll); no frame plan moved. Re-pinned
/// by audit RENDER-9, whose ranges keep the whole plan's gain and pan pieces where they cut an
/// item's curves (the audio plans of such ranges only; no frame plan moved), and by #567, which
/// does the same for effect numbers (`21-audio-effects`' three clipping ranges only).
const NON_CAPTION_DIGEST: &str = "d766d75d0e97eeefa49a31c96d10fa88e6cefa342377b069d5ca399f51d4d9ec";

/// The cases [`NON_CAPTION_DIGEST`] covers: every case without captions when it was taken.
/// Cases added since are pinned by `corpus_plans_match_expected` and left out of it, as is
/// `03-bezier-mask`, whose plans moved on purpose in plan 6D Task 16 (each mask gained its
/// matte time, `MaskPlan.time`, and its mattes became `matte` assets): the digest is the other
/// 18 cases' rows, unchanged.
const NON_CAPTION_CASES: [&str; 18] = [
    "01-bezier-transform",
    "02-bezier-crop-opacity",
    "04-bezier-color-adjust",
    "05-bezier-lut-blur",
    "06-graphic-slots",
    "07-colour-keyframes",
    "08-audio-params-keyed",
    "09-transition-linear",
    "10-transition-equal-power",
    "11-speed-half",
    "12-speed-three-halves",
    "13-speed-ntsc",
    "14-nested-two-deep",
    "15-adjustment-layer",
    "16-blend-stack",
    "18-audio-fades-crossfades",
    "19-audio-mute-solo-nested",
    "21-audio-effects",
];

/// Plan 6D Task 7: caption paint and animation change caption plans only. The non-caption
/// cases' rows, both committed and computed, digest to what they were before the change.
#[test]
fn non_caption_plans_unchanged() {
    let all = cases();
    let plain: BTreeSet<String> = NON_CAPTION_CASES.iter().map(|&c| c.to_owned()).collect();
    for id in &plain {
        let (.., p) = all
            .iter()
            .find(|(case, ..)| case == id)
            .unwrap_or_else(|| panic!("{id}: a pinned case is gone"));
        assert!(!has_captions(p), "{id}: a pinned case grew captions");
    }
    let expected: Vec<Entry> = serde_json::from_str(
        &std::fs::read_to_string(Path::new(DIR).join("expected.json")).unwrap(),
    )
    .unwrap();
    let plans = computed();
    let committed = digest(expected.iter(), &plain);
    let now = digest(plans.iter().map(|(e, _)| e), &plain);
    assert_eq!(
        (committed.as_str(), now.as_str()),
        (NON_CAPTION_DIGEST, NON_CAPTION_DIGEST)
    );
}

/// Plan 6D Task 7: the caption animation case is pinned (its rows are in `expected.json`, one
/// per frame, compared by [`corpus_plans_match_expected`], natively and on wasm32) and its
/// plans carry what it is for: each preset's word fields at its edges, and the origins of the
/// three anchors.
#[test]
fn corpus_22_hash() {
    const CASE: &str = "22-caption-animation";
    let (_, case, project) = cases()
        .into_iter()
        .find(|(id, ..)| id == CASE)
        .expect("the caption animation corpus case");
    let expected: Vec<Entry> = serde_json::from_str(
        &std::fs::read_to_string(Path::new(DIR).join("expected.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        expected.iter().filter(|e| e.case == CASE).count(),
        case.frames.len()
    );
    let at = |t: &str| -> BTreeMap<String, fin_core::eval::CaptionPlan> {
        let plan = eval_frame(&project, &case.timeline, t.parse().unwrap(), Some(&FAKE)).unwrap();
        plan.layers
            .iter()
            .filter_map(|l| Some((l.item.clone(), l.caption.clone()?)))
            .collect()
    };
    let first = at("3/40");
    let w0 = |c: &str| first[c].words[0].clone();
    assert!(first.values().all(|c| c.layout.is_some()));
    // cap1 none, cap2 pop, cap3 karaoke, cap4 fade (top), cap5 slideUp (punch, middle).
    assert!(
        w0("cap1")
            == fin_core::eval::WordPlan::still(
                "one".into(),
                Rational::zero(),
                Rational::from_int(1),
                true
            )
    );
    assert!(w0("cap2").scale > 1.14);
    assert!(w0("cap3").color.is_some() && first["cap3"].words[1].opacity < 1.0);
    assert!(w0("cap4").opacity > 0.0 && w0("cap4").opacity < 1.0);
    assert!(w0("cap5").offset[1] > 0.0);
    let edge = at("1/5");
    assert_eq!(edge["cap4"].words[0].opacity, 1.0);
    assert_eq!(edge["cap5"].words[0].offset, [0.0; 2]);
    assert_eq!(edge["cap2"].words[0].scale, 1.0);
    let y = |c: &str| first[c].paint.origin[1];
    assert!(
        y("cap4") < y("cap5") && y("cap5") < y("cap1"),
        "top, middle, bottom"
    );
}

/// The plan rows of cases 01 to 23 but [`MOVED_IN_6D_TASK_16`], as they were before plan 6D
/// Task 4b added `frameBlend`. Re-pinned by audits RENDER-3 and RENDER-9 and by #567 (audio
/// plans only, as [`NON_CAPTION_DIGEST`]).
const PRE_FRAME_BLEND_DIGEST: &str =
    "3fed4275d9601e271f29409b13c526ad077e1e0a5506d36029a9b531026d8280";

/// The case whose plans plan 6D Task 16 moved on purpose (each mask's matte time,
/// `MaskPlan.time`); the digests below leave it out and it stays pinned row by row.
const MOVED_IN_6D_TASK_16: &str = "03-bezier-mask";

/// Plan 6D Task 4b (Decision 26): `frameBlend` is skipped at `none` in the model and the plan,
/// so every case older than it keeps its bytes: no project file or plan names it, and their
/// rows, committed and computed, digest to what they were before the field existed (the model
/// side is [`corpus_projects_round_trip`]'s).
#[test]
fn frame_blend_absent_bytes_unchanged() {
    let older: BTreeSet<String> = cases()
        .into_iter()
        .map(|(id, ..)| id)
        .filter(|id| id.as_str() < "24" && id.as_str() != MOVED_IN_6D_TASK_16)
        .collect();
    assert_eq!(older.len(), 22, "{older:?}");
    for (id, _, project) in cases().iter().filter(|(id, ..)| older.contains(id)) {
        // The parsed model re-serialised, so a field written at its default would show.
        let text = serde_json::to_string(project).unwrap();
        assert!(
            !text.contains("frameBlend"),
            "{id}: the project names frameBlend"
        );
    }
    let expected: Vec<Entry> = serde_json::from_str(
        &std::fs::read_to_string(Path::new(DIR).join("expected.json")).unwrap(),
    )
    .unwrap();
    let plans = computed();
    for (e, json) in plans.iter().filter(|(e, _)| older.contains(&e.case)) {
        assert!(
            !json.contains("frameBlend"),
            "{}: the plan names frameBlend",
            e.key()
        );
    }
    let committed = digest(expected.iter(), &older);
    let now = digest(plans.iter().map(|(e, _)| e), &older);
    assert_eq!(
        (committed.as_str(), now.as_str()),
        (PRE_FRAME_BLEND_DIGEST, PRE_FRAME_BLEND_DIGEST)
    );
}

/// Plan 6D Task 4b: the frame-blend case is pinned (one row per frame in `expected.json`,
/// compared by [`corpus_plans_match_expected`]) and its plans carry what it is for: `blend` on
/// the clips that set it, nested ones included, and nothing on the others or the image; the
/// blended clips' source range, `source.in` (`sourceIn`) and `source.out` (their out-point),
/// and neither anywhere else.
#[test]
fn corpus_24_rows() {
    const CASE: &str = "24-frame-blend";
    let (_, case, project) = cases()
        .into_iter()
        .find(|(id, ..)| id == CASE)
        .expect("the frame-blend corpus case");
    let expected: Vec<Entry> = serde_json::from_str(
        &std::fs::read_to_string(Path::new(DIR).join("expected.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        expected.iter().filter(|e| e.case == CASE).count(),
        case.frames.len()
    );
    let mut seen = BTreeSet::new();
    for &t in &case.frames {
        let plan = eval_frame(&project, &case.timeline, t, None).unwrap();
        let json = serde_json::to_value(&plan).unwrap();
        let mut flat = Vec::new();
        fn walk<'a>(ls: &'a [Value], out: &mut Vec<&'a Value>) {
            for l in ls {
                out.push(l);
                walk(l["children"].as_array().map_or(&[], Vec::as_slice), out);
            }
        }
        walk(json["layers"].as_array().unwrap(), &mut flat);
        for l in flat {
            let item = l["item"].as_str().unwrap();
            let blends = matches!(item, "c2" | "c3" | "c4");
            let want = if blends {
                Value::from("blend")
            } else {
                Value::Null
            };
            assert_eq!(
                l.get("frameBlend").cloned().unwrap_or(Value::Null),
                want,
                "t={t} {item}"
            );
            // The blended clips carry their source range, `sourceIn` to `sourceIn + duration ×
            // speed` (Decision 26, owner amendment 2026-11-15 and Owner question 14); nothing
            // else does.
            let range = match item {
                "c2" => [Value::from("0"), Value::from("2")],
                "c3" => [Value::from("1"), Value::from("3/2")],
                "c4" => [Value::from("1/3"), Value::from("7/3")],
                _ => [Value::Null, Value::Null],
            };
            let bound = |k: &str| {
                l.get("source")
                    .and_then(|s| s.get(k))
                    .cloned()
                    .unwrap_or(Value::Null)
            };
            assert_eq!(
                [bound("in"), bound("out")],
                range,
                "t={t} {item}: source range"
            );
            seen.insert(item.to_owned());
        }
        for l in layers(&plan) {
            let blend = matches!(l.item.as_str(), "c2" | "c3" | "c4");
            assert_eq!(
                l.frame_blend == fin_core::FrameBlend::Blend,
                blend,
                "t={t} {}",
                l.item
            );
        }
    }
    let all = ["c1", "c2", "c3", "c4", "i1", "n1"].map(String::from);
    assert_eq!(seen, BTreeSet::from(all));
}
