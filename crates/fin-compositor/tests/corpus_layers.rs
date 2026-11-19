//! Every eval corpus project (`fin-core/tests/eval_corpus/projects`), at each of its frames,
//! rendered by the CPU reference through the corpus provider (`common::corpus`): no layer is
//! `LAYER_UNAVAILABLE {reason: notYet}` (6D Task 25). After 6D the compositor draws every
//! layer kind, effect and mask the plan describes; the caption cases are evaluated with
//! `fin-core`'s fixed-advance measurer, as the eval corpus itself is.

mod common;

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
const PROJECTS: [(&str, &str); 24] = corpus![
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
];

/// A tenth of the timeline's resolution (at least 1 px a side): enough for every layer to be
/// walked, small enough for the whole corpus to render quickly.
fn out_of(width: u32, height: u32) -> Size {
    Size::new(width.div_ceil(10).max(1), height.div_ceil(10).max(1))
}

#[test]
fn no_layer_unavailable_in_corpus() {
    let mut frames = 0;
    let mut layers = 0;
    let mut not_yet = Vec::new();
    for (name, text) in PROJECTS {
        let case: Value = serde_json::from_str(text).unwrap();
        let project = upcast_snapshot(case["project"].clone()).unwrap();
        let timeline = case["timeline"].as_str().unwrap();
        let measurer: Option<&dyn TextMeasurer> =
            case["measurer"].as_bool().unwrap_or(false).then_some(&FAKE);
        let times: Vec<Rational> = serde_json::from_value(case["frames"].clone()).unwrap();
        assert!(!times.is_empty(), "{name}: no frames");
        for t in times {
            let plan = eval_frame(&project, timeline, t, measurer)
                .unwrap_or_else(|e| panic!("{name}@{t}: {e}"));
            let out = out_of(plan.resolution.width, plan.resolution.height);
            let r = reference::render(&plan, &mut Corpus::new(&project), out);
            frames += 1;
            layers += plan.layers.len();
            not_yet.extend(
                r.skipped
                    .iter()
                    .filter(|s| s.code == "LAYER_UNAVAILABLE" && s.details["reason"] == "notYet")
                    .map(|s| format!("{name}@{t}: {} ({:?}) {}", s.item, s.kind, s.details)),
            );
        }
    }
    assert!(frames >= 150, "the corpus shrank: {frames} frames");
    assert!(layers >= 300, "the corpus lost layers: {layers}");
    assert!(
        not_yet.is_empty(),
        "layers the reference does not draw yet:\n{}",
        not_yet.join("\n")
    );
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
