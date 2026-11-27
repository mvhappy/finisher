//! Every eval corpus project (`fin-core/tests/eval_corpus/projects`), at each of its frames,
//! rendered by the CPU reference through the corpus provider (`common::corpus`): each project
//! skips exactly the layers [`EXPECTED_SKIPS`] lists for it, by item, code and reason, and no
//! other (6D Task 25; #274), so a new skip of any code fails, not only `LAYER_UNAVAILABLE
//! {reason: notYet}`. After 6D the compositor draws every layer kind, effect and mask the plan
//! describes; the caption cases are evaluated with `fin-core`'s fixed-advance measurer, as the
//! eval corpus itself is.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::corpus::Corpus;
use fin_compositor::reference;
use fin_core::eval::eval_frame;
use fin_core::layout::TextMeasurer;
use fin_core::layout::testing::FakeMeasurer;
use fin_core::{Rational, upcast_snapshot};
use fin_media::Size;
use serde_json::Value;

/// Fixed advances, as `fin-core/tests/eval_corpus.rs` measures the corpus.
static FAKE: FakeMeasurer = FakeMeasurer {
    missing: Vec::new(),
};

macro_rules! corpus {
    ($($name:literal),* $(,)?) => {
        [$(($name, include_str!(concat!("../../fin-core/tests/eval_corpus/projects/", $name)))),*]
    };
}

/// The corpus, by file name (included, so the test also runs on WASI).
const PROJECTS: [(&str, &str); 25] = corpus![
    "01-bezier-transform.json",
    "02-bezier-crop-opacity.json",
    "03-bezier-mask.json",
    "04-bezier-color-adjust.json",
    "05-bezier-lut-blur.json",
    "06-graphic-slots.json",
    "07-colour-keyframes.json",
    "08-audio-params-keyed.json",
    "09-transition-linear.json",
    "10-transition-equal-power.json",
    "11-speed-half.json",
    "12-speed-three-halves.json",
    "13-speed-ntsc.json",
    "14-nested-two-deep.json",
    "15-adjustment-layer.json",
    "16-blend-stack.json",
    "17-captions.json",
    "18-audio-fades-crossfades.json",
    "19-audio-mute-solo-nested.json",
    "20-mixed-reel.json",
    "21-audio-effects.json",
    "22-caption-animation.json",
    "23-fit.json",
    "24-frame-blend.json",
    "25-mask-list.json",
];

/// A tenth of the timeline's resolution (at least 1 px a side): enough for every layer to be
/// walked, small enough for the whole corpus to render quickly.
fn out_of(width: u32, height: u32) -> Size {
    Size::new(width.div_ceil(10).max(1), height.div_ceil(10).max(1))
}

/// The layers each project skips, at any of its frames: `(item, code, reason)` (`""` for a skip
/// without a reason). A project not listed skips nothing. Today only captions: the corpus
/// provider has no source for a caption layer's raster (it has no faces to shape with), so each
/// is its `ORIGINALS_MISSING`.
const EXPECTED_SKIPS: &[(&str, &[Listed])] = &[
    (
        "17-captions.json",
        &[
            ("cap1", "ORIGINALS_MISSING", ""),
            ("cap2", "ORIGINALS_MISSING", ""),
        ],
    ),
    (
        "20-mixed-reel.json",
        &[
            ("cap1", "ORIGINALS_MISSING", ""),
            ("cap2", "ORIGINALS_MISSING", ""),
        ],
    ),
    (
        "22-caption-animation.json",
        &[
            ("cap1", "ORIGINALS_MISSING", ""),
            ("cap2", "ORIGINALS_MISSING", ""),
            ("cap3", "ORIGINALS_MISSING", ""),
            ("cap4", "ORIGINALS_MISSING", ""),
            ("cap5", "ORIGINALS_MISSING", ""),
        ],
    ),
];

/// A skip as [`EXPECTED_SKIPS`] lists it: `(item, code, reason)`.
type Listed = (&'static str, &'static str, &'static str);

/// A skip as a render reports it.
type Skip = (String, String, String);

#[test]
fn corpus_skips_exactly_the_expected_layers() {
    let mut frames = 0;
    let mut layers = 0;
    let mut got: BTreeMap<&str, BTreeSet<Skip>> = BTreeMap::new();
    for (name, text) in PROJECTS {
        let case: Value = serde_json::from_str(text).unwrap();
        let project = upcast_snapshot(case["project"].clone()).unwrap();
        let timeline = case["timeline"].as_str().unwrap();
        let measurer: Option<&dyn TextMeasurer> =
            case["measurer"].as_bool().unwrap_or(false).then_some(&FAKE);
        let times: Vec<Rational> = serde_json::from_value(case["frames"].clone()).unwrap();
        assert!(!times.is_empty(), "{name}: no frames");
        let skips = got.entry(name).or_default();
        for t in times {
            let plan = eval_frame(&project, timeline, t, measurer)
                .unwrap_or_else(|e| panic!("{name}@{t}: {e}"));
            let out = out_of(plan.resolution.width, plan.resolution.height);
            let r = reference::render(&plan, &mut Corpus::new(&project), out);
            frames += 1;
            layers += plan.layers.len();
            skips.extend(r.skipped.iter().map(|s| {
                let reason = s.details["reason"].as_str().unwrap_or_default();
                (s.item.clone(), s.code.clone(), reason.to_string())
            }));
        }
    }
    assert!(frames >= 150, "the corpus shrank: {frames} frames");
    assert!(layers >= 300, "the corpus lost layers: {layers}");
    for (name, _) in EXPECTED_SKIPS {
        assert!(got.contains_key(name), "{name} is not a corpus project");
    }
    let want: BTreeMap<&str, BTreeSet<Skip>> = PROJECTS
        .iter()
        .map(|(name, _)| {
            let listed = EXPECTED_SKIPS
                .iter()
                .find(|(n, _)| n == name)
                .map_or(&[][..], |(_, s)| s);
            let set = listed
                .iter()
                .map(|(i, c, r)| (i.to_string(), c.to_string(), r.to_string()))
                .collect();
            (*name, set)
        })
        .collect();
    assert_eq!(got, want, "the corpus's skips are not the expected ones");
}

/// The list above is the whole corpus directory: a new project cannot be left out.
#[cfg(not(target_family = "wasm"))]
#[test]
fn corpus_list_is_the_directory() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fin-core/tests/eval_corpus/projects"
    );
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    let listed: Vec<&str> = PROJECTS.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, listed);
}
