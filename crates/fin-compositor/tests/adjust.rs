//! Adjustment layers (6D Task 12, Decision 10; spec §5.1 step 7): their effects run on a copy
//! of the accumulation below them in output pixels, lengths scaled by `out / timeline`, and the
//! result is mixed with the unadjusted composite by `opacity` in display-encoded
//! premultiplied values; in a transition that composite is one side of the pro dissolve.
//! Layers above are untouched; no effects is the identity, bit-exact. The GPU is within T1 of
//! the reference (`FIN_GPU`, as `gpu.rs`).

mod common;

use std::collections::BTreeMap;

use common::chains::effect;
use common::corpus::Corpus;
use common::pictures::{Raster, Rasters, gradient, image_layer, opaque_ramp, plan, square};
use fin_compositor::stages::{Resources, StageChain};
use fin_compositor::{RenderOutput, RgbaColour, Start, adjust, reference};
use fin_core::eval::{EffectPlan, FramePlan, ItemKind, Layer, PlanValue, eval_frame};
use fin_core::{BlendMode, Rational, Resolution, upcast_snapshot};
use fin_media::{RENDER_VERSION, Size};
use serde::Deserialize;
use serde_json::json;

const CORPUS_15: &str =
    include_str!("../../fin-core/tests/eval_corpus/projects/15-adjustment-layer.json");

const GOLDEN: &str = include_str!("golden/adjust.json");

/// The output corpus project 15 (a 1080 × 1920 timeline) renders at.
const CORPUS_OUT: Size = Size {
    width: 108,
    height: 192,
};

fn colour_adjust(params: serde_json::Value) -> EffectPlan {
    EffectPlan {
        params: serde_json::from_value(params).unwrap(),
        ..effect("fxColour", "colorAdjust")
    }
}

fn desaturate() -> EffectPlan {
    colour_adjust(json!({ "saturation": 0.0 }))
}

fn blur(radius: f64) -> EffectPlan {
    EffectPlan {
        params: BTreeMap::from([("radius".into(), PlanValue::Number(radius))]),
        ..effect("fxBlur", "blur")
    }
}

/// An adjustment layer as eval makes it: default transform and crop, no source.
fn adjustment(item: &str, opacity: f64, effects: Vec<EffectPlan>) -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": item,
        "kind": "adjustment",
        "track": "V9",
        "local": "0",
        "transform": {
            "position": [0, 0],
            "scale": [1, 1],
            "rotation": 0,
            "anchor": [0.5, 0.5]
        },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": opacity,
        "blend": "normal"
    }))
    .unwrap();
    l.effects = effects;
    l
}

fn transition(
    kind: &str,
    curve: &str,
    progress: f64,
    role: &str,
) -> fin_core::eval::TransitionState {
    serde_json::from_value(json!({
        "id": "tr1",
        "kind": kind,
        "curve": curve,
        "progress": progress,
        "role": role
    }))
    .unwrap()
}

fn rasters(pairs: Vec<(&str, Raster)>) -> Rasters {
    Rasters(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn base() -> Layer {
    image_layer("base", "ramp", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0])
}

/// An opaque square from 8 to 24 px in a transparent 64 × 64 raster, drawn 1:1.
fn top() -> Layer {
    image_layer("top", "sq", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0])
}

fn pictures() -> Rasters {
    rasters(vec![
        ("ramp", opaque_ramp(64, 64)),
        ("sq", square(64, 8, 24, [40, 200, 90, 255])),
        ("g", gradient(64, 64, 9)),
    ])
}

const OUT: Size = Size {
    width: 64,
    height: 64,
};

fn render(layers: Vec<Layer>) -> RenderOutput {
    let r = reference::render(&plan(64, 64, layers), &mut pictures(), OUT);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    r
}

fn px(r: &RenderOutput, x: usize, y: usize) -> &[u8] {
    let i = 4 * (y * OUT.width as usize + x);
    &r.rgba8[i..i + 4]
}

/// Layers above an adjustment layer are untouched: where the opaque square above covers the
/// frame the render equals the one without the adjustment; elsewhere it equals the adjustment
/// over the base alone, which differs from the base.
#[test]
fn adjustment_applies_to_below_only() {
    let with = render(vec![
        base(),
        adjustment("ad1", 1.0, vec![desaturate()]),
        top(),
    ]);
    let without = render(vec![base(), top()]);
    let adjusted = render(vec![base(), adjustment("ad1", 1.0, vec![desaturate()])]);
    let plain = render(vec![base()]);
    let mut changed = 0;
    for y in 0..64 {
        for x in 0..64 {
            let inside = (8..24).contains(&x) && (8..24).contains(&y);
            if inside {
                assert_eq!(px(&with, x, y), px(&without, x, y), "{x},{y}: above");
                assert_eq!(px(&with, x, y), &[40, 200, 90, 255], "{x},{y}");
            } else {
                assert_eq!(px(&with, x, y), px(&adjusted, x, y), "{x},{y}: below");
                changed += usize::from(px(&with, x, y) != px(&plain, x, y));
                let p = px(&with, x, y);
                assert!(
                    p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1,
                    "{x},{y}: grey"
                );
            }
        }
    }
    assert!(
        changed > 1000,
        "the adjustment changed the base ({changed} px)"
    );
}

/// At opacity ½ the result is the mean of the unadjusted and the fully adjusted composite
/// (encoded premultiplied values, within 8-bit rounding), and the weight is the shared one.
#[test]
fn adjustment_opacity_half_mix() {
    let half = adjustment("ad1", 0.5, vec![desaturate()]);
    assert_eq!(adjust::weight(&half), 0.5);
    let got = render(vec![base(), half]);
    let full = render(vec![base(), adjustment("ad1", 1.0, vec![desaturate()])]);
    let none = render(vec![base()]);
    let mut off = 0;
    for ((g, f), n) in got.rgba8.iter().zip(&full.rgba8).zip(&none.rgba8) {
        let mean = (f32::from(*f) + f32::from(*n)) / 2.0;
        assert!((f32::from(*g) - mean).abs() <= 1.0, "{g} vs {f} and {n}");
        off += usize::from(g != f && g != n);
    }
    assert!(off > 1000, "the half mix is neither end ({off})");
    // Opacity is clamped to 0…1.
    assert_eq!(adjust::weight(&adjustment("ad1", 1.7, vec![])), 1.0);
    assert_eq!(adjust::weight(&adjustment("ad1", -0.2, vec![])), 0.0);
}

/// A lone adjustment side (its other side not in the plan) mixes its frame with the frame
/// below by its side's weight (6D owner decision 2026-11-15): incoming `s(p)`, outgoing
/// `1 − s(p)`, so an incoming one at weight `s` is `(1 − s)·below + s·B′` with
/// `B′ = below + opacity·(E(below) − below)`: under `crossfade` (encoded) the same frame as
/// opacity × `s` within 8-bit rounding, under `dissolve` that mix in linear light. Its own
/// weight is its opacity only.
#[test]
fn adjustment_in_transition_weighted() {
    use common::transitions::{first_off, mix};
    let at = |opacity: f64| render(vec![base(), adjustment("ad1", opacity, vec![desaturate()])]);
    let below = render(vec![base()]);
    let b = at(0.5);
    let cases = [
        ("crossfade", "linear", 0.4, "in", 0.4),
        ("crossfade", "equalPower", 0.25, "in", 0.15625),
        ("crossfade", "linear", 0.4, "out", 0.6),
        ("dissolve", "linear", 0.4, "in", 0.4),
        ("dissolve", "equalPower", 0.75, "out", 0.15625),
    ];
    for (kind, curve, p, role, w) in cases {
        let l = with_transition(
            adjustment("ad1", 0.5, vec![desaturate()]),
            kind,
            curve,
            p,
            role,
        );
        assert_eq!(
            adjust::weight(&l),
            0.5,
            "the layer's own weight is its opacity"
        );
        let got = render(vec![base(), l]);
        let want = mix(kind, &below.rgba8, &b.rgba8, w);
        let tol = if kind == "dissolve" { 2 } else { 1 };
        if let Some(off) = first_off(&got.rgba8, &want, tol) {
            panic!("{kind} {curve} {role} at {p}: {off:?}");
        }
        if kind == "crossfade" {
            let opacity = at(0.5 * w);
            assert!(
                first_off(&got.rgba8, &opacity.rgba8, 1).is_none(),
                "{kind}: × opacity"
            );
        }
    }
}

fn brighten() -> EffectPlan {
    colour_adjust(json!({ "exposure": 1.0 }))
}

/// `l` in transition `tr1` as `role`.
fn with_transition(mut l: Layer, kind: &str, curve: &str, progress: f64, role: &str) -> Layer {
    l.transition = Some(transition(kind, curve, progress, role));
    l
}

fn within_t1(a: &RenderOutput, b: &RenderOutput) -> bool {
    use fin_compositor::compare::{passes, t1};
    passes(&t1(&a.rgba8, &b.rgba8))
}

/// An outgoing adjustment layer fades out by `1 − s(p)` (6D owner decision 2026-11-15), so a
/// transition out of one has no jump at either end of its window: adjustment A into B starts
/// at A(below) and ends within T1 of B(below); A into a clip that covers part of the frame
/// starts at A(below) and ends within T1 of the clip over the unadjusted base.
#[test]
fn adjustment_out_transition_fades_out() {
    let a = || adjustment("ad1", 1.0, vec![desaturate()]);
    let b = || adjustment("ad2", 1.0, vec![brighten()]);
    let only_a = render(vec![base(), a()]);
    let only_b = render(vec![base(), b()]);
    let clip_only = render(vec![base(), top()]);
    assert!(!within_t1(&only_a, &only_b) && !within_t1(&only_a, &clip_only));
    for kind in ["crossfade", "dissolve"] {
        for curve in ["linear", "equalPower"] {
            let case = format!("{kind} {curve}");
            let into_b = |p| {
                render(vec![
                    base(),
                    with_transition(a(), kind, curve, p, "out"),
                    with_transition(b(), kind, curve, p, "in"),
                ])
            };
            assert_eq!(into_b(0.0).rgba8, only_a.rgba8, "{case}: A into B at 0");
            let end = into_b(1.0 - 1e-6);
            assert!(within_t1(&end, &only_b), "{case}: A into B at the end");
            let into_clip = |p| {
                render(vec![
                    base(),
                    with_transition(a(), kind, curve, p, "out"),
                    with_transition(top(), kind, curve, p, "in"),
                ])
            };
            assert_eq!(
                into_clip(0.0).rgba8,
                only_a.rgba8,
                "{case}: A into a clip at 0"
            );
            let end = into_clip(1.0 - 1e-6);
            assert!(
                within_t1(&end, &clip_only),
                "{case}: A into a clip at the end"
            );
        }
    }
}

/// Clip A going out under adjustment B coming in (6D owner answer 2026-11-14): the plans at
/// `p`, under `kind` and `curve`.
fn clip_into_adjustment(kind: &str, curve: &str, p: f64) -> FramePlan {
    plan(
        64,
        64,
        vec![
            base(),
            with_transition(top(), kind, curve, p, "out"),
            with_transition(
                adjustment("ad1", 1.0, vec![desaturate()]),
                kind,
                curve,
                p,
                "in",
            ),
        ],
    )
}

/// Adjustment B going out into clip A coming in: the plan at `p`.
fn adjustment_into_clip(kind: &str, curve: &str, p: f64) -> FramePlan {
    plan(
        64,
        64,
        vec![
            base(),
            with_transition(
                adjustment("ad1", 1.0, vec![desaturate()]),
                kind,
                curve,
                p,
                "out",
            ),
            with_transition(top(), kind, curve, p, "in"),
        ],
    )
}

/// The largest channel difference between `a` and `b`, display-encoded for `crossfade`, in
/// linear light for `dissolve`.
fn largest_step(kind: &str, a: &[u8], b: &[u8]) -> f64 {
    use fin_media::colour::convert::to_linear;
    let at = |v: u8| {
        let v = f32::from(v) / 255.0;
        f64::from(if kind == "dissolve" { to_linear(v) } else { v })
    };
    a.iter()
        .zip(b)
        .map(|(x, y)| (at(*x) - at(*y)).abs())
        .fold(0.0, f64::max)
}

/// Clip → adjustment and adjustment → clip are pro dissolves (6D owner decision 2026-11-15):
/// with `A′` the outgoing side over the base and `B′` the incoming one over the same base (the
/// adjustment's effect on the base alone, never on the clip), every frame of a 25-frame window
/// is `(1 − s)·A′ + s·B′`; progress 0 is `A′` and 1 is `B′`, bit-exact; and no step between two
/// frames is larger than that step's weight change times the largest `|A′ − B′|`, plus
/// rounding (in linear light for `dissolve`): the outgoing clip fades over the whole window
/// and never vanishes in one frame (owner answer 1 of 2026-11-14).
#[test]
fn clip_out_into_adjustment_fades_out() {
    use common::transitions::{CURVES, KINDS, ease, first_off, mix};
    let with_clip = render(vec![base(), top()]);
    let adjusted = render(vec![base(), adjustment("ad1", 1.0, vec![desaturate()])]);
    assert!(!within_t1(&with_clip, &adjusted));
    let frames = 25;
    for (name, make, a, b) in [
        (
            "clip → adjustment",
            clip_into_adjustment as fn(&str, &str, f64) -> FramePlan,
            &with_clip,
            &adjusted,
        ),
        (
            "adjustment → clip",
            adjustment_into_clip,
            &adjusted,
            &with_clip,
        ),
    ] {
        for kind in KINDS {
            for curve in CURVES {
                let case = format!("{name} {kind} {curve}");
                let at = |p| {
                    let r = reference::render(&make(kind, curve, p), &mut pictures(), OUT);
                    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
                    r
                };
                assert_eq!(at(0.0).rgba8, a.rgba8, "{case}: A′ at 0");
                assert_eq!(at(1.0).rgba8, b.rgba8, "{case}: B′ at 1");
                let mut last = a.rgba8.clone();
                for k in 1..=frames {
                    let p = f64::from(k) / f64::from(frames);
                    let s = ease(curve, p);
                    let ds = s - ease(curve, f64::from(k - 1) / f64::from(frames));
                    let got = at(p).rgba8;
                    let want = mix(kind, &a.rgba8, &b.rgba8, s);
                    let tol = if kind == "dissolve" { 2 } else { 1 };
                    if let Some(off) = first_off(&got, &want, tol) {
                        panic!("{case} at {p}: {off:?}");
                    }
                    // In the kind's own space: a dissolve moves evenly in linear light.
                    let step = largest_step(kind, &got, &last);
                    let bound = ds * largest_step(kind, &a.rgba8, &b.rgba8) + 2.5 / 255.0;
                    assert!(
                        step <= bound,
                        "{case} at {p}: a step of {step} (bound {bound})"
                    );
                    last = got;
                }
            }
        }
    }
}

/// The same on the GPU, within T1: the clip over the base at progress 0, the adjustment over
/// the base alone at the window's end, and the pro mix between.
#[cfg(not(target_os = "wasi"))]
#[test]
fn clip_out_into_adjustment_fades_out_gpu() {
    use common::transitions::{CURVES, END, KINDS, MID, ease, mix};
    let Some(gpu) = gpu() else { return };
    let mut c = fin_compositor::Compositor::new(&gpu);
    let mut render = |p: &FramePlan| c.render(&gpu, p, &mut pictures(), OUT).unwrap();
    let with_clip = render(&plan(64, 64, vec![base(), top()]));
    let adjusted = render(&plan(
        64,
        64,
        vec![base(), adjustment("ad1", 1.0, vec![desaturate()])],
    ));
    for (name, make, a, b) in [
        (
            "clip → adjustment",
            clip_into_adjustment as fn(&str, &str, f64) -> FramePlan,
            &with_clip,
            &adjusted,
        ),
        (
            "adjustment → clip",
            adjustment_into_clip,
            &adjusted,
            &with_clip,
        ),
    ] {
        for kind in KINDS {
            for curve in CURVES {
                let case = format!("{name} {kind} {curve}");
                let start = render(&make(kind, curve, 0.0));
                assert!(within_t1(&start, a), "{case}: at 0");
                let end = render(&make(kind, curve, END));
                assert!(within_t1(&end, b), "{case}: B′ at the end");
                for p in MID {
                    let plan = make(kind, curve, p);
                    let got = render(&plan);
                    let want = RenderOutput {
                        rgba8: mix(kind, &a.rgba8, &b.rgba8, ease(curve, p)),
                        ..got.clone()
                    };
                    assert!(within_t1(&got, &want), "{case} at {p}: the pro mix");
                    let oracle = reference::render(&plan, &mut pictures(), OUT);
                    assert!(within_t1(&got, &oracle), "{case} at {p}: the reference");
                }
            }
        }
    }
}

/// A provider that counts the mattes it is asked for.
struct CountMattes(Rasters, usize);

impl fin_compositor::PictureProvider for CountMattes {
    fn picture(
        &mut self,
        l: &Layer,
    ) -> Result<fin_compositor::Picture<'_>, fin_compositor::LayerIssue> {
        self.0.picture(l)
    }

    fn matte(
        &mut self,
        l: &Layer,
        m: &fin_core::eval::MaskPlan,
    ) -> Result<std::sync::Arc<fin_compositor::stages::MattePicture>, fin_compositor::LayerIssue>
    {
        self.1 += 1;
        self.0.matte(l, m)
    }
}

/// An adjustment layer's matte is not fetched (decoded) while it is unused (Task 16).
#[test]
fn adjustment_matte_not_fetched() {
    let mut l = adjustment("ad1", 1.0, vec![desaturate()]);
    l.mask = Some(
        serde_json::from_value(json!({ "matte": "m1", "invert": false, "choke": 0, "feather": 0 }))
            .unwrap(),
    );
    let mut src = CountMattes(pictures(), 0);
    let r = reference::render(&plan(64, 64, vec![base(), l]), &mut src, OUT);
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    assert_eq!(src.1, 0, "matte fetches");
}

/// The same blur on both layer kinds: a full-frame opaque image blurred by r timeline px, and
/// the same image under an adjustment layer blurring by r, agree within T1 below the
/// timeline's size.
#[test]
fn adjustment_blur_matches_layer_blur() {
    let half = Size::new(32, 32);
    for r in [2.0, 6.0, 15.0] {
        let mut blurred = base();
        blurred.effects = vec![blur(r)];
        let layer = reference::render(&plan(64, 64, vec![blurred]), &mut pictures(), half);
        let adjusted = reference::render(
            &plan(64, 64, vec![base(), adjustment("ad1", 1.0, vec![blur(r)])]),
            &mut pictures(),
            half,
        );
        assert!(layer.skipped.is_empty() && adjusted.skipped.is_empty());
        let m = fin_compositor::compare::t1(&layer.rgba8, &adjusted.rgba8);
        assert!(fin_compositor::compare::passes(&m), "radius {r}: {m:?}");
    }
}

/// The plans whose adjustment layer has weight 0 though it has real effects: opacity 0, and an
/// incoming transition at progress 0 under either kind; each with the plan without it.
fn weight_zero_cases() -> Vec<(String, FramePlan, FramePlan)> {
    let fx = || vec![desaturate(), blur(6.0)];
    let without = plan(64, 64, vec![base(), top()]);
    let mut out = vec![(
        "opacity 0".to_string(),
        plan(64, 64, vec![base(), top(), adjustment("ad1", 0.0, fx())]),
        without.clone(),
    )];
    for kind in ["crossfade", "dissolve"] {
        let l = with_transition(adjustment("ad1", 1.0, fx()), kind, "linear", 0.0, "in");
        out.push((
            format!("{kind} in at 0"),
            plan(64, 64, vec![base(), top(), l]),
            without.clone(),
        ));
    }
    out
}

/// A weight-0 adjustment layer with real effects renders bit-exact to its absence.
#[test]
fn adjustment_weight_zero_is_identity() {
    for (name, with, without) in weight_zero_cases() {
        let got = reference::render(&with, &mut pictures(), OUT);
        let want = reference::render(&without, &mut pictures(), OUT);
        assert_eq!(got, want, "{name}");
    }
}

/// No effects (or only pass-through ones) is the identity, bit-exact, from either start, and
/// reports nothing.
#[test]
fn adjustment_no_effects_is_identity() {
    let screen = image_layer("g", "g", BlendMode::Screen, 0.6, 0.7, [3.0, -5.0]);
    for start in [Start::OpaqueBlack, Start::Transparent] {
        let want = reference::render_with(
            &plan(64, 64, vec![base(), screen.clone()]),
            &mut pictures(),
            OUT,
            start,
        );
        for effects in [
            vec![],
            vec![blur(0.0)],
            vec![colour_adjust(json!({})), blur(0.0)],
        ] {
            let p = plan(
                64,
                64,
                vec![
                    base(),
                    screen.clone(),
                    adjustment("ad1", 0.7, effects.clone()),
                ],
            );
            let got = reference::render_with(&p, &mut pictures(), OUT, start);
            assert_eq!(got, want, "{effects:?} from {start:?}");
        }
    }
}

/// An empty output renders nothing, adjustment layers included.
#[test]
fn adjustment_empty_output() {
    for out in [Size::new(0, 0), Size::new(0, 8)] {
        let p = plan(
            64,
            64,
            vec![
                base(),
                adjustment("ad1", 1.0, vec![desaturate(), blur(300.0)]),
            ],
        );
        let r = reference::render(&p, &mut pictures(), out);
        assert!(r.rgba8.is_empty() && r.skipped.is_empty(), "{out:?}");
    }
}

/// Lengths are timeline pixels: the effect stages are built with `axis_scale` = timeline px
/// per output px, so a blur of 12 px has half the taps at half the output size, and its edge
/// is half as wide on screen.
#[test]
fn adjustment_blur_scales_with_output() {
    let frame = Resolution {
        width: 128,
        height: 128,
    };
    let ctx = |w, h| adjust::context(frame, Size::new(w, h));
    assert_eq!(ctx(128, 128).axis_scale, [1.0, 1.0]);
    assert_eq!(ctx(64, 64).axis_scale, [2.0, 2.0]);
    assert_eq!(ctx(64, 32).axis_scale, [2.0, 4.0]);
    assert_eq!((ctx(64, 32).level, ctx(64, 32).input_level), (0, 0));
    assert_eq!(ctx(64, 32).processed, Size::new(64, 32));

    let l = adjustment("ad1", 1.0, vec![blur(12.0)]);
    let taps = |out: Size| {
        let (a, issues) = adjust::build(&l, frame, out, &Resources::default());
        assert!(issues.is_empty(), "{issues:?}");
        let chain: StageChain = a.expect("a blur adjusts").chain;
        assert_eq!(chain.context, adjust::context(frame, out));
        chain.stages[0].passes[0].uniforms[0] as usize
    };
    // σ = 4 timeline px: ⌈3σ⌉ = 12 output px at 1:1, 6 at ½ (centre included).
    assert_eq!(taps(Size::new(128, 128)), 13);
    assert_eq!(taps(Size::new(64, 64)), 7);

    // A hard white | black edge, blurred: the ramp's width scales with the output.
    let mut edge = vec![0u8; 128 * 128 * 4];
    for (i, p) in edge.chunks_mut(4).enumerate() {
        let v = if i % 128 < 64 { 255 } else { 0 };
        p.copy_from_slice(&[v, v, v, 255]);
    }
    let edge = Raster {
        size: Size::new(128, 128),
        data: edge,
        colour: RgbaColour::Rec709Encoded,
    };
    let width = |out: Size| {
        let p = plan(
            128,
            128,
            vec![
                image_layer("e", "edge", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]),
                l.clone(),
            ],
        );
        let r = reference::render(&p, &mut rasters(vec![("edge", edge.clone())]), out);
        let row = out.height as usize / 2 * out.width as usize;
        (0..out.width as usize)
            .filter(|x| (8..=247).contains(&r.rgba8[4 * (row + x)]))
            .count()
    };
    let (wide, narrow) = (width(Size::new(128, 128)), width(Size::new(64, 64)));
    assert!(narrow >= 4, "blurred at ½ ({narrow})");
    assert!(
        (2 * narrow).abs_diff(wide) <= 2,
        "edge {wide} px at 1:1, {narrow} px at ½"
    );
}

/// The mask of an adjustment layer is Task 16's: until then the layer adjusts unmasked and
/// its mask is reported on the drawn layer.
#[test]
fn adjustment_mask_not_yet() {
    let mut l = adjustment("ad1", 1.0, vec![desaturate()]);
    l.mask = Some(
        serde_json::from_value(json!({ "matte": "m1", "invert": false, "choke": 0, "feather": 0 }))
            .unwrap(),
    );
    let r = reference::render(&plan(64, 64, vec![base(), l]), &mut pictures(), OUT);
    let unmasked = render(vec![base(), adjustment("ad1", 1.0, vec![desaturate()])]);
    assert_eq!(r.rgba8, unmasked.rgba8);
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    let s = &r.skipped[0];
    assert_eq!(
        (s.item.as_str(), s.kind, s.drawn),
        ("ad1", ItemKind::Adjustment, true)
    );
    assert_eq!(s.details, json!({ "reason": "notYet", "mask": "m1" }));
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Golden {
    render_version: u32,
    hashes: BTreeMap<String, String>,
}

/// Corpus project 15's frames as plans.
fn corpus_plans() -> Vec<(String, FramePlan, fin_core::Project)> {
    let case: serde_json::Value = serde_json::from_str(CORPUS_15).unwrap();
    let project = upcast_snapshot(case["project"].clone()).unwrap();
    let timeline = case["timeline"].as_str().unwrap();
    let frames: Vec<Rational> = serde_json::from_value(case["frames"].clone()).unwrap();
    frames
        .into_iter()
        .map(|t| {
            let plan = eval_frame(&project, timeline, t, None).unwrap();
            (format!("15-adjustment-layer@{t}"), plan, project.clone())
        })
        .collect()
}

/// Corpus project 15 (an adjustment layer with keyed `colorAdjust` and `blur` over a clip and
/// a screen-blended image) renders through the corpus provider with no skips; every frame's
/// T0 hash is `golden/adjust.json`'s (`FIN_BLESS_T0` re-blesses it, as the other goldens).
#[test]
fn corpus_adjustment_layer_t0() {
    let mut got = BTreeMap::new();
    let mut adjusted = 0;
    for (name, plan, project) in corpus_plans() {
        let r = reference::render(&plan, &mut Corpus::new(&project), CORPUS_OUT);
        assert!(r.skipped.is_empty(), "{name}: {:?}", r.skipped);
        if plan.layers.iter().any(|l| l.kind == ItemKind::Adjustment) {
            let mut bare = plan.clone();
            bare.layers.retain(|l| l.kind != ItemKind::Adjustment);
            let b = reference::render(&bare, &mut Corpus::new(&project), CORPUS_OUT);
            adjusted += usize::from(b.rgba8 != r.rgba8);
        }
        if let Ok(dir) = std::env::var("FIN_REFERENCE_PNG") {
            common::write_png(&dir, &name, CORPUS_OUT, &r.rgba8);
        }
        got.insert(name, blake3::hash(&r.rgba8).to_hex().to_string());
    }
    assert!(
        adjusted >= 5,
        "the adjustment layer shows ({adjusted} frames)"
    );
    if matches!(
        std::env::var("FIN_BLESS_T0").as_deref(),
        Ok("1" | "same-version")
    ) {
        let doc = json!({ "renderVersion": RENDER_VERSION, "hashes": got });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/adjust.json");
        std::fs::write(path, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
        return;
    }
    let golden: Golden = serde_json::from_str(GOLDEN).unwrap();
    assert_eq!(
        golden.hashes, got,
        "T0 hashes moved: bump RENDER_VERSION and re-bless with FIN_BLESS_T0=1"
    );
    assert_eq!(
        golden.render_version, RENDER_VERSION,
        "re-bless after a bump"
    );
}

/// A fresh provider for each render.
#[cfg(not(target_os = "wasi"))]
type Provider = Box<dyn Fn() -> Box<dyn fin_compositor::PictureProvider>>;

/// A case both compositors render: its name, plan, provider, output size and start.
#[cfg(not(target_os = "wasi"))]
type T1Case = (String, FramePlan, Provider, Size, Start);

/// The plans both compositors render: each test's cases, a large blur (its result a box mip
/// below the frame, sampled back), a transparent start, and corpus project 15.
#[cfg(not(target_os = "wasi"))]
fn t1_cases() -> Vec<T1Case> {
    let mut out: Vec<T1Case> = Vec::new();
    let pics = || Box::new(pictures()) as Box<dyn fin_compositor::PictureProvider>;
    let mut fade = adjustment("ad1", 0.5, vec![desaturate(), blur(6.0)]);
    fade.transition = Some(transition("dissolve", "equalPower", 0.3, "in"));
    let fade_out = with_transition(
        adjustment("ad2", 0.9, vec![brighten(), blur(4.0)]),
        "crossfade",
        "equalPower",
        0.4,
        "out",
    );
    let clip_out = clip_into_adjustment("crossfade", "equalPower", 0.6).layers;
    let clip_out_dissolve = clip_into_adjustment("dissolve", "linear", 0.3).layers;
    let clip_in = adjustment_into_clip("dissolve", "equalPower", 0.45).layers;
    let local: [(&str, Vec<Layer>, Start); 9] = [
        ("clip-out", clip_out, Start::OpaqueBlack),
        ("clip-out-dissolve", clip_out_dissolve, Start::OpaqueBlack),
        ("clip-in", clip_in, Start::OpaqueBlack),
        (
            "fade-out",
            vec![base(), fade_out, top(), fade.clone()],
            Start::OpaqueBlack,
        ),
        (
            "below-only",
            vec![base(), adjustment("ad1", 1.0, vec![desaturate()]), top()],
            Start::OpaqueBlack,
        ),
        (
            "half-mix-blur",
            vec![
                base(),
                adjustment("ad1", 0.5, vec![desaturate(), blur(9.0)]),
            ],
            Start::OpaqueBlack,
        ),
        ("transition", vec![base(), top(), fade], Start::OpaqueBlack),
        (
            "large-blur",
            vec![base(), top(), adjustment("ad1", 0.8, vec![blur(300.0)])],
            Start::OpaqueBlack,
        ),
        (
            "transparent-start",
            vec![
                image_layer("g", "g", BlendMode::Normal, 0.8, 0.6, [4.0, 2.0]),
                adjustment(
                    "ad1",
                    0.9,
                    vec![colour_adjust(json!({ "exposure": 1.0 })), blur(5.0)],
                ),
            ],
            Start::Transparent,
        ),
    ];
    for (name, layers, start) in local {
        out.push((
            name.into(),
            plan(64, 64, layers),
            Box::new(pics),
            OUT,
            start,
        ));
    }
    for (name, p, project) in corpus_plans() {
        let provider =
            move || Box::new(Corpus::new(&project)) as Box<dyn fin_compositor::PictureProvider>;
        out.push((name, p, Box::new(provider), CORPUS_OUT, Start::OpaqueBlack));
    }
    out
}

/// The adapter `FIN_GPU` names (`None`, with a notice, when there is none and
/// `FIN_REQUIRE_GPU` is not `1`).
#[cfg(not(target_os = "wasi"))]
fn gpu() -> Option<fin_compositor::Gpu> {
    use fin_compositor::{AdapterChoice, Gpu};
    let choice = AdapterChoice::from_env().expect("FIN_GPU");
    match Gpu::new(choice) {
        Ok(g) => Some(g),
        Err(e) => {
            assert!(
                std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
                "FIN_REQUIRE_GPU=1 but there is no adapter for {choice:?}: {e}"
            );
            eprintln!("notice: no GPU adapter for {choice:?}, skipping ({e})");
            None
        }
    }
}

/// A weight-0 adjustment layer with real effects renders bit-exact to its absence on the GPU.
#[cfg(not(target_os = "wasi"))]
#[test]
fn adjustment_weight_zero_is_identity_gpu() {
    let Some(gpu) = gpu() else { return };
    let mut c = fin_compositor::Compositor::new(&gpu);
    for (name, with, without) in weight_zero_cases() {
        let got = c.render(&gpu, &with, &mut pictures(), OUT).unwrap();
        let want = c.render(&gpu, &without, &mut pictures(), OUT).unwrap();
        assert_eq!(got, want, "{name}");
    }
}

/// The GPU within T1 of the reference on every adjustment case, and an adjustment layer
/// without effects bit-exact to its absence on the GPU too.
#[cfg(not(target_os = "wasi"))]
#[test]
fn adjustment_within_t1() {
    use fin_compositor::Compositor;
    use fin_compositor::compare::{passes, t1};

    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let mut failed = Vec::new();
    for (name, p, provider, out, start) in t1_cases() {
        let want = reference::render_with(&p, &mut *provider(), out, start);
        let got = c
            .render_with(&gpu, &p, &mut *provider(), out, start)
            .unwrap();
        assert_eq!(got.skipped, want.skipped, "{name}");
        let m = t1(&want.rgba8, &got.rgba8);
        eprintln!(
            "{name:<32} psnr {:>7.2} dB  max {:>2}  over2 {:.5}",
            m.psnr, m.max_abs, m.over_2
        );
        if !passes(&m) {
            failed.push((name, m));
        }
    }
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );

    let screen = image_layer("g", "g", BlendMode::Screen, 0.6, 0.7, [3.0, -5.0]);
    let want = c
        .render(
            &gpu,
            &plan(64, 64, vec![base(), screen.clone()]),
            &mut pictures(),
            OUT,
        )
        .unwrap();
    let p = plan(
        64,
        64,
        vec![base(), screen, adjustment("ad1", 0.7, vec![blur(0.0)])],
    );
    let got = c.render(&gpu, &p, &mut pictures(), OUT).unwrap();
    assert_eq!(got, want, "no effects: bit-exact on the GPU");
}
