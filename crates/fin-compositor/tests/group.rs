//! Nested groups (6D Task 15, Decision 11; spec §5.1 step 1): a nested item's children are
//! rendered by the same walk into a transparent group target of `⌈nested resolution × k⌉`
//! (`k` the output's scale), which is then placed like a picture whose display size is the
//! nested resolution: `fit`, transform, crop, effects, opacity and blend apply to the whole.
//! Transitions are scheduled per group, an adjustment layer inside a group adjusts only that
//! group's layers below it, groups nest through an explicit stack (no Rust recursion) as deep
//! as eval's `MAX_NESTING`, and the GPU is within T1 of the reference on every case.

mod common;

use std::collections::BTreeMap;

use common::chains::effect;
use common::corpus::Corpus;
use common::pictures::{Raster, Rasters, gradient, image_layer, opaque_ramp, plan, solid};
use common::transitions::transition;
use fin_compositor::group::{BYTES_PER_TEXEL, Budget, GROUP_BUDGET, MAX_SIDE, target_size};
use fin_compositor::{
    LayerIssue, Picture, PictureProvider, RenderOutput, RgbaColour, SourceFrame, Start, reference,
};
use fin_core::eval::{EffectPlan, FramePlan, ItemKind, Layer, MAX_NESTING, eval_frame};
use fin_core::{BlendMode, Rational, Resolution, upcast_snapshot};
use fin_media::testing::{Yuv420, pattern};
use fin_media::{ColourTags, PixelFormat, RENDER_VERSION, Rotation, Size};
use serde::Deserialize;
use serde_json::json;

const CORPUS_14: &str =
    include_str!("../../fin-core/tests/eval_corpus/projects/14-nested-two-deep.json");

const GOLDEN: &str = include_str!("golden/group.json");

/// The output corpus project 14 (a 1080 × 1920 timeline) renders at.
const CORPUS_OUT: Size = Size {
    width: 108,
    height: 192,
};

const OUT: Size = Size {
    width: 64,
    height: 64,
};

/// A nested item as eval makes it: default transform and crop, its timeline at `w × h`.
fn group(item: &str, w: u32, h: u32, children: Vec<Layer>) -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": item,
        "kind": "nested",
        "track": "V2",
        "local": "0",
        "transform": {
            "position": [0, 0],
            "scale": [1, 1],
            "rotation": 0,
            "anchor": [0.5, 0.5]
        },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1.0,
        "blend": "normal",
        "nested": {
            "timeline": format!("tl-{item}"),
            "time": "0",
            "resolution": { "width": w, "height": h }
        },
        "children": []
    }))
    .unwrap();
    l.children = Some(children);
    l
}

/// A clip layer of raster `asset` scaled by `scale` about the centre, moved by `position`.
fn clip(item: &str, asset: &str, scale: f64, position: [f64; 2]) -> Layer {
    let mut l = image_layer(item, asset, BlendMode::Normal, 1.0, scale, position);
    l.kind = ItemKind::Clip;
    l
}

fn adjustment(item: &str, opacity: f64, effects: Vec<EffectPlan>) -> Layer {
    common::transitions::adjustment(item, opacity, effects)
}

fn desaturate() -> EffectPlan {
    EffectPlan {
        params: serde_json::from_value(json!({ "saturation": 0.0 })).unwrap(),
        ..effect("fxColour", "colorAdjust")
    }
}

fn blur(radius: f64) -> EffectPlan {
    EffectPlan {
        params: serde_json::from_value(json!({ "radius": radius })).unwrap(),
        ..effect("fxBlur", "blur")
    }
}

/// An opaque checkerboard of single texels (two colours), the worst case for resampling.
fn checker(w: u32) -> Raster {
    let mut data = Vec::with_capacity((w * w * 4) as usize);
    for y in 0..w {
        for x in 0..w {
            data.extend(if (x + y) % 2 == 0 {
                [230, 40, 90, 255]
            } else {
                [20, 180, 210, 255]
            });
        }
    }
    Raster {
        size: Size::new(w, w),
        data,
        colour: RgbaColour::Rec709Encoded,
    }
}

const RED: [u8; 4] = [210, 40, 30, 255];
const BLUE: [u8; 4] = [30, 60, 220, 255];
const BACKDROP: [u8; 4] = [200, 180, 90, 255];

fn pictures() -> Rasters {
    let s = |w, c| solid(w, w, c, RgbaColour::Rec709Encoded);
    Rasters(
        [
            ("ramp", opaque_ramp(64, 64)),
            ("tall", opaque_ramp(36, 64)),
            ("red", s(32, RED)),
            ("blue", s(32, BLUE)),
            ("backdrop", s(64, BACKDROP)),
            ("g", gradient(64, 64, 9)),
            ("h", gradient(64, 64, 23)),
            ("chk", checker(64)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect(),
    )
}

fn render_at(p: &FramePlan, out: Size, start: Start) -> RenderOutput {
    reference::render_with(p, &mut pictures(), out, start)
}

fn render(layers: Vec<Layer>) -> RenderOutput {
    let r = reference::render(&plan(64, 64, layers), &mut pictures(), OUT);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    r
}

fn px(r: &RenderOutput, x: usize, y: usize) -> [u8; 4] {
    let i = 4 * (y * r.size.width as usize + x);
    r.rgba8[i..i + 4].try_into().unwrap()
}

/// The largest per-channel difference of two renders of one size.
fn max_diff(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

fn near(got: [u8; 4], want: [u8; 4], tol: u8) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= tol)
}

/// A nested 1:1 timeline holding one small clip, placed with `fit: contain` in a 9:16 frame:
/// the group's base box is the frame's width, centred; outside it (the letterbox) and inside it
/// where no child draws, the group is transparent and the layer below shows, bit-exact.
#[test]
fn group_transparent_outside_children() {
    let small = clip("c1", "red", 0.5, [0.0, 0.0]);
    let p = plan(
        36,
        64,
        vec![
            clip("base", "tall", 1.0, [0.0, 0.0]),
            group("n1", 32, 32, vec![small]),
        ],
    );
    let out = Size::new(36, 64);
    let r = reference::render(&p, &mut pictures(), out);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    let base = reference::render(
        &plan(36, 64, vec![p.layers[0].clone()]),
        &mut pictures(),
        out,
    );
    // The group's 32 × 32 timeline is contained in 36 × 36 at y 14…50 (scale 1.125); its child
    // covers 8…24 of it.
    let mut shown = 0;
    for y in 0..64 {
        for x in 0..36 {
            let u = (x as f64 + 0.5) / 1.125;
            let v = (y as f64 + 0.5 - 14.0) / 1.125;
            let clear = !(7.0..=25.0).contains(&u) || !(7.0..=25.0).contains(&v);
            if clear {
                assert_eq!(px(&r, x, y), px(&base, x, y), "{x},{y}: the layer below");
            } else if (10.0..22.0).contains(&u) && (10.0..22.0).contains(&v) {
                assert!(near(px(&r, x, y), RED, 1), "{x},{y}: {:?}", px(&r, x, y));
                shown += 1;
            }
        }
    }
    assert!(shown > 100, "the child shows ({shown} px)");
}

/// The group target is `⌈nested × k⌉`, `k = out.width / frame.width`, each axis ≥ 1, scaled
/// down (aspect kept) to at most `MAX_SIDE`; so a group renders at output resolution: drawn at
/// half size its render equals its child drawn directly at half size (bit-exact, the child
/// opaque everywhere), which a group drawn at its timeline's size and boxed down would not.
#[test]
fn group_size_scales_with_output() {
    let r = |w, h| Resolution {
        width: w,
        height: h,
    };
    let full_hd = r(1920, 1080);
    assert_eq!(
        target_size(full_hd, full_hd, Size::new(960, 540)),
        Size::new(960, 540)
    );
    assert_eq!(
        target_size(full_hd, full_hd, Size::new(1920, 1080)),
        Size::new(1920, 1080)
    );
    assert_eq!(
        target_size(r(1080, 1080), r(1080, 1920), Size::new(540, 960)),
        Size::new(540, 540)
    );
    assert_eq!(
        target_size(r(1000, 333), r(3000, 2000), Size::new(1000, 667)),
        Size::new(334, 111),
        "rounded up"
    );
    assert_eq!(
        target_size(r(4096, 2048), r(1024, 1024), Size::new(4096, 4096)),
        Size::new(MAX_SIDE, 4096)
    );
    assert_eq!(
        target_size(r(10000, 10), r(100, 100), Size::new(100, 100)),
        Size::new(MAX_SIDE, 9)
    );
    assert_eq!(
        target_size(r(1920, 1080), r(1920, 1080), Size::new(1, 1)),
        Size::new(1, 1)
    );
    assert_eq!(MAX_SIDE, 8192);

    let mut child = clip("c1", "chk", 1.5, [0.0, 0.0]);
    child.transform.rotation = 10.0;
    let grouped = plan(64, 64, vec![group("n1", 64, 64, vec![child.clone()])]);
    let direct = plan(64, 64, vec![child]);
    for out in [Size::new(32, 32), Size::new(64, 64), Size::new(16, 16)] {
        let g = reference::render(&grouped, &mut pictures(), out);
        let d = reference::render(&direct, &mut pictures(), out);
        assert!(g.skipped.is_empty(), "{:?}", g.skipped);
        assert_eq!(g.rgba8, d.rgba8, "at {out:?}");
    }
    // The control: the child at the timeline's own size, boxed down by 2, is not that render.
    let full = reference::render(&direct, &mut pictures(), Size::new(64, 64)).rgba8;
    let half = reference::render(&direct, &mut pictures(), Size::new(32, 32)).rgba8;
    let boxed: Vec<u8> = (0..32 * 32 * 4)
        .map(|i| {
            let (p, c) = (i / 4, i % 4);
            let (x, y) = (2 * (p % 32), 2 * (p / 32));
            let at = |x: usize, y: usize| u32::from(full[(y * 64 + x) * 4 + c]);
            ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8
        })
        .collect();
    assert!(max_diff(&boxed, &half) > 8, "the control differs");
}

/// A group's opacity and effects apply to its composite as a whole: at opacity ½ the overlap of
/// two opaque children shows only the upper one over the layer below (never the lower one
/// through it, as two layers at ½ would); a `colorAdjust` on the group greys every child and
/// leaves the layer below untouched where the group is transparent.
#[test]
fn group_effects_and_opacity_apply_to_whole() {
    let children = || {
        vec![
            clip("c1", "red", 0.4, [-8.0, 0.0]),
            clip("c2", "blue", 0.4, [8.0, 0.0]),
        ]
    };
    let mut half = group("n1", 64, 64, children());
    half.opacity = 0.5;
    let base = || clip("base", "ramp", 1.0, [0.0, 0.0]);
    let got = render(vec![base(), half]);
    let below = render(vec![base()]);
    let layers_at_half = render(
        [base()]
            .into_iter()
            .chain(children().into_iter().map(|mut c| {
                c.opacity = 0.5;
                c
            }))
            .collect(),
    );
    // Each child is 25.6 px square, centred at x = 32 ∓ 8: red 11.2…36.8, blue 27.2…52.8,
    // both y 19.2…44.8.
    for y in 21..43 {
        for x in 28..36 {
            let b = px(&below, x, y);
            let want =
                [0, 1, 2].map(|k| ((f32::from(b[k]) + f32::from(BLUE[k])) / 2.0).round() as u8);
            let g = px(&got, x, y);
            assert!(
                near(g, [want[0], want[1], want[2], 255], 1),
                "{x},{y}: {g:?} vs {want:?}"
            );
            assert_ne!(g, px(&layers_at_half, x, y), "{x},{y}: not two layers at ½");
        }
    }

    let mut grey = group("n1", 64, 64, children());
    grey.effects = vec![desaturate()];
    let got = render(vec![base(), grey]);
    let mut greyed = 0;
    for y in 0..64 {
        for x in 0..64 {
            let p = px(&got, x, y);
            let inside = (13..51).contains(&x) && (21..43).contains(&y);
            let outside = !(10..54).contains(&x) || !(18..46).contains(&y);
            if inside {
                assert!(
                    p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1,
                    "{x},{y}: {p:?}"
                );
                greyed += 1;
            } else if outside {
                assert_eq!(p, px(&below, x, y), "{x},{y}: the layer below");
            }
        }
    }
    assert!(greyed > 600, "{greyed}");
}

/// A group of one layer drawn with blend mode `m` is that layer drawn with `m` (within 8-bit
/// rounding): `multiply` darkens the backdrop by the group's colour where the group is opaque
/// and leaves it bit-exact where it is transparent.
#[test]
fn group_blend_multiply_over_backdrop() {
    let backdrop = || clip("bd", "backdrop", 1.0, [0.0, 0.0]);
    let mut g = group("n1", 64, 64, vec![clip("c1", "blue", 0.5, [0.0, 0.0])]);
    g.blend = BlendMode::Multiply;
    let r = render(vec![backdrop(), g]);
    for y in 0..64 {
        for x in 0..64 {
            let p = px(&r, x, y);
            if (17..47).contains(&x) && (17..47).contains(&y) {
                let want = [0, 1, 2]
                    .map(|k| (f32::from(BACKDROP[k]) * f32::from(BLUE[k]) / 255.0).round() as u8);
                assert!(
                    near(p, [want[0], want[1], want[2], 255], 1),
                    "{x},{y}: {p:?}"
                );
            } else if !(15..49).contains(&x) || !(15..49).contains(&y) {
                assert_eq!(p, BACKDROP, "{x},{y}");
            }
        }
    }
    use BlendMode::*;
    for m in [Normal, Multiply, Screen, Overlay, Darken, Lighten, Add] {
        let mut child = image_layer("c1", "g", BlendMode::Normal, 0.8, 0.7, [3.0, -2.0]);
        child.kind = ItemKind::Clip;
        let mut g = group("n1", 64, 64, vec![child.clone()]);
        g.blend = m;
        child.blend = m;
        let grouped = render(vec![clip("base", "ramp", 1.0, [0.0, 0.0]), g]);
        let direct = render(vec![clip("base", "ramp", 1.0, [0.0, 0.0]), child]);
        assert!(max_diff(&grouped.rgba8, &direct.rgba8) <= 1, "{m:?}");
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Golden {
    render_version: u32,
    hashes: BTreeMap<String, String>,
}

/// Corpus project 14's frames as plans (and the project, for the corpus provider).
fn corpus_plans() -> Vec<(String, FramePlan, fin_core::Project)> {
    let case: serde_json::Value = serde_json::from_str(CORPUS_14).unwrap();
    let project = upcast_snapshot(case["project"].clone()).unwrap();
    let timeline = case["timeline"].as_str().unwrap();
    let frames: Vec<Rational> = serde_json::from_value(case["frames"].clone()).unwrap();
    frames
        .into_iter()
        .map(|t| {
            let plan = eval_frame(&project, timeline, t, None).unwrap();
            (format!("14-nested-two-deep@{t}"), plan, project.clone())
        })
        .collect()
}

/// Corpus project 14 (a nested item holding a nested item, each level transformed and keyed,
/// the inner timeline with a crossfade) renders through the corpus provider with no skips; the
/// group shows on the frames it is in; every frame's T0 hash is `golden/group.json`'s
/// (`FIN_BLESS_T0` re-blesses it).
#[test]
fn two_deep_nesting() {
    let mut got = BTreeMap::new();
    let (mut shown, mut two_deep) = (0, 0);
    for (name, plan, project) in corpus_plans() {
        let r = reference::render(&plan, &mut Corpus::new(&project), CORPUS_OUT);
        assert!(r.skipped.is_empty(), "{name}: {:?}", r.skipped);
        let nested = |l: &Layer| l.kind == ItemKind::Nested;
        if plan.layers.iter().any(nested) {
            let mut bare = plan.clone();
            bare.layers.retain(|l| !nested(l));
            let b = reference::render(&bare, &mut Corpus::new(&project), CORPUS_OUT);
            shown += usize::from(b.rgba8 != r.rgba8);
            two_deep += usize::from(
                plan.layers
                    .iter()
                    .any(|l| l.children.iter().flatten().any(nested)),
            );
        }
        if let Ok(dir) = std::env::var("FIN_REFERENCE_PNG") {
            common::write_png(&dir, &name.replace('/', "_"), CORPUS_OUT, &r.rgba8);
        }
        got.insert(name, blake3::hash(&r.rgba8).to_hex().to_string());
    }
    assert!(shown >= 5, "the group shows ({shown} frames)");
    assert!(two_deep >= 4, "two deep ({two_deep} frames)");
    if matches!(
        std::env::var("FIN_BLESS_T0").as_deref(),
        Ok("1" | "same-version")
    ) {
        let doc = json!({ "renderVersion": RENDER_VERSION, "hashes": got });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/group.json");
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

/// Two sides of a transition inside a group (partly transparent gradients, both kinds): the
/// group's content is its timeline rendered from a transparent start, so the group placed 1:1
/// on a transparent frame is that render (within 8-bit rounding), and a transition's schedule
/// is the group's own (an open transition outside it does not reach inside).
#[test]
fn nested_transition_inside_group() {
    for kind in ["crossfade", "dissolve"] {
        for p in [0.3, 0.5, 0.8] {
            let mut a = image_layer("a", "g", BlendMode::Normal, 0.9, 0.8, [-4.0, 0.0]);
            a.transition = Some(transition(kind, "equalPower", p, "out"));
            let mut b = image_layer("b", "h", BlendMode::Normal, 1.0, 0.9, [5.0, 3.0]);
            b.transition = Some(transition(kind, "equalPower", p, "in"));
            let children = vec![a, b];
            let inner = plan(64, 64, children.clone());
            let want = render_at(&inner, OUT, Start::Transparent);
            let outer = plan(64, 64, vec![group("n1", 64, 64, children)]);
            let got = render_at(&outer, OUT, Start::Transparent);
            assert!(got.skipped.is_empty(), "{:?}", got.skipped);
            assert!(max_diff(&got.rgba8, &want.rgba8) <= 1, "{kind} at {p}");
            // The inner transition mixed: neither side alone.
            for side in 0..2 {
                let mut alone = inner.clone();
                alone.layers.remove(side);
                alone.layers[0].transition = None;
                let one = render_at(&alone, OUT, Start::Transparent);
                assert!(max_diff(&got.rgba8, &one.rgba8) > 8, "{kind} at {p}: mixed");
            }
        }
    }
}

/// A group as one side of a transition is like any layer: a group holding one opaque
/// full-frame clip is that clip, bit-exact, at every progress and in both kinds; one holding a
/// partly transparent layer is within 8-bit rounding of it. At the window's ends the hidden
/// group is not drawn but its children's skips are still reported.
#[test]
fn transition_side_is_group() {
    for kind in ["crossfade", "dissolve"] {
        for p in [0.0, 0.25, 0.5, 0.9, 1.0 - 1e-6] {
            let side = |l: Layer, role: &str| {
                let mut l = l;
                l.transition = Some(transition(kind, "linear", p, role));
                l
            };
            let base = clip("base", "ramp", 1.0, [0.0, 0.0]);
            let out = side(clip("a", "red", 1.0, [0.0, 0.0]), "out");
            for (child, tol) in [
                (clip("b", "blue", 1.0, [0.0, 0.0]), 0),
                (
                    image_layer("b", "g", BlendMode::Normal, 0.8, 0.9, [2.0, 1.0]),
                    1,
                ),
            ] {
                let grouped = render(vec![
                    base.clone(),
                    out.clone(),
                    side(group("n1", 64, 64, vec![child.clone()]), "in"),
                ]);
                let direct = render(vec![base.clone(), out.clone(), side(child, "in")]);
                assert!(
                    max_diff(&grouped.rgba8, &direct.rgba8) <= tol,
                    "{kind} at {p} (tolerance {tol})"
                );
            }
        }
        // At 0 the incoming group weighs nothing: not drawn, its child's skip reported.
        let mut missing = group("n1", 64, 64, vec![clip("b", "nope", 1.0, [0.0, 0.0])]);
        missing.transition = Some(transition(kind, "linear", 0.0, "in"));
        let mut a = clip("a", "red", 1.0, [0.0, 0.0]);
        a.transition = Some(transition(kind, "linear", 0.0, "out"));
        let r = reference::render(
            &plan(64, 64, vec![a.clone(), missing]),
            &mut pictures(),
            OUT,
        );
        assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
        assert_eq!(
            (r.skipped[0].item.as_str(), r.skipped[0].code.as_str()),
            ("b", "ORIGINALS_MISSING")
        );
        a.transition = None;
        assert_eq!(r.rgba8, render(vec![a]).rgba8, "A alone");
    }
}

/// A dissolve between two groups inside a group, whose sides' alpha differ (RENDER-5): the
/// outgoing group is opaque red, the incoming one transparent but for a small blue clip. Inside
/// the outer group (a transparent start) the mix of red and transparent is red at alpha
/// `1 − s`, not a darker red, so over the frame's backdrop it reads `(1 − s)·red + s·backdrop`;
/// where both sides are opaque (equal alpha) the mix is linear light's, as before.
fn group_dissolve(p: f64) -> FramePlan {
    let side = |l: Layer, role: &str| {
        let mut l = l;
        l.transition = Some(transition("dissolve", "linear", p, role));
        l
    };
    let a = side(
        group("na", 64, 64, vec![clip("a", "red", 1.0, [0.0, 0.0])]),
        "out",
    );
    let b = side(
        group("nb", 64, 64, vec![clip("b", "blue", 0.25, [0.0, 0.0])]),
        "in",
    );
    plan(
        64,
        64,
        vec![
            clip("base", "backdrop", 1.0, [0.0, 0.0]),
            group("n0", 64, 64, vec![a, b]),
        ],
    )
}

#[test]
fn group_dissolve_weights_colour_by_alpha() {
    use fin_media::colour::convert::{from_linear, to_linear};
    for s in [0.3, 0.5, 0.8] {
        let r = reference::render(&group_dissolve(s), &mut pictures(), OUT);
        assert!(r.skipped.is_empty(), "{:?}", r.skipped);
        let f = |v: u8| f64::from(v) / 255.0;
        let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let e = [0, 1, 2].map(|k| byte((1.0 - s) * f(RED[k]) + s * f(BACKDROP[k])));
        let edge = [e[0], e[1], e[2], 255];
        for (x, y) in [(2, 2), (61, 3), (5, 58)] {
            assert!(
                near(px(&r, x, y), edge, 1),
                "{s} at ({x}, {y}): {:?} vs {edge:?}",
                px(&r, x, y)
            );
        }
        let lin = |v: u8| f64::from(to_linear(f(v) as f32));
        let c = [0, 1, 2].map(|k| {
            let m = (1.0 - s) * lin(RED[k]) + s * lin(BLUE[k]);
            byte(f64::from(from_linear(m as f32)))
        });
        let centre = [c[0], c[1], c[2], 255];
        assert!(
            near(px(&r, 32, 32), centre, 1),
            "{s} centre: {:?} vs {centre:?}",
            px(&r, 32, 32)
        );
    }
}

/// An adjustment layer inside a group adjusts only the group's layers below it (6D Decision
/// 10): the child below it is greyed, the child above it and the frame's layer below the group
/// (where the group is transparent) are untouched; lengths are the group's timeline pixels.
#[test]
fn adjustment_inside_group_adjusts_its_layers_below() {
    let base = || clip("base", "ramp", 1.0, [0.0, 0.0]);
    let below_only = render(vec![base()]);
    let g = group(
        "n1",
        64,
        64,
        vec![
            clip("c1", "red", 0.5, [-12.0, 0.0]),
            adjustment("ad1", 1.0, vec![desaturate()]),
            clip("c2", "blue", 0.25, [14.0, 0.0]),
        ],
    );
    let r = render(vec![base(), g]);
    for y in 0..64 {
        for x in 0..64 {
            let p = px(&r, x, y);
            // c1 covers x 4…36, y 16…48; c2 x 38…54, y 24…40.
            let in_c1 = (6..34).contains(&x) && (18..46).contains(&y);
            let in_c2 = (40..52).contains(&x) && (26..38).contains(&y);
            let clear = !(2..56).contains(&x) || !(14..50).contains(&y);
            if in_c1 {
                assert!(
                    p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1,
                    "{x},{y}: grey {p:?}"
                );
            } else if in_c2 {
                assert!(near(p, BLUE, 1), "{x},{y}: above, untouched {p:?}");
            } else if clear {
                assert_eq!(p, px(&below_only, x, y), "{x},{y}: the frame's layer below");
            }
        }
    }
    // The same adjustment in the frame greys the layer below too.
    let flat = render(vec![base(), adjustment("ad1", 1.0, vec![desaturate()])]);
    assert_ne!(px(&flat, 1, 1), px(&below_only, 1, 1));
    // A blur inside a 128 × 128 group drawn at 64 × 64 spreads as far, in frame pixels, as a
    // blur of half the radius in the frame: lengths are the group's timeline pixels.
    let blurred = |radius: f64, nested: u32| {
        let children = vec![
            clip("c1", "red", 0.5, [0.0, 0.0]),
            adjustment("ad1", 1.0, vec![blur(radius)]),
        ];
        render(vec![base(), group("n1", nested, nested, children)])
    };
    let in_big = blurred(8.0, 128);
    let (right, wrong) = (
        max_diff(&in_big.rgba8, &blurred(4.0, 64).rgba8),
        max_diff(&in_big.rgba8, &blurred(8.0, 64).rgba8),
    );
    assert!(right <= 4 && right * 4 < wrong, "{right} vs {wrong}");
}

/// A chain of nested groups `depth` timelines deep (the root counted), each level a picture
/// and the next group, every level offset and scaled a little.
fn chain(depth: usize) -> Layer {
    assert!(depth >= 2);
    let mut inner: Option<Layer> = None;
    for level in (1..depth).rev() {
        let mut children = vec![image_layer(
            &format!("i{level}"),
            if level % 2 == 0 { "g" } else { "h" },
            BlendMode::Normal,
            0.9,
            0.9,
            [1.0, -1.0],
        )];
        children.extend(inner.take());
        let mut g = group(&format!("n{level}"), 64, 64, children);
        g.transform.scale = [0.95, 0.95];
        g.transform.position = [1.5, 0.5];
        inner = Some(g);
    }
    inner.unwrap()
}

/// Drops a deep layer tree without recursing (a derived drop recurses once per level).
fn drop_flat(l: Layer) {
    let mut stack = vec![l];
    while let Some(mut l) = stack.pop() {
        stack.extend(l.children.take().into_iter().flatten());
    }
}

/// Groups nest as deep as eval's `MAX_NESTING` (timelines, the root counted) and every level
/// draws; one deeper is skipped `NESTED_CYCLE` (drawn: false) as eval would refuse it. The walk
/// keeps an explicit stack: a plan thousands of groups deep renders on a 256 KiB thread.
#[test]
fn sixteen_deep_ok() {
    let ok = plan(
        64,
        64,
        vec![clip("base", "ramp", 1.0, [0.0, 0.0]), chain(MAX_NESTING)],
    );
    let r = reference::render(&ok, &mut pictures(), OUT);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    let shallower = plan(64, 64, vec![ok.layers[0].clone(), chain(MAX_NESTING - 1)]);
    let s = reference::render(&shallower, &mut pictures(), OUT);
    assert_ne!(r.rgba8, s.rgba8, "the deepest level draws");

    let deep = plan(64, 64, vec![ok.layers[0].clone(), chain(MAX_NESTING + 1)]);
    let r = reference::render(&deep, &mut pictures(), OUT);
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    let k = &r.skipped[0];
    assert_eq!(
        (k.item.as_str(), k.code.as_str(), k.drawn),
        (format!("n{}", MAX_NESTING).as_str(), "NESTED_CYCLE", false)
    );
    assert_eq!(k.details["maxDepth"], MAX_NESTING);

    let very_deep = plan(64, 64, vec![chain(5000)]);
    // WASI runs no threads: the stack bound is checked natively.
    #[cfg(not(target_os = "wasi"))]
    std::thread::scope(|s| {
        let h = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn_scoped(s, || reference::render(&very_deep, &mut pictures(), OUT))
            .unwrap();
        let r = h.join().unwrap();
        assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
        assert_eq!(r.skipped[0].code, "NESTED_CYCLE");
    });
    for p in [ok, shallower, deep, very_deep] {
        p.layers.into_iter().for_each(drop_flat);
    }
}

/// The size rule's corners: `k` is the output's horizontal scale, so an output squeezed
/// vertically keeps the nested timeline's full height and one squeezed horizontally draws the
/// group at `k` on both axes (vertically undersampled, Decision 11's documented limitation);
/// each axis rounds up on its own.
#[test]
fn group_size_rules_asymmetric_and_rounded() {
    let r = |w, h| Resolution {
        width: w,
        height: h,
    };
    let square = r(64, 64);
    assert_eq!(
        target_size(square, square, Size::new(64, 32)),
        Size::new(64, 64)
    );
    assert_eq!(
        target_size(square, square, Size::new(32, 64)),
        Size::new(32, 32)
    );
    assert_eq!(
        target_size(r(1001, 999), r(1920, 1080), Size::new(1280, 720)),
        Size::new(668, 666)
    );
    assert_eq!(
        target_size(r(7, 5), r(3, 3), Size::new(2, 2)),
        Size::new(5, 4)
    );
    assert_eq!(
        target_size(r(1, 1), r(1920, 1080), Size::new(640, 360)),
        Size::new(1, 1)
    );
    // (Both asymmetric outputs are rendered by both compositors in `t1_cases`.)
}

/// A provider of `pictures()` that also gives clip `turned` a 90°-rotated video frame with
/// 2:1 pixels.
struct Turned {
    rasters: Rasters,
    frame: Yuv420,
}

impl Turned {
    fn new() -> Turned {
        Turned {
            rasters: pictures(),
            frame: pattern(3, 160, 96, 7),
        }
    }
}

impl PictureProvider for Turned {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        if l.source.as_ref().map(|s| s.asset.as_str()) != Some("turned") {
            return self.rasters.picture(l);
        }
        let (w, h) = (160u32, 96u32);
        Ok(Picture::Yuv(SourceFrame {
            format: PixelFormat::I420,
            size: Size::new(w, h),
            planes: [&self.frame.y, &self.frame.u, &self.frame.v],
            strides: [w as usize, w.div_ceil(2) as usize, w.div_ceil(2) as usize],
            colour: ColourTags::BT709.resolve_defaults(h),
            hdr: None,
            rotation: Rotation::R90,
            pixel_aspect: Rational::new(2, 1).unwrap(),
            display: None,
        }))
    }
}

/// A rotated child with non-square pixels draws in a group as it does in the frame (within
/// rounding): the group is display-oriented, its child's rotation and pixel aspect are the
/// child's own.
#[test]
fn rotated_non_square_child_in_group() {
    let mut child = clip("c1", "turned", 0.9, [2.0, 1.0]);
    child.transform.rotation = 7.0;
    for out in [OUT, Size::new(32, 32)] {
        let grouped = plan(64, 64, vec![group("n1", 64, 64, vec![child.clone()])]);
        let direct = plan(64, 64, vec![child.clone()]);
        let g = reference::render(&grouped, &mut Turned::new(), out);
        let d = reference::render(&direct, &mut Turned::new(), out);
        assert!(g.skipped.is_empty(), "{:?}", g.skipped);
        assert!(
            max_diff(&g.rgba8, &d.rgba8) <= 1,
            "{out:?}: {}",
            max_diff(&g.rgba8, &d.rgba8)
        );
    }
}

/// The group budget (one definition for both compositors): a frame's group accumulations
/// (16 bytes a texel: a GPU `rgba16float` ping-pong pair, or the reference's `f32` RGBA), those
/// open and those the pool keeps for reuse, never pass `GROUP_BUDGET`; a target of a size
/// freed earlier in the frame is reused, not charged again; a refusal takes nothing.
#[test]
fn budget_accounts_active_and_retained_targets() {
    assert_eq!(BYTES_PER_TEXEL, 16);
    assert_eq!(GROUP_BUDGET, 1 << 30);
    let uhd = Size::new(3840, 2160);
    assert_eq!(Budget::bytes(uhd, 1), 3840 * 2160 * 16);
    let mut b = Budget::default();
    b.take(uhd, 2).unwrap();
    assert_eq!(b.used(), Budget::bytes(uhd, 2));
    b.give(uhd, 2);
    b.take(uhd, 1).unwrap();
    assert_eq!(b.used(), Budget::bytes(uhd, 2), "reused, not charged");
    // Open 4K groups: eight fit (the two freed and six more); a ninth does not.
    b.take(uhd, 7).unwrap();
    assert_eq!(b.used(), Budget::bytes(uhd, 8));
    let before = b.used();
    let e = b.take(uhd, 1).unwrap_err();
    assert_eq!(e, Budget::bytes(uhd, 9));
    assert_eq!(b.used(), before, "a refusal takes nothing");
    // Freed targets of another size are still held: they count.
    let mut b = Budget::default();
    b.take(Size::new(4096, 4096), 1).unwrap();
    b.give(Size::new(4096, 4096), 1);
    b.take(Size::new(4096, 4095), 1).unwrap();
    b.give(Size::new(4096, 4095), 1);
    assert_eq!(
        b.used(),
        Budget::bytes(Size::new(4096, 4096), 1) + Budget::bytes(Size::new(4096, 4095), 1)
    );
    // 256 MiB each: two more of a third size reach 1 GiB less a few rows, a third passes it.
    assert!(b.take(Size::new(4096, 4094), 3).is_err());
    b.take(Size::new(4096, 4094), 2).unwrap();
    assert!(b.used() <= GROUP_BUDGET);
    // 8K: one group with a transition inside fits; an 8192² one with a transition does not.
    assert!(Budget::default().take(Size::new(7680, 4320), 2).is_ok());
    assert!(Budget::default().take(Size::new(8192, 8192), 2).is_err());
}

/// A small root nesting a timeline whose group (with a transition inside: two accumulations)
/// would pass the budget is refused before anything is allocated: the group is skipped
/// `MEDIA_LIMIT {limit: groupMemory}` (not drawn), its children are not walked, and the frame
/// is the one without it.
fn over_budget() -> (FramePlan, FramePlan) {
    let mut a = clip("a", "red", 0.001, [0.0, 0.0]);
    a.transition = Some(transition("crossfade", "linear", 0.5, "out"));
    let mut b = clip("b", "blue", 0.001, [0.0, 0.0]);
    b.transition = Some(transition("crossfade", "linear", 0.5, "in"));
    let base = clip("base", "ramp", 1.0, [0.0, 0.0]);
    let huge = group("n1", 8192, 8192, vec![a, b]);
    (
        plan(64, 64, vec![base.clone(), huge]),
        plan(64, 64, vec![base]),
    )
}

fn assert_over_budget(r: &RenderOutput, without: &RenderOutput) {
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    let k = &r.skipped[0];
    assert_eq!(
        (k.item.as_str(), k.code.as_str(), k.drawn),
        ("n1", "MEDIA_LIMIT", false)
    );
    assert_eq!(
        k.details,
        json!({
            "limit": "groupMemory",
            "timeline": "tl-n1",
            "bytes": Budget::bytes(Size::new(8192, 8192), 2),
            "budget": GROUP_BUDGET,
        })
    );
    assert_eq!(r.rgba8, without.rgba8);
}

#[test]
fn group_memory_refused_before_allocating() {
    let (p, without) = over_budget();
    let r = reference::render(&p, &mut pictures(), OUT);
    assert_over_budget(&r, &reference::render(&without, &mut pictures(), OUT));
}

/// Records what the walk tells the provider.
#[derive(Default)]
struct Recording {
    rasters: Rasters,
    nests: Vec<(Resolution, Size)>,
    asked: Vec<String>,
}

impl PictureProvider for Recording {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        self.asked.push(l.item.clone());
        self.rasters.picture(l)
    }

    fn nest(&mut self, frame: Resolution, out: Size) {
        self.nests.push((frame, out));
    }
}

/// The provider is told each group's frame and target size before its children's pictures and
/// the parent's again after them (a source module sizes its rasters by them); a group that
/// lands nowhere fetches nothing and reports nothing; one without children is `noSource`; a
/// group's mask whose matte the provider cannot give is reported on the drawn group.
#[test]
fn provider_follows_groups() {
    let inner = group("n2", 32, 16, vec![clip("c2", "blue", 1.0, [0.0, 0.0])]);
    let outer = group(
        "n1",
        128,
        64,
        vec![clip("c1", "red", 1.0, [0.0, 0.0]), inner],
    );
    let p = plan(
        64,
        64,
        vec![clip("base", "ramp", 1.0, [0.0, 0.0]), outer.clone()],
    );
    let mut rec = Recording {
        rasters: pictures(),
        ..Recording::default()
    };
    let r = reference::render(&p, &mut rec, OUT);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    let res = |w, h| Resolution {
        width: w,
        height: h,
    };
    assert_eq!(
        rec.nests,
        [
            (res(128, 64), Size::new(128, 64)),
            (res(32, 16), Size::new(32, 16)),
            (res(128, 64), Size::new(128, 64)),
            (res(64, 64), OUT),
        ]
    );
    assert_eq!(rec.asked, ["base", "c1", "c2"]);

    let mut nowhere = outer.clone();
    nowhere.crop.left = 1.0;
    let mut rec = Recording {
        rasters: pictures(),
        ..Recording::default()
    };
    let r = reference::render(&plan(64, 64, vec![nowhere]), &mut rec, OUT);
    assert!(r.skipped.is_empty() && rec.asked.is_empty() && rec.nests.is_empty());

    let mut empty = outer.clone();
    empty.children = None;
    let r = reference::render(&plan(64, 64, vec![empty]), &mut pictures(), OUT);
    assert_eq!(r.skipped.len(), 1);
    assert_eq!(r.skipped[0].details, json!({ "reason": "noSource" }));

    let mut masked = outer;
    masked.mask = serde_json::from_value(
        json!({ "matte": "m1", "invert": false, "feather": 0.0, "choke": 0.0, "time": "0" }),
    )
    .unwrap();
    let r = reference::render(&plan(64, 64, vec![masked]), &mut pictures(), OUT);
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    assert!(r.skipped[0].drawn, "the group draws, unmasked");
}

/// A project whose nested timeline nests its parent still answers `NESTED_CYCLE` at eval (the
/// compositor never sees a cycle: a plan is a tree).
#[test]
fn nested_cycle_answers_nested_cycle() {
    let case: serde_json::Value = serde_json::from_str(CORPUS_14).unwrap();
    let mut project = case["project"].clone();
    project["timelines"][2]["tracks"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": "t9",
            "kind": "video",
            "name": "T9",
            "items": [{
                "id": "n9",
                "start": "0",
                "duration": "10",
                "kind": "nested",
                "timeline": "tl1",
                "sourceIn": "0"
            }]
        }));
    let project = upcast_snapshot(project).unwrap();
    let e = eval_frame(&project, "tl1", Rational::from_int(4), None).unwrap_err();
    assert_eq!(e.code, "NESTED_CYCLE", "{e:?}");
}

// The GPU (`FIN_GPU`, as `gpu.rs`).

/// A fresh provider for each render.
#[cfg(not(target_os = "wasi"))]
type Provider = Box<dyn Fn() -> Box<dyn PictureProvider>>;

/// Every group case both compositors render: its name, plan, provider, output size and start.
#[cfg(not(target_os = "wasi"))]
fn t1_cases() -> Vec<(String, FramePlan, Provider, Size, Start)> {
    let pics = || Box::new(pictures()) as Box<dyn PictureProvider>;
    let mut cases: Vec<(String, FramePlan, Size, Start)> = Vec::new();
    let base = || clip("base", "ramp", 1.0, [0.0, 0.0]);
    let tall = plan(
        36,
        64,
        vec![
            clip("base", "tall", 1.0, [0.0, 0.0]),
            group("n1", 32, 32, vec![clip("c1", "red", 0.5, [0.0, 0.0])]),
        ],
    );
    cases.push((
        "transparent-outside".into(),
        tall,
        Size::new(36, 64),
        Start::OpaqueBlack,
    ));
    let mut child = clip("c1", "chk", 1.5, [0.0, 0.0]);
    child.transform.rotation = 10.0;
    let scaled = plan(64, 64, vec![group("n1", 64, 64, vec![child])]);
    for out in [Size::new(32, 32), Size::new(16, 16)] {
        cases.push((
            format!("scaled-{}", out.width),
            scaled.clone(),
            out,
            Start::OpaqueBlack,
        ));
    }
    let children = || {
        vec![
            clip("c1", "red", 0.4, [-8.0, 0.0]),
            image_layer("c2", "g", BlendMode::Normal, 0.8, 0.6, [8.0, 2.0]),
        ]
    };
    let mut half = group("n1", 64, 64, children());
    half.opacity = 0.5;
    cases.push((
        "opacity".into(),
        plan(64, 64, vec![base(), half]),
        OUT,
        Start::OpaqueBlack,
    ));
    let mut fx = group("n1", 96, 80, children());
    fx.effects = vec![desaturate(), blur(3.0)];
    fx.transform.rotation = 12.0;
    cases.push((
        "effects".into(),
        plan(64, 64, vec![base(), fx]),
        OUT,
        Start::OpaqueBlack,
    ));
    for m in [
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Add,
    ] {
        let mut g = group("n1", 64, 64, children());
        g.blend = m;
        g.opacity = 0.8;
        cases.push((
            format!("blend-{m:?}"),
            plan(64, 64, vec![base(), g]),
            OUT,
            Start::OpaqueBlack,
        ));
    }
    for kind in ["crossfade", "dissolve"] {
        let mut a = image_layer("a", "g", BlendMode::Normal, 0.9, 0.8, [-4.0, 0.0]);
        a.transition = Some(transition(kind, "equalPower", 0.4, "out"));
        let mut b = image_layer("b", "h", BlendMode::Normal, 1.0, 0.9, [5.0, 3.0]);
        b.transition = Some(transition(kind, "equalPower", 0.4, "in"));
        let inside = plan(
            64,
            64,
            vec![base(), group("n1", 64, 64, vec![a.clone(), b])],
        );
        cases.push((format!("inside-{kind}"), inside, OUT, Start::OpaqueBlack));
        let mut g = group("n1", 64, 64, children());
        g.transition = Some(transition(kind, "linear", 0.6, "in"));
        let side = plan(64, 64, vec![base(), a, g]);
        cases.push((format!("side-{kind}"), side, OUT, Start::OpaqueBlack));
    }
    cases.push((
        "dissolve-alpha".into(),
        group_dissolve(0.4),
        OUT,
        Start::OpaqueBlack,
    ));
    let adjusted = group(
        "n1",
        128,
        128,
        vec![
            clip("c1", "red", 0.5, [-12.0, 0.0]),
            adjustment("ad1", 0.8, vec![desaturate(), blur(6.0)]),
            clip("c2", "blue", 0.25, [14.0, 0.0]),
        ],
    );
    cases.push((
        "adjustment".into(),
        plan(64, 64, vec![base(), adjusted]),
        OUT,
        Start::OpaqueBlack,
    ));
    let deep = plan(64, 64, vec![base(), chain(MAX_NESTING)]);
    cases.push(("sixteen-deep".into(), deep, OUT, Start::OpaqueBlack));
    let asym = plan(64, 64, vec![base(), group("n1", 64, 64, children())]);
    for out in [Size::new(64, 32), Size::new(32, 64)] {
        cases.push((
            format!("asymmetric-{}x{}", out.width, out.height),
            asym.clone(),
            out,
            Start::OpaqueBlack,
        ));
    }
    let transparent = plan(64, 64, vec![group("n1", 64, 64, children())]);
    cases.push((
        "transparent-start".into(),
        transparent,
        OUT,
        Start::Transparent,
    ));
    let mut out: Vec<(String, FramePlan, Provider, Size, Start)> = cases
        .into_iter()
        .map(|(n, p, s, st)| (n, p, Box::new(pics) as Provider, s, st))
        .collect();
    let mut turned = clip("c1", "turned", 0.9, [2.0, 1.0]);
    turned.transform.rotation = 7.0;
    let turned = plan(64, 64, vec![base(), group("n1", 96, 64, vec![turned])]);
    let provider = || Box::new(Turned::new()) as Box<dyn PictureProvider>;
    out.push((
        "rotated-non-square".into(),
        turned,
        Box::new(provider),
        OUT,
        Start::OpaqueBlack,
    ));
    for (name, p, project) in corpus_plans() {
        let provider = move || Box::new(Corpus::new(&project)) as Box<dyn PictureProvider>;
        out.push((name, p, Box::new(provider), CORPUS_OUT, Start::OpaqueBlack));
    }
    out
}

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

/// The GPU within T1 of the reference on every group case, with the same skips.
#[cfg(not(target_os = "wasi"))]
#[test]
fn group_within_t1() {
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
}

/// The GPU's groups come from the texture pool and go back when the group is drawn: 16
/// timelines deep renders, a second render allocates nothing, and eight sibling groups hold no
/// more textures than one.
#[cfg(not(target_os = "wasi"))]
#[test]
fn sixteen_deep_ok_pool_bounded() {
    use fin_compositor::Compositor;

    let Some(gpu) = gpu() else { return };
    let base = || clip("base", "ramp", 1.0, [0.0, 0.0]);
    let deep = plan(64, 64, vec![base(), chain(MAX_NESTING)]);
    let mut c = Compositor::new(&gpu);
    let first = c.render(&gpu, &deep, &mut pictures(), OUT).unwrap();
    assert!(first.skipped.is_empty(), "{:?}", first.skipped);
    let stats = c.pool_stats();
    let again = c.render(&gpu, &deep, &mut pictures(), OUT).unwrap();
    assert_eq!(again, first);
    assert_eq!(c.pool_stats(), stats, "recycled");

    // Eight sibling groups, each holding a small clip, hold the textures of one group and the
    // same eight clips: the group targets go back to the pool once each group is drawn (a
    // layer's own levels and scratch are the frame's until it ends, grouped or not).
    let siblings = |groups: usize| {
        let mut layers = vec![base()];
        for k in 0..8 {
            let mut c = clip(&format!("c{k}"), "red", 0.3, [0.0, 0.0]);
            let at = [k as f64 * 4.0 - 16.0, 0.0];
            if k < groups {
                let mut g = group(&format!("n{k}"), 64, 64, vec![c]);
                g.transform.position = at;
                layers.push(g);
            } else {
                c.transform.position = at;
                layers.push(c);
            }
        }
        plan(64, 64, layers)
    };
    let mut one = Compositor::new(&gpu);
    one.render(&gpu, &siblings(1), &mut pictures(), OUT)
        .unwrap();
    let mut eight = Compositor::new(&gpu);
    let r = eight
        .render(&gpu, &siblings(8), &mut pictures(), OUT)
        .unwrap();
    assert!(r.skipped.is_empty());
    let owned = |s: fin_compositor::PoolStats| (s.textures, s.bytes, s.created);
    assert_eq!(
        owned(eight.pool_stats()),
        owned(one.pool_stats()),
        "groups go back to the pool"
    );
}

/// The budget's refusal on the GPU: the same skip, nothing allocated for the group (the pool
/// holds what the frame without it holds).
#[cfg(not(target_os = "wasi"))]
#[test]
fn group_memory_refused_before_allocating_gpu() {
    use fin_compositor::Compositor;

    let Some(gpu) = gpu() else { return };
    let (p, without) = over_budget();
    let mut c = Compositor::new(&gpu);
    let r = c.render(&gpu, &p, &mut pictures(), OUT).unwrap();
    let mut bare = Compositor::new(&gpu);
    let w = bare.render(&gpu, &without, &mut pictures(), OUT).unwrap();
    assert_over_budget(&r, &w);
    assert_eq!(c.pool_stats(), bare.pool_stats());
}

/// A draw that fails inside a group (a picture past the GPU's texture limit) still leaves the
/// provider in the root's frame and size: the walk restores it on every exit.
#[cfg(not(target_os = "wasi"))]
#[test]
fn provider_context_restored_on_error_gpu() {
    use fin_compositor::Compositor;

    let Some(gpu) = gpu() else { return };
    let mut rasters = pictures();
    rasters.0.insert(
        "wide".into(),
        solid(65536, 1, [10, 20, 30, 255], RgbaColour::Rec709Encoded),
    );
    let mut rec = Recording {
        rasters,
        ..Recording::default()
    };
    let inner = group("n1", 128, 64, vec![clip("w", "wide", 1.0, [0.0, 0.0])]);
    let p = plan(64, 64, vec![clip("base", "ramp", 1.0, [0.0, 0.0]), inner]);
    let mut c = Compositor::new(&gpu);
    let e = c.render(&gpu, &p, &mut rec, OUT).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    let res = Resolution {
        width: 64,
        height: 64,
    };
    assert_eq!(
        rec.nests.first(),
        Some(&(
            Resolution {
                width: 128,
                height: 64
            },
            Size::new(128, 64)
        ))
    );
    assert_eq!(rec.nests.last(), Some(&(res, OUT)), "{:?}", rec.nests);
}
