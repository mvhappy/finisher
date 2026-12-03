//! `colorAdjust` (6D Task 9, Decision 6) in both compositors: exposure, temperature and tint,
//! saturation in linear light, contrast in encoded space, on straight colour with alpha left
//! as it is. The 4C defaults render bit-identically to no effect; the GPU is within T1 of the
//! reference over a sweep of each parameter.

use crate::common;

use std::collections::BTreeMap;

use common::cases;
use common::pictures::{
    Rasters, gradient, image_layer, opaque_ramp, picture_cases, plan, premultiply, solid,
};
use fin_compositor::stages::colour_adjust::ColourAdjust;
use fin_compositor::stages::{Resources, StageChain, StageContext};
use fin_compositor::{RgbaColour, Start, reference};
use fin_core::eval::{EffectPlan, FramePlan, PlanValue, eval_frame};
use fin_core::{
    Asset, AssetKind, BlendMode, Effect, ImageInfo, Interp, Item, ItemBody, Keyframe, ParamValue,
    Rational, Resolution, Timeline, Track, TrackKind, new_project,
};
use fin_media::Size;

fn colour_adjust(params: &[(&str, f64)]) -> EffectPlan {
    EffectPlan {
        id: "fx1".into(),
        kind: "colorAdjust".into(),
        params: params
            .iter()
            .map(|(k, v)| (k.to_string(), PlanValue::Number(*v)))
            .collect(),
    }
}

/// `plan` with `fx` after every layer's effects.
fn with_effect(p: &FramePlan, fx: &EffectPlan) -> FramePlan {
    let mut p = p.clone();
    for l in &mut p.layers {
        l.effects.push(fx.clone());
    }
    p
}

/// One 8 × 8 raster of `texel` (premultiplied) filling an 8 × 8 frame, through `colorAdjust`
/// with `params`, from `start`: the centre pixel.
fn adjusted(texel: [u8; 4], params: &[(&str, f64)], start: Start) -> [u8; 4] {
    let mut p = plan(
        8,
        8,
        vec![image_layer(
            "i1",
            "s",
            BlendMode::Normal,
            1.0,
            1.0,
            [0.0, 0.0],
        )],
    );
    p.layers[0].effects = vec![colour_adjust(params)];
    let mut src = Rasters(BTreeMap::from([(
        "s".into(),
        solid(8, 8, texel, RgbaColour::Rec709Encoded),
    )]));
    let r = reference::render_with(&p, &mut src, Size::new(8, 8), start);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    let i = (4 * 8 + 4) * 4;
    [r.rgba8[i], r.rgba8[i + 1], r.rgba8[i + 2], r.rgba8[i + 3]]
}

fn opaque(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

fn rgb(p: [u8; 4]) -> [u8; 3] {
    [p[0], p[1], p[2]]
}

fn code(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn near(got: [u8; 3], want: [f64; 3]) -> bool {
    got.iter()
        .zip(want)
        .all(|(&g, w)| (i32::from(g) - i32::from(code(w))).abs() <= 1)
}

/// The stage `fx` builds on a 8 × 8 picture.
fn stage_of(fx: &EffectPlan) -> StageChain {
    let mut l = image_layer("i1", "s", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    l.effects = vec![fx.clone()];
    let context = StageContext {
        level: 0,
        processed: Size::new(8, 8),
        axis_scale: [1.0, 1.0],
        input_level: 0,
        rotation: fin_media::Rotation::R0,
        part: None,
        frame: None,
    };
    let (chain, issues) = StageChain::build(&l, context, &Resources::default());
    assert!(issues.is_empty(), "{issues:?}");
    chain
}

/// Absent params and the registry's defaults written out leave every pixel bit-identical
/// (every corpus case, every picture case), with no skip; the defaults build no pass.
#[test]
fn defaults_identity_bit_exact() {
    let defaults = colour_adjust(&[
        ("exposure", 0.0),
        ("contrast", 0.0),
        ("saturation", 1.0),
        ("temperature", 0.0),
        ("tint", 0.0),
    ]);
    for fx in [colour_adjust(&[]), defaults] {
        assert_eq!(ColourAdjust::of(&fx), ColourAdjust::DEFAULT);
        assert!(stage_of(&fx).stages.iter().all(|s| s.passes.is_empty()));
        for c in cases() {
            let want = reference::render(&c.plan, &mut c.patterns(), c.size());
            let got = reference::render(&with_effect(&c.plan, &fx), &mut c.patterns(), c.size());
            assert_eq!(got.rgba8, want.rgba8, "{}", c.name);
            assert_eq!(got.skipped, want.skipped, "{}", c.name);
        }
        for c in picture_cases() {
            let want = reference::render_with(&c.plan, &mut c.rasters.clone(), c.out, c.start);
            let got = reference::render_with(
                &with_effect(&c.plan, &fx),
                &mut c.rasters.clone(),
                c.out,
                c.start,
            );
            assert_eq!(got.rgba8, want.rgba8, "{}", c.name);
            assert_eq!(got.skipped, want.skipped, "{}", c.name);
        }
    }
}

/// +1 EV doubles linear light: encoded 0.5 is linear 0.1895, doubled 0.3790, encoded 0.6674
/// (`0.5 × 2^(1/2.4)`). Code 128 (0.50196) gives 0.67003, code 171. The stage's uniform is the
/// exact factor 2.
#[test]
fn exposure_plus_one_doubles_linear() {
    let lin = libm::pow(0.5, 2.4);
    assert!((lin - 0.1895).abs() < 1e-4 && (2.0 * lin - 0.3790).abs() < 1e-4);
    assert!((libm::pow(2.0 * lin, 1.0 / 2.4) - 0.6674).abs() < 1e-4);
    assert_eq!(
        adjusted(opaque([128; 3]), &[("exposure", 1.0)], Start::OpaqueBlack),
        [171, 171, 171, 255]
    );
    let u = stage_of(&colour_adjust(&[("exposure", 1.0)])).stages[0].uniforms();
    assert_eq!(u[0], 2.0);
    assert_eq!(&u[1..4], &[1.0, 1.0, 1.0]);
}

/// Saturation 0 is Rec.709 luminance in linear light, re-encoded, on every channel.
#[test]
fn saturation_zero_is_luminance() {
    for c in [[200u8, 40, 90], [10, 250, 30], [0, 0, 255], [128, 128, 128]] {
        let got = adjusted(opaque(c), &[("saturation", 0.0)], Start::OpaqueBlack);
        assert_eq!(got[0], got[1], "{c:?} {got:?}");
        assert_eq!(got[1], got[2], "{c:?} {got:?}");
        let l = c.map(|v| libm::pow(f64::from(v) / 255.0, 2.4));
        let y = 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
        let e = libm::pow(y, 1.0 / 2.4);
        assert!(near(rgb(got), [e; 3]), "{c:?}: {got:?} vs {e}");
    }
}

/// Contrast −1 maps every encoded value to mid-grey exactly, whatever the picture.
#[test]
fn contrast_minus_one_is_mid_grey() {
    let ramp = opaque_ramp(16, 16);
    let mut p = plan(
        16,
        16,
        vec![image_layer(
            "i1",
            "r",
            BlendMode::Normal,
            1.0,
            1.0,
            [0.0, 0.0],
        )],
    );
    p.layers[0].effects = vec![colour_adjust(&[("contrast", -1.0), ("exposure", 0.7)])];
    let mut src = Rasters(BTreeMap::from([("r".into(), ramp)]));
    let r = reference::render(&p, &mut src, Size::new(16, 16));
    let grey = (0.5f32 * 255.0).round_ties_even() as u8;
    for px in r.rgba8.chunks(4) {
        assert_eq!(px, [grey, grey, grey, 255]);
    }
}

/// Temperature +1 warms (red gain 1.1, blue 0.9 in linear light, green unchanged); −1 cools;
/// tint +1 is magenta (red and blue × 1.05, green × 0.9).
#[test]
fn temperature_warms() {
    let grey = opaque([128, 128, 128]);
    let enc = |gain: f64| libm::pow(libm::pow(128.0 / 255.0, 2.4) * gain, 1.0 / 2.4);
    let warm = adjusted(grey, &[("temperature", 1.0)], Start::OpaqueBlack);
    assert!(warm[0] > 128 && warm[1] == 128 && warm[2] < 128, "{warm:?}");
    assert!(near(rgb(warm), [enc(1.1), enc(1.0), enc(0.9)]), "{warm:?}");
    let cool = adjusted(grey, &[("temperature", -1.0)], Start::OpaqueBlack);
    assert!(near(rgb(cool), [enc(0.9), enc(1.0), enc(1.1)]), "{cool:?}");
    let magenta = adjusted(grey, &[("tint", 1.0)], Start::OpaqueBlack);
    assert!(
        near(rgb(magenta), [enc(1.05), enc(0.9), enc(1.05)]),
        "{magenta:?}"
    );
    let u = stage_of(&colour_adjust(&[("temperature", 1.0), ("tint", 1.0)])).stages[0].uniforms();
    assert_eq!(&u[..4], &[1.0, 1.15, 0.9, 0.95]);
}

/// The stage reads the plan's values: an exposure keyframed 0 → 2 EV over 2 s renders as no
/// effect at 0 s and as a static +1 EV at 1 s.
#[test]
fn keyframed_exposure_follows_plan() {
    let mut p = new_project("p1".into(), "Colour".into(), Rational::from_int(30)).unwrap();
    let mut asset = Asset {
        id: "s".into(),
        kind: AssetKind::Image,
        location: fin_core::AssetLocation::project("s.png"),
        fingerprint: "fp-s".into(),
        content_hash: None,
        bin: None,
        duration: None,
        video: None,
        audio: None,
        image: None,
        lottie: None,
        font: None,
        lut: None,
    };
    asset.image = Some(ImageInfo {
        width: 16,
        height: 16,
    });
    p.assets.insert("s".into(), asset);
    let mut item = Item::new(
        "i1",
        Rational::from_int(0),
        Rational::from_int(4),
        ItemBody::Image { asset: "s".into() },
    );
    item.common.effects = vec![Effect {
        id: "fx1".into(),
        kind: "colorAdjust".into(),
        enabled: true,
        params: BTreeMap::new(),
    }];
    let key = |id: &str, at: i64, v: f64| Keyframe {
        id: id.into(),
        at: Rational::from_int(at),
        value: ParamValue::Number(v),
        interp: Interp::Linear,
    };
    item.common.keyframes.insert(
        "effects.fx1.exposure".into(),
        vec![key("k1", 0, 0.0), key("k2", 2, 2.0)],
    );
    let mut track = Track::new("v1", TrackKind::Video, "V1");
    track.items = vec![item];
    p.timelines = vec![Timeline {
        id: "tl1".into(),
        name: "tl1".into(),
        rate: Rational::from_int(30),
        resolution: Resolution {
            width: 16,
            height: 16,
        },
        markers: Vec::new(),
        tracks: vec![track],
    }];
    let rasters = Rasters(BTreeMap::from([("s".into(), gradient(16, 16, 5))]));
    let out = Size::new(16, 16);
    let render = |plan: &FramePlan| reference::render(plan, &mut rasters.clone(), out);

    let at0 = eval_frame(&p, "tl1", Rational::from_int(0), None).unwrap();
    let at1 = eval_frame(&p, "tl1", Rational::from_int(1), None).unwrap();
    let exposure = |f: &FramePlan| f.layers[0].effects[0].params.get("exposure").cloned();
    assert_eq!(exposure(&at0), Some(PlanValue::Number(0.0)));
    assert_eq!(exposure(&at1), Some(PlanValue::Number(1.0)));

    let mut bare = at0.clone();
    bare.layers[0].effects.clear();
    assert_eq!(render(&at0).rgba8, render(&bare).rgba8);
    let mut fixed = bare.clone();
    fixed.layers[0].effects = vec![colour_adjust(&[("exposure", 1.0)])];
    let got = render(&at1);
    assert_eq!(got.rgba8, render(&fixed).rgba8);
    assert_ne!(got.rgba8, render(&bare).rgba8);
}

/// A half-transparent layer keeps its alpha; the colour is adjusted on straight values and
/// re-premultiplied. Contrast is not homogeneous, so a pass that skipped the un-premultiply
/// would land elsewhere: straight 100/255 at alpha 128 (premultiplied code 50, straight
/// 50/128), +1 EV then contrast +0.5, times 128/255.
#[test]
fn alpha_untouched_premultiplied() {
    let (c, a) = (100u8, 128u8);
    let texel = [premultiply(c, a), premultiply(c, a), premultiply(c, a), a];
    let params = [("exposure", 1.0), ("contrast", 0.5)];
    let got = adjusted(texel, &params, Start::Transparent);
    assert_eq!(got[3], a);
    let s = f64::from(texel[0]) / f64::from(a);
    let e = libm::pow(libm::pow(s, 2.4) * 2.0, 1.0 / 2.4);
    let want = ((e - 0.5) * 1.5 + 0.5) * f64::from(a) / 255.0;
    assert!(near(rgb(got), [want; 3]), "{got:?} vs {want}");
    // Adjusting the premultiplied value instead is far off (more than one code).
    let p = f64::from(texel[0]) / 255.0;
    let wrong =
        ((libm::pow(libm::pow(p, 2.4) * 2.0, 1.0 / 2.4) - 0.5) * 1.5 + 0.5) * f64::from(a) / 255.0;
    assert!((code(wrong) as i32 - code(want) as i32).abs() > 1);
    // Alpha 0 stays transparent black.
    assert_eq!(
        adjusted([0; 4], &[("contrast", -1.0)], Start::Transparent),
        [0; 4]
    );
}

/// Contrast +0.5 on code 64 (straight, opaque): `(64/255 − 0.5)·1.5 + 0.5` = 0.12647, code 32;
/// the uniforms are `[2^exposure, gains…]`, `[saturation, 1 + contrast, 0, 0]`.
#[test]
fn contrast_half_hand_computed() {
    let want: f64 = (64.0 / 255.0 - 0.5) * 1.5 + 0.5;
    assert!((want - 0.12647).abs() < 1e-5);
    let got = adjusted(opaque([64; 3]), &[("contrast", 0.5)], Start::OpaqueBlack);
    let w = code(want);
    assert_eq!(got, [w, w, w, 255]);
    let u =
        stage_of(&colour_adjust(&[("contrast", 0.5), ("saturation", 1.5)])).stages[0].uniforms();
    assert_eq!(&u[4..], &[1.5, 1.5, 0.0, 0.0]);
}

/// A black layer under contrast +1 is −0.5 encoded before the clamp: clamped at 0, a 50 %
/// layer of it over white is exactly half white, code 128 (−0.5 would give a darker fringe,
/// code 64).
fn contrast_over_white() -> (FramePlan, Rasters) {
    let white = image_layer("w", "w", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    let mut black = image_layer("k", "k", BlendMode::Normal, 0.5, 1.0, [0.0, 0.0]);
    black.effects = vec![colour_adjust(&[("contrast", 1.0)])];
    let rasters = Rasters(BTreeMap::from([
        (
            "w".into(),
            solid(8, 8, [255, 255, 255, 255], RgbaColour::Rec709Encoded),
        ),
        (
            "k".into(),
            solid(8, 8, [0, 0, 0, 255], RgbaColour::Rec709Encoded),
        ),
    ]));
    (plan(8, 8, vec![white, black]), rasters)
}

#[test]
fn contrast_clamped_at_zero() {
    let (p, mut src) = contrast_over_white();
    let r = reference::render(&p, &mut src, Size::new(8, 8));
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    for px in r.rgba8.chunks(4) {
        assert_eq!(px, [128, 128, 128, 255]);
    }
}

/// Plan values outside the registry's ranges (a keyframe bézier can overshoot) are clamped to
/// them, and a non-finite one is the default: each renders as its clamped value, with finite
/// uniforms.
fn out_of_range() -> Vec<(EffectPlan, EffectPlan)> {
    [
        ("exposure", 300.0, 4.0),
        ("exposure", -300.0, -4.0),
        ("contrast", 5.0, 1.0),
        ("contrast", -5.0, -1.0),
        ("saturation", 9.0, 2.0),
        ("saturation", -3.0, 0.0),
        ("temperature", 1e9, 1.0),
        ("tint", -7.0, -1.0),
        ("exposure", f64::INFINITY, 0.0),
        ("contrast", f64::NAN, 0.0),
    ]
    .into_iter()
    .map(|(k, over, clamped)| (colour_adjust(&[(k, over)]), colour_adjust(&[(k, clamped)])))
    .collect()
}

#[test]
fn out_of_range_params_clamped() {
    let mut fx = colour_adjust(&[]);
    for (k, v) in [
        ("exposure", 300.0),
        ("contrast", -5.0),
        ("saturation", 9.0),
        ("temperature", 1e9),
        ("tint", -7.0),
    ] {
        fx.params.insert(k.into(), PlanValue::Number(v));
    }
    let want = ColourAdjust {
        exposure: 4.0,
        contrast: -1.0,
        saturation: 2.0,
        temperature: 1.0,
        tint: -1.0,
    };
    assert_eq!(ColourAdjust::of(&fx), want);
    for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            ColourAdjust::of(&colour_adjust(&[("exposure", v)])),
            ColourAdjust::DEFAULT
        );
    }
    for (over, clamped) in out_of_range() {
        let u = stage_of(&over)
            .stages
            .iter()
            .flat_map(|s| s.uniforms())
            .collect::<Vec<_>>();
        assert!(u.iter().all(|v| v.is_finite()), "{over:?}: {u:?}");
        let (got, want) = (gradient_render(&over), gradient_render(&clamped));
        assert_eq!(got, want, "{over:?}");
    }
}

/// The gradient over a transparent start through `fx`, on the reference.
fn gradient_render(fx: &EffectPlan) -> Vec<u8> {
    let c = gradient_case(fx);
    reference::render_with(&c.plan, &mut c.rasters.clone(), c.out, c.start).rgba8
}

fn gradient_case(fx: &EffectPlan) -> common::pictures::PictureCase {
    let mut p = plan(
        32,
        32,
        vec![image_layer(
            "i1",
            "s",
            BlendMode::Normal,
            1.0,
            1.0,
            [0.0, 0.0],
        )],
    );
    p.layers[0].effects = vec![fx.clone()];
    common::pictures::PictureCase {
        name: "gradient".into(),
        plan: p,
        rasters: Rasters(BTreeMap::from([("s".into(), gradient(32, 32, 7))])),
        out: Size::new(32, 32),
        start: Start::Transparent,
    }
}

/// The sweep the GPU test renders: each parameter at its low end, a middle value and its high
/// end (exposure also at ±4 EV; saturation 0, 0.5, 2), on an alpha-ramped gradient over a
/// transparent start and on an opaque ramp minified (processed below level 0).
#[cfg(not(target_os = "wasi"))]
fn sweep() -> Vec<common::pictures::PictureCase> {
    use common::pictures::{PictureCase, Raster};
    let sets: Vec<(&str, f64)> = [
        ("exposure", vec![-4.0, -1.0, 0.4, 1.0, 4.0]),
        ("contrast", vec![-1.0, 0.3, 1.0]),
        ("saturation", vec![0.0, 0.5, 2.0]),
        ("temperature", vec![-1.0, 0.5, 1.0]),
        ("tint", vec![-1.0, -0.4, 1.0]),
    ]
    .into_iter()
    .flat_map(|(k, vs)| vs.into_iter().map(move |v| (k, v)))
    .collect();
    let pictures: [(&str, Raster, f64, Start); 2] = [
        ("gradient", gradient(32, 32, 7), 1.0, Start::Transparent),
        (
            "ramp-minified",
            opaque_ramp(64, 64),
            0.4,
            Start::OpaqueBlack,
        ),
    ];
    let mut out = Vec::new();
    for (k, v) in &sets {
        for (name, raster, scale, start) in &pictures {
            let mut p = plan(
                32,
                32,
                vec![image_layer(
                    "i1",
                    "s",
                    BlendMode::Normal,
                    1.0,
                    *scale,
                    [0.0, 0.0],
                )],
            );
            p.layers[0].effects = vec![colour_adjust(&[(k, *v)])];
            out.push(PictureCase {
                name: format!("colour-adjust-{k}-{v}-{name}"),
                plan: p,
                rasters: Rasters(BTreeMap::from([("s".into(), raster.clone())])),
                out: Size::new(32, 32),
                start: *start,
            });
        }
    }
    out
}

#[cfg(not(target_os = "wasi"))]
mod gpu {
    use super::*;
    use fin_compositor::compare::{passes, t1};
    use fin_compositor::stages::colour_adjust::SHADER;
    use fin_compositor::{AdapterChoice, Compositor, Gpu, Stage};

    fn gpu() -> Option<Gpu> {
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

    /// Each parameter swept on the GPU is within T1 of the reference (the same skips); the
    /// defaults render the GPU's own bytes without the effect.
    #[test]
    fn colour_adjust_within_t1() {
        let Some(gpu) = gpu() else { return };
        let mut c = Compositor::new(&gpu);
        let mut failed = Vec::new();
        for case in sweep() {
            let want =
                reference::render_with(&case.plan, &mut case.rasters.clone(), case.out, case.start);
            let got = c
                .render_with(
                    &gpu,
                    &case.plan,
                    &mut case.rasters.clone(),
                    case.out,
                    case.start,
                )
                .unwrap();
            assert_eq!(got.skipped, want.skipped, "{}", case.name);
            assert_ne!(
                want.rgba8,
                reference::render_with(
                    &{
                        let mut p = case.plan.clone();
                        p.layers[0].effects.clear();
                        p
                    },
                    &mut case.rasters.clone(),
                    case.out,
                    case.start
                )
                .rgba8,
                "{}: the effect changes the picture",
                case.name
            );
            let m = t1(&want.rgba8, &got.rgba8);
            eprintln!(
                "{:<48} psnr {:>7.2} dB  max {:>2}  over2 {:.5}",
                case.name, m.psnr, m.max_abs, m.over_2
            );
            if !passes(&m) {
                failed.push((case.name.clone(), m));
            }
        }
        assert!(
            failed.is_empty(),
            "outside T1 on {:?}: {failed:?}",
            gpu.info()
        );
        assert!(c.pipeline_stages().contains(&Stage::Effect(SHADER)));

        for p in picture_cases() {
            let plain = c
                .render_with(&gpu, &p.plan, &mut p.rasters.clone(), p.out, p.start)
                .unwrap();
            let got = c
                .render_with(
                    &gpu,
                    &with_effect(&p.plan, &colour_adjust(&[])),
                    &mut p.rasters.clone(),
                    p.out,
                    p.start,
                )
                .unwrap();
            assert_eq!(
                got.rgba8, plain.rgba8,
                "{}: defaults change nothing",
                p.name
            );
        }
    }

    /// Contrast's result is clamped at 0 on the GPU too: half black over white is code 128.
    #[test]
    fn contrast_clamped_at_zero_gpu() {
        let Some(gpu) = gpu() else { return };
        let mut c = Compositor::new(&gpu);
        let (p, mut src) = contrast_over_white();
        let r = c.render(&gpu, &p, &mut src, Size::new(8, 8)).unwrap();
        assert!(r.skipped.is_empty(), "{:?}", r.skipped);
        for px in r.rgba8.chunks(4) {
            assert_eq!(px, [128, 128, 128, 255]);
        }
    }

    /// Out-of-range and non-finite plan values on the GPU render as their clamped values
    /// (no NaN or infinity reaches the pass), within T1 of the reference.
    #[test]
    fn out_of_range_params_clamped_gpu() {
        let Some(gpu) = gpu() else { return };
        let mut c = Compositor::new(&gpu);
        let mut render = |fx: &EffectPlan| {
            let case = gradient_case(fx);
            c.render_with(
                &gpu,
                &case.plan,
                &mut case.rasters.clone(),
                case.out,
                case.start,
            )
            .unwrap()
            .rgba8
        };
        for (over, clamped) in out_of_range() {
            let got = render(&over);
            assert_eq!(got, render(&clamped), "{over:?}");
            let m = t1(&gradient_render(&over), &got);
            assert!(passes(&m), "{over:?}: {m:?}");
        }
    }
}
