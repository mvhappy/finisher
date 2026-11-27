//! Masks (6D Task 16, Decision 9; spec §11.3): a layer's alpha is multiplied by its `matte`
//! asset's range-expanded luma, sampled through the inverse of the source's display rotation
//! (and pixel aspect) onto the picture, choked (a min filter), feathered (a Gaussian) and
//! inverted, after the layer's effects and before crop and coverage; an adjustment layer's
//! matte is contain-fitted to the frame and multiplies its mix weight (Decision 10); a nested
//! group is masked like any picture. A missing matte draws the layer unmasked with a drawn
//! `MATTE_MISSING` skip. The GPU is within T1 of the reference (`FIN_GPU`, as `gpu.rs`).

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::chains::effect;
use common::corpus::Corpus;
use common::pictures::{Raster, Rasters, image_layer, opaque_ramp, plan, solid};
use fin_compositor::stages::blur::gauss;
use fin_compositor::{
    LayerIssue, MattePicture, Picture, PictureProvider, RenderOutput, RgbaColour, SourceFrame,
    Start, reference,
};
use fin_core::eval::{EffectPlan, FramePlan, ItemKind, Layer, MaskPlan, PlanValue, eval_frame};
use fin_core::{BlendMode, Rational, upcast_snapshot};
use fin_media::{ColourTags, PixelFormat, RENDER_VERSION, Range, Rotation, Size};
use serde::Deserialize;
use serde_json::json;

const CORPUS_03: &str =
    include_str!("../../fin-core/tests/eval_corpus/projects/03-bezier-mask.json");

const GOLDEN: &str = include_str!("golden/mask.json");

/// `golden/mask.json`'s key of [`dilate_case`]'s T0 hash.
const DILATE_T0: &str = "negative-choke@-1";

/// The output corpus project 03 (a 1080 × 1920 timeline) renders at.
const CORPUS_OUT: Size = Size {
    width: 108,
    height: 192,
};

/// A flat white limited-range I420 picture, with its display rotation and pixel aspect.
#[derive(Clone)]
struct Flat {
    size: Size,
    y: Vec<u8>,
    c: Vec<u8>,
    rotation: Rotation,
    pixel_aspect: Rational,
}

impl Flat {
    fn new(w: u32, h: u32, rotation: Rotation, pixel_aspect: Rational) -> Flat {
        let n = (w.div_ceil(2) * h.div_ceil(2)) as usize;
        Flat {
            size: Size::new(w, h),
            y: vec![235; (w * h) as usize],
            c: vec![128; n],
            rotation,
            pixel_aspect,
        }
    }
}

/// Rasters for image layers, flat pictures for clip layers, mattes by asset id (any other
/// matte is `MATTE_MISSING {item, matte}`).
#[derive(Clone, Default)]
struct Masks {
    rasters: Rasters,
    clips: BTreeMap<String, Flat>,
    mattes: BTreeMap<String, Arc<MattePicture>>,
}

impl PictureProvider for Masks {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        if l.kind == ItemKind::Clip {
            let f = &self.clips[&l.source.as_ref().unwrap().asset];
            let cw = f.size.width.div_ceil(2) as usize;
            return Ok(Picture::Yuv(SourceFrame {
                format: PixelFormat::I420,
                size: f.size,
                planes: [&f.y, &f.c, &f.c],
                strides: [f.size.width as usize, cw, cw],
                colour: ColourTags::BT709.resolve_defaults(f.size.height),
                hdr: None,
                rotation: f.rotation,
                pixel_aspect: f.pixel_aspect,
                display: None,
            }));
        }
        self.rasters.picture(l)
    }

    fn matte(&mut self, l: &Layer, m: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        self.mattes
            .get(&m.matte)
            .cloned()
            .ok_or_else(|| LayerIssue {
                code: "MATTE_MISSING".into(),
                details: json!({ "item": l.item, "matte": m.matte }),
            })
    }
}

/// A matte of `w × h` whose texel `(x, y)` is `f(x, y)`.
fn matte(w: u32, h: u32, range: Range, mut f: impl FnMut(u32, u32) -> u8) -> Arc<MattePicture> {
    let mut luma = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            luma.push(f(x, y));
        }
    }
    Arc::new(MattePicture {
        size: Size::new(w, h),
        luma,
        range,
    })
}

fn mask_of(matte: &str, choke: f64, feather: f64, invert: bool) -> MaskPlan {
    MaskPlan {
        matte: matte.into(),
        feather,
        choke,
        invert,
        time: Rational::zero(),
    }
}

fn masked(mut l: Layer, m: MaskPlan) -> Layer {
    l.mask = Some(m);
    l
}

/// An image layer of `asset` drawn 1:1 in the frame.
fn image(asset: &str) -> Layer {
    image_layer("i1", asset, BlendMode::Normal, 1.0, 1.0, [0.0, 0.0])
}

/// A clip layer of `asset` filling the frame.
fn clip(asset: &str) -> Layer {
    let mut l = image(asset);
    l.item = "c1".into();
    l.kind = ItemKind::Clip;
    l
}

fn white(w: u32, h: u32) -> Raster {
    solid(w, h, [255; 4], RgbaColour::Rec709Encoded)
}

fn provider(rasters: Vec<(&str, Raster)>, mattes: Vec<(&str, Arc<MattePicture>)>) -> Masks {
    Masks {
        rasters: Rasters(
            rasters
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        ),
        mattes: mattes
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        ..Masks::default()
    }
}

/// The reference from a transparent start (so alpha reads back as the mask), with no skip.
fn render_alpha(p: &FramePlan, src: &Masks, out: Size) -> RenderOutput {
    let r = reference::render_with(p, &mut src.clone(), out, Start::Transparent);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    r
}

fn alpha(r: &RenderOutput, x: u32, y: u32) -> u8 {
    r.rgba8[(4 * (y * r.size.width + x) + 3) as usize]
}

/// Limited-range luma is expanded (`(Y − 16) / 219`, clamped to 0…1), full range is `Y / 255`.
#[test]
fn matte_luma_range_expanded() {
    let lumas = [16u8, 235, 126, 0, 255, 70, 200, 128];
    for (range, want) in [
        (Range::Limited, [0u8, 255, 128, 0, 255, 63, 214, 130]),
        (Range::Full, lumas),
    ] {
        let src = provider(
            vec![("w", white(8, 2))],
            vec![("m1", matte(8, 2, range, |x, _| lumas[x as usize]))],
        );
        let p = plan(
            8,
            2,
            vec![masked(image("w"), mask_of("m1", 0.0, 0.0, false))],
        );
        let r = render_alpha(&p, &src, Size::new(8, 2));
        for (x, w) in want.iter().enumerate() {
            let got = alpha(&r, x as u32, 1);
            assert!(got.abs_diff(*w) <= 1, "{range:?} x = {x}: {got} for {w}");
        }
    }
}

/// `choke` is a min filter of `choke` timeline px rounded to whole processed px: at scale 1,
/// choke 1 removes a 1-px line and takes a pixel off each side of a 5-px band; the same choke
/// is the same on screen at twice the output size.
#[test]
fn choke_min_filter_radius() {
    let line = |x: u32, _| {
        if x == 5 || (9..14).contains(&x) {
            255
        } else {
            0
        }
    };
    let src = provider(
        vec![("w", white(16, 4))],
        vec![("m1", matte(16, 4, Range::Full, line))],
    );
    for (choke, out, want) in [
        (0.0, 1, vec![5, 9, 10, 11, 12, 13]),
        (1.0, 1, vec![10, 11, 12]),
        (1.0, 2, vec![10, 11, 12]),
        (2.0, 1, vec![11]),
        (3.0, 1, vec![]),
    ] {
        let p = plan(
            16,
            4,
            vec![masked(image("w"), mask_of("m1", choke, 0.0, false))],
        );
        let r = render_alpha(&p, &src, Size::new(16 * out, 4 * out));
        let lit: Vec<u32> = (0..16)
            .filter(|&x| alpha(&r, x * out + out / 2, 2 * out) > 127)
            .collect();
        assert_eq!(lit, want, "choke {choke} at ×{out}");
    }
}

/// The line matte of the choke cases (16 × 4: a 1-px line at x = 5, a 5-px band at 9…13).
fn line_matte() -> Arc<MattePicture> {
    let line = |x: u32, _| {
        if x == 5 || (9..14).contains(&x) {
            255
        } else {
            0
        }
    };
    matte(16, 4, Range::Full, line)
}

/// The T0 case of a negative choke: the line matte choked by −1 timeline px at scale 1.
fn dilate_case() -> (FramePlan, Masks, Size) {
    let src = provider(vec![("w", white(16, 4))], vec![("m1", line_matte())]);
    let p = plan(
        16,
        4,
        vec![masked(image("w"), mask_of("m1", -1.0, 0.0, false))],
    );
    (p, src, Size::new(16, 4))
}

/// A negative `choke` grows the edge (owner, 2026-11-15: a max filter of radius `|choke|`
/// timeline px rounded to whole processed px, as After Effects' Mask Expansion and Resolve's
/// Shrink/Grow): at scale 1, choke −1 turns the 1-px line into 3 px and the 5-px band into 7,
/// the same on screen at twice the output size; −2 joins them. The −1 case's T0 hash is
/// `golden/mask.json`'s (`corpus_bezier_mask_t0` blesses it).
#[test]
fn negative_choke_dilates() {
    let src = provider(vec![("w", white(16, 4))], vec![("m1", line_matte())]);
    for (choke, out, want) in [
        (-1.0, 1, vec![4, 5, 6, 8, 9, 10, 11, 12, 13, 14]),
        (-1.0, 2, vec![4, 5, 6, 8, 9, 10, 11, 12, 13, 14]),
        (-2.0, 1, (3..16).collect()),
        (-0.4, 1, vec![5, 9, 10, 11, 12, 13]),
    ] {
        let p = plan(
            16,
            4,
            vec![masked(image("w"), mask_of("m1", choke, 0.0, false))],
        );
        let r = render_alpha(&p, &src, Size::new(16 * out, 4 * out));
        let lit: Vec<u32> = (0..16)
            .filter(|&x| alpha(&r, x * out + out / 2, 2 * out) > 127)
            .collect();
        assert_eq!(lit, want, "choke {choke} at ×{out}");
        // At ×1 the matte is drawn 1:1, so the grown mask is hard (×2 samples it bilinearly).
        for x in (0..16).filter(|_| out == 1) {
            let a = alpha(&r, x, 2);
            assert!(a == 0 || a == 255, "choke {choke}, x = {x}: {a}");
        }
    }
    let (p, src, out) = dilate_case();
    let r = render_alpha(&p, &src, out);
    let golden: Golden = serde_json::from_str(GOLDEN).unwrap();
    assert_eq!(
        golden.hashes.get(DILATE_T0).map(String::as_str),
        Some(blake3::hash(&r.rgba8).to_hex().as_str()),
        "T0 hash moved: bump RENDER_VERSION and re-bless with FIN_BLESS_T0=1"
    );
}

/// Choke moves the edge first and the feather is centred on the moved edge (as the pro
/// editors' expansion and feather combine): a step choked by ±4 timeline px then feathered is
/// exactly the step moved by ∓4 feathered, its 50 % contour between the last lit pixel and the
/// first unlit one.
#[test]
fn choke_then_feather_centred_on_moved_edge() {
    let step = |e: u32| matte(64, 2, Range::Full, move |x, _| if x < e { 255 } else { 0 });
    for (choke, edge) in [(4.0, 28), (-4.0, 36), (0.0, 32)] {
        let src = provider(
            vec![("w", white(64, 2))],
            vec![("m1", step(32)), ("moved", step(edge))],
        );
        let render = |matte: &str, choke: f64| {
            let p = plan(
                64,
                2,
                vec![masked(image("w"), mask_of(matte, choke, 6.0, false))],
            );
            render_alpha(&p, &src, Size::new(64, 2))
        };
        let (got, want) = (render("m1", choke), render("moved", 0.0));
        assert_eq!(got.rgba8, want.rgba8, "choke {choke}");
        let (lit, unlit) = (alpha(&got, edge - 1, 1), alpha(&got, edge, 1));
        assert!(lit > 127 && unlit < 128, "choke {choke}: {lit}, {unlit}");
        assert!(
            (u32::from(lit) + u32::from(unlit)).abs_diff(255) <= 1,
            "choke {choke}: the contour is centred ({lit} + {unlit})"
        );
        assert!(alpha(&got, edge - 4, 1) < 255 && alpha(&got, edge + 3, 1) > 0);
    }
}

/// `feather` is the Gaussian of `σ = feather / 3` timeline px (Decision 8's taps): across a
/// hard edge the mask is the step convolved with the taps, samples clamped to the edge.
#[test]
fn feather_gaussian_sigma() {
    let src = provider(
        vec![("w", white(32, 2))],
        vec![(
            "m1",
            matte(32, 2, Range::Full, |x, _| if x < 16 { 255 } else { 0 }),
        )],
    );
    let p = plan(
        32,
        2,
        vec![masked(image("w"), mask_of("m1", 0.0, 6.0, false))],
    );
    let r = render_alpha(&p, &src, Size::new(32, 2));
    let taps = gauss(2.0).taps;
    assert_eq!(taps.len(), 7);
    let step = |i: i64| f64::from(u8::from(i.clamp(0, 31) < 16));
    for x in 0..32i64 {
        let mut want = step(x) * f64::from(taps[0]);
        for (i, t) in taps.iter().enumerate().skip(1) {
            want += (step(x - i as i64) + step(x + i as i64)) * f64::from(*t);
        }
        let want = (want * 255.0).round() as u8;
        let got = alpha(&r, x as u32, 1);
        assert!(got.abs_diff(want) <= 1, "x = {x}: {got} for {want}");
    }
    assert!(
        alpha(&r, 14, 1) < 255 && alpha(&r, 17, 1) > 0,
        "the edge is soft"
    );
}

/// `invert` flips the mask: a mask and its inverse add up to opaque.
#[test]
fn invert_flips() {
    let ramp = |x: u32, y: u32| (x * 30 + y * 7) as u8;
    let src = provider(
        vec![("w", white(8, 4))],
        vec![("m1", matte(8, 4, Range::Full, ramp))],
    );
    let render = |invert| {
        let p = plan(
            8,
            4,
            vec![masked(image("w"), mask_of("m1", 0.0, 0.0, invert))],
        );
        render_alpha(&p, &src, Size::new(8, 4))
    };
    let (plain, inverted) = (render(false), render(true));
    for y in 0..4 {
        for x in 0..8 {
            let sum = u32::from(alpha(&plain, x, y)) + u32::from(alpha(&inverted, x, y));
            assert!(sum.abs_diff(255) <= 1, "({x}, {y}): {sum}");
            assert!(u32::from(alpha(&plain, x, y)).abs_diff(ramp(x, y).into()) <= 1);
        }
    }
}

/// A matte is in display orientation: on a source shown rotated (coded 16 × 8, rotated 90°,
/// 180° or 270°) a matte whose top half is white masks the displayed top half; on a source
/// with 2:1 pixels (coded 8 × 16 shown 16 × 16) a matte whose left half is white masks the
/// displayed left half.
#[test]
fn matte_display_orientation() {
    let top = matte(8, 16, Range::Full, |_, y| if y < 8 { 255 } else { 0 });
    for rotation in [Rotation::R90, Rotation::R180, Rotation::R270] {
        let (w, h) = if rotation == Rotation::R180 {
            (8, 16)
        } else {
            (16, 8)
        };
        let mut src = provider(vec![], vec![("m1", top.clone())]);
        src.clips
            .insert("v".into(), Flat::new(w, h, rotation, Rational::from_int(1)));
        let p = plan(
            8,
            16,
            vec![masked(clip("v"), mask_of("m1", 0.0, 0.0, false))],
        );
        let r = render_alpha(&p, &src, Size::new(8, 16));
        for (x, y) in [(1, 1), (6, 2), (2, 6), (5, 7)] {
            assert_eq!(alpha(&r, x, y), 255, "{rotation:?} ({x}, {y})");
        }
        for (x, y) in [(1, 9), (6, 10), (2, 14), (5, 15)] {
            assert_eq!(alpha(&r, x, y), 0, "{rotation:?} ({x}, {y})");
        }
    }
    let left = matte(16, 16, Range::Full, |x, _| if x < 8 { 255 } else { 0 });
    let mut src = provider(vec![], vec![("m1", left)]);
    src.clips.insert(
        "v".into(),
        Flat::new(8, 16, Rotation::R0, Rational::from_int(2)),
    );
    let p = plan(
        16,
        16,
        vec![masked(clip("v"), mask_of("m1", 0.0, 0.0, false))],
    );
    let r = render_alpha(&p, &src, Size::new(16, 16));
    for y in [0, 7, 15] {
        assert_eq!(alpha(&r, 2, y), 255, "pixel aspect, left at {y}");
        assert_eq!(alpha(&r, 6, y), 255, "pixel aspect, left at {y}");
        assert_eq!(alpha(&r, 9, y), 0, "pixel aspect, right at {y}");
        assert_eq!(alpha(&r, 14, y), 0, "pixel aspect, right at {y}");
    }
}

fn blur(radius: f64) -> EffectPlan {
    EffectPlan {
        params: BTreeMap::from([("radius".into(), PlanValue::Number(radius))]),
        ..effect("fxBlur", "blur")
    }
}

/// An opaque picture, white on the left half and black on the right.
fn halves(w: u32, h: u32) -> Raster {
    let mut data = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            data.extend(if x < w / 2 { [255; 4] } else { [0, 0, 0, 255] });
        }
    }
    Raster {
        size: Size::new(w, h),
        data,
        colour: RgbaColour::Rec709Encoded,
    }
}

/// The matte runs after the effects (a blurred layer's mask edge stays hard while its picture
/// is soft) and before crop and coverage (a crop still cuts the masked picture).
#[test]
fn mask_after_effects_before_crop() {
    let src = provider(
        vec![("p", halves(32, 32))],
        vec![(
            "m1",
            matte(32, 32, Range::Full, |_, y| if y < 16 { 255 } else { 0 }),
        )],
    );
    let mut l = masked(image("p"), mask_of("m1", 0.0, 0.0, false));
    l.effects = vec![blur(6.0)];
    let r = render_alpha(&plan(32, 32, vec![l.clone()]), &src, Size::new(32, 32));
    for x in 0..32 {
        assert_eq!(alpha(&r, x, 15), 255, "x = {x}: above the mask edge");
        assert_eq!(alpha(&r, x, 16), 0, "x = {x}: below it");
    }
    let red = |x: u32| r.rgba8[(4 * (8 * 32 + x)) as usize];
    assert!(red(13) < 255 && red(18) > 0, "the picture is blurred");
    l.crop.right = 0.25;
    let r = render_alpha(&plan(32, 32, vec![l]), &src, Size::new(32, 32));
    assert_eq!(alpha(&r, 23, 4), 255, "inside the crop");
    assert_eq!(alpha(&r, 24, 4), 0, "the crop cuts the masked picture");
    assert_eq!(alpha(&r, 10, 20), 0, "masked inside the crop");
}

/// A matte the provider cannot give draws the layer unmasked, reported as a drawn part skip.
#[test]
fn matte_missing_draws_unmasked() {
    let src = provider(vec![("w", white(8, 4))], vec![]);
    let p = plan(
        8,
        4,
        vec![masked(image("w"), mask_of("gone", 0.0, 2.0, true))],
    );
    let r = reference::render_with(&p, &mut src.clone(), Size::new(8, 4), Start::Transparent);
    let plain = render_alpha(&plan(8, 4, vec![image("w")]), &src, Size::new(8, 4));
    assert_eq!(r.rgba8, plain.rgba8, "unmasked");
    let skips: Vec<_> = r
        .skipped
        .iter()
        .map(|s| (s.item.as_str(), s.code.as_str(), &s.details, s.drawn))
        .collect();
    assert_eq!(
        skips,
        [(
            "i1",
            "MATTE_MISSING",
            &json!({ "item": "i1", "matte": "gone", "mask": "gone" }),
            true
        )]
    );
}

fn corpus_case() -> (fin_core::Project, String, Vec<Rational>) {
    let case: serde_json::Value = serde_json::from_str(CORPUS_03).unwrap();
    let project = upcast_snapshot(case["project"].clone()).unwrap();
    let timeline = case["timeline"].as_str().unwrap().to_string();
    let frames = serde_json::from_value(case["frames"].clone()).unwrap();
    (project, timeline, frames)
}

/// A mask whose matte names an asset that is not a `matte` (an old free string, or another
/// kind) is `MATTE_MISSING {reason: notAMatte}`: the layer draws unmasked.
#[test]
fn old_free_string_matte_not_a_matte() {
    let (project, timeline, _) = corpus_case();
    for name in ["a2", "matte-of-4b"] {
        let mut plan = eval_frame(&project, &timeline, Rational::from_int(1), None).unwrap();
        plan.layers[0].mask.as_mut().unwrap().matte = name.into();
        let r = reference::render(&plan, &mut Corpus::new(&project), CORPUS_OUT);
        let mut bare = plan.clone();
        bare.layers[0].mask = None;
        let b = reference::render(&bare, &mut Corpus::new(&project), CORPUS_OUT);
        assert_eq!(r.rgba8, b.rgba8, "{name}: unmasked");
        assert_eq!(r.skipped.len(), 1, "{name}: {:?}", r.skipped);
        let s = &r.skipped[0];
        assert_eq!((s.code.as_str(), s.drawn), ("MATTE_MISSING", true));
        assert_eq!(
            s.details,
            json!({ "item": "c1", "matte": name, "reason": "notAMatte", "mask": name })
        );
    }
}

fn desaturate() -> EffectPlan {
    EffectPlan {
        params: serde_json::from_value(json!({ "saturation": 0.0 })).unwrap(),
        ..effect("fxColour", "colorAdjust")
    }
}

fn adjustment(opacity: f64, mask: Option<MaskPlan>) -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": "ad1",
        "kind": "adjustment",
        "track": "V9",
        "local": "0",
        "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": opacity,
        "blend": "normal"
    }))
    .unwrap();
    l.effects = vec![desaturate()];
    l.mask = mask;
    l
}

/// The adjustment layer cases: a ramp under a desaturating adjustment layer whose 8 × 8 matte
/// (left half white) is contain-fitted to the 16 × 8 frame (columns 4 to 12).
fn adjustment_src() -> Masks {
    provider(
        vec![("ramp", opaque_ramp(16, 8))],
        vec![(
            "m1",
            matte(8, 8, Range::Full, |x, _| if x < 4 { 255 } else { 0 }),
        )],
    )
}

/// An adjustment layer's mask is in frame space (Decision 10): its matte contain-fitted to the
/// frame multiplies the mix weight, 0 outside the matte's box (1 when inverted).
#[test]
fn adjustment_mask_frame_space() {
    let src = adjustment_src();
    let out = Size::new(16, 8);
    let render = |layers: Vec<Layer>| {
        let r = reference::render(&plan(16, 8, layers), &mut src.clone(), out);
        assert!(r.skipped.is_empty(), "{:?}", r.skipped);
        r
    };
    let base = || image("ramp");
    let none = render(vec![base()]);
    let full = render(vec![base(), adjustment(1.0, None)]);
    let half = render(vec![base(), adjustment(0.5, None)]);
    let px =
        |r: &RenderOutput, x: u32, y: u32| r.rgba8[(4 * (y * 16 + x)) as usize..][..4].to_vec();
    for (invert, opacity) in [(false, 1.0), (true, 1.0), (false, 0.5)] {
        let m = mask_of("m1", 0.0, 0.0, invert);
        let got = render(vec![base(), adjustment(opacity, Some(m))]);
        let adjusted = if opacity < 1.0 { &half } else { &full };
        for y in 0..8 {
            for x in 0..16 {
                let inside = (4..8).contains(&x);
                let want = if inside != invert { adjusted } else { &none };
                assert_eq!(
                    px(&got, x, y),
                    px(want, x, y),
                    "invert {invert} opacity {opacity} at ({x}, {y})"
                );
            }
        }
    }
}

/// An adjustment layer's mask grows in frame space with a negative choke (Decision 10's
/// path): choke −1 timeline px widens the matte's lit columns 4…7 to 3…8, past the matte's
/// box (which reads 0) on the left.
#[test]
fn adjustment_mask_negative_choke() {
    let src = adjustment_src();
    let out = Size::new(16, 8);
    let render = |layers: Vec<Layer>| {
        let r = reference::render(&plan(16, 8, layers), &mut src.clone(), out);
        assert!(r.skipped.is_empty(), "{:?}", r.skipped);
        r
    };
    let base = || image("ramp");
    let none = render(vec![base()]);
    let full = render(vec![base(), adjustment(1.0, None)]);
    let got = render(vec![
        base(),
        adjustment(1.0, Some(mask_of("m1", -1.0, 0.0, false))),
    ]);
    let px =
        |r: &RenderOutput, x: u32, y: u32| r.rgba8[(4 * (y * 16 + x)) as usize..][..4].to_vec();
    for y in 0..8 {
        for x in 0..16 {
            let want = if (3..9).contains(&x) { &full } else { &none };
            assert_eq!(px(&got, x, y), px(want, x, y), "({x}, {y})");
        }
    }
}

/// A 16 × 8 nested group drawn 1:1 in a 16 × 8 frame, of `children`.
fn group(children: Vec<Layer>) -> Layer {
    let mut g: Layer = serde_json::from_value(json!({
        "item": "n1",
        "kind": "nested",
        "track": "V2",
        "local": "0",
        "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1,
        "blend": "normal",
        "nested": { "timeline": "tl2", "time": "0", "resolution": { "width": 16, "height": 8 } }
    }))
    .unwrap();
    g.children = Some(children);
    g
}

/// A nested group is masked as a whole, like any picture (Task 15's groups).
#[test]
fn masked_group() {
    let src = provider(
        vec![("w", white(16, 8)), ("ramp", opaque_ramp(16, 8))],
        vec![(
            "m1",
            matte(16, 8, Range::Full, |x, _| if x < 8 { 255 } else { 0 }),
        )],
    );
    let group = group(vec![image("w")]);
    let g = masked(group, mask_of("m1", 0.0, 0.0, false));
    let r = reference::render(
        &plan(16, 8, vec![image("ramp"), g]),
        &mut src.clone(),
        Size::new(16, 8),
    );
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    let base = reference::render(
        &plan(16, 8, vec![image("ramp")]),
        &mut src.clone(),
        Size::new(16, 8),
    );
    for y in 0..8u32 {
        for x in 0..16u32 {
            let i = (4 * (y * 16 + x)) as usize;
            if x < 8 {
                assert_eq!(&r.rgba8[i..i + 4], [255; 4], "({x}, {y}): the group");
            } else {
                assert_eq!(
                    &r.rgba8[i..i + 4],
                    &base.rgba8[i..i + 4],
                    "({x}, {y}): below"
                );
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Golden {
    render_version: u32,
    hashes: BTreeMap<String, String>,
}

fn corpus_plans() -> Vec<(String, FramePlan, fin_core::Project)> {
    let (project, timeline, frames) = corpus_case();
    frames
        .into_iter()
        .map(|t| {
            let plan = eval_frame(&project, &timeline, t, None).unwrap();
            (format!("03-bezier-mask@{t}"), plan, project.clone())
        })
        .collect()
}

/// Corpus project 03 (a clip masked with keyed feather and choke, from −20 (growing) to 40
/// (shrinking), inverted; an image masked with a choke) renders through the corpus provider
/// with its matte assets and no skips; every frame's T0 hash, and the negative choke's
/// ([`dilate_case`]), is `golden/mask.json`'s (`FIN_BLESS_T0` re-blesses it).
#[test]
fn corpus_bezier_mask_t0() {
    let mut got = BTreeMap::new();
    let mut masked = 0;
    for (name, plan, project) in corpus_plans() {
        let r = reference::render(&plan, &mut Corpus::new(&project), CORPUS_OUT);
        assert!(r.skipped.is_empty(), "{name}: {:?}", r.skipped);
        let mut bare = plan.clone();
        bare.layers.iter_mut().for_each(|l| l.mask = None);
        let b = reference::render(&bare, &mut Corpus::new(&project), CORPUS_OUT);
        masked += usize::from(b.rgba8 != r.rgba8);
        if let Ok(dir) = std::env::var("FIN_REFERENCE_PNG") {
            common::write_png(&dir, &name, CORPUS_OUT, &r.rgba8);
        }
        got.insert(name, blake3::hash(&r.rgba8).to_hex().to_string());
    }
    assert!(masked >= 6, "the masks show ({masked} frames)");
    let (p, src, out) = dilate_case();
    let r = render_alpha(&p, &src, out);
    got.insert(
        DILATE_T0.into(),
        blake3::hash(&r.rgba8).to_hex().to_string(),
    );
    if matches!(
        std::env::var("FIN_BLESS_T0").as_deref(),
        Ok("1" | "same-version")
    ) {
        let doc = json!({ "renderVersion": RENDER_VERSION, "hashes": got });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/mask.json");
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

/// The memory cases (Task 16 with Task 15's policy): a 32 × 32 image masked by a 512 × 512
/// matte (choke 3, feather 9: several stage passes) in a 32 × 32 frame, and a masked
/// adjustment layer over it; the bound the walk charges for each, from `fin_compositor::memory`.
fn memory_cases() -> Vec<(&'static str, FramePlan, Masks, u64)> {
    use fin_compositor::memory::{
        OUT_TEXEL, draw_bytes, input_bytes, pair_bytes, px, stage_bytes, upload_bytes,
    };
    use fin_compositor::stages::{Resources, StageChain, StageContext};
    let out = Size::new(32, 32);
    let big = matte(512, 512, Range::Full, |x, y| ((x ^ y) & 0xff) as u8);
    let src = provider(
        vec![("w", white(32, 32)), ("ramp", opaque_ramp(32, 32))],
        vec![("m1", big.clone())],
    );
    let m = mask_of("m1", 3.0, 9.0, false);
    let res = Resources {
        luts: BTreeMap::new(),
        matte: Some(Ok(big)),
        ..Resources::default()
    };
    let frame = pair_bytes(out) + px(out) * OUT_TEXEL;
    let layer = masked(image("w"), m.clone());
    let context = StageContext {
        level: 0,
        processed: out,
        axis_scale: [1.0, 1.0],
        input_level: 0,
        rotation: Rotation::R0,
        part: None,
        frame: None,
    };
    let (chain, issues) = StageChain::build(&layer, context, &res);
    assert!(issues.is_empty() && chain.stages[0].passes.len() > 4);
    let image_bound =
        frame + upload_bytes(out) + input_bytes(&chain) + draw_bytes(out, &chain, out);
    let adj = adjustment(1.0, Some(m));
    let frame_res = fin_core::Resolution {
        width: 32,
        height: 32,
    };
    let (a, _) = fin_compositor::adjust::build(&adj, frame_res, out, &res);
    let a = a.expect("an adjustment");
    let weight = a.mask.as_ref().expect("its mask chain");
    // The base image's upload stays for the frame; its draw's intermediates are gone by then.
    let base = upload_bytes(out);
    let base_peak = frame
        + base
        + draw_bytes(
            out,
            &StageChain::effects(&image("ramp"), context, &res).0,
            out,
        );
    let adj_bound = frame
        + base
        + input_bytes(&a.chain)
        + input_bytes(weight)
        + stage_bytes(&a.chain)
        + stage_bytes(weight);
    assert!(adj_bound > base_peak, "the adjustment is the frame's peak");
    vec![
        ("image", plan(32, 32, vec![layer]), src.clone(), image_bound),
        (
            "adjustment",
            plan(32, 32, vec![image("ramp"), adj]),
            src,
            adj_bound,
        ),
    ]
}

/// A mask's textures are charged in the walk's bound (its matte an upload held for the frame,
/// its alpha, choke, feather and apply passes stage passes): at exactly the bound the layer is
/// drawn, a byte under it is refused `MEDIA_LIMIT {limit: gpuMemory}` (not drawn) before
/// anything is allocated, in the reference as on the GPU, whose pool hands out at most the cap.
#[test]
fn mask_textures_are_charged_and_refused_past_the_cap() {
    use fin_compositor::memory::testing::with_caps;
    let out = Size::new(32, 32);
    #[cfg(not(target_os = "wasi"))]
    let gpu = fin_compositor::AdapterChoice::from_env()
        .ok()
        .and_then(|c| fin_compositor::Gpu::new(c).ok());
    for (name, p, src, bound) in memory_cases() {
        for (cap, refused) in [(bound, false), (bound - 1, true)] {
            let r = with_caps(cap, cap, || reference::render(&p, &mut src.clone(), out));
            let over: Vec<_> = r
                .skipped
                .iter()
                .filter(|k| k.code == "MEDIA_LIMIT" && k.details["limit"] == "gpuMemory")
                .map(|k| (k.item.as_str(), k.drawn))
                .collect();
            let item = if name == "image" { "i1" } else { "ad1" };
            let want = if refused { vec![(item, false)] } else { vec![] };
            assert_eq!(over, want, "{name} at cap {cap}: {:?}", r.skipped);
            assert_eq!(r.skipped.len(), want.len(), "{name}: {:?}", r.skipped);
            #[cfg(not(target_os = "wasi"))]
            if let Some(gpu) = &gpu {
                let (got, peak) = with_caps(cap, cap, || {
                    let mut c = fin_compositor::Compositor::new(gpu);
                    let got = c.render(gpu, &p, &mut src.clone(), out).unwrap();
                    (got, c.pool_stats().peak)
                });
                assert_eq!(got.skipped, r.skipped, "{name} at cap {cap}: the GPU");
                assert!(peak <= cap, "{name}: {peak} > {cap}");
                let m = fin_compositor::compare::t1(&r.rgba8, &got.rgba8);
                assert!(fin_compositor::compare::passes(&m), "{name}: {m:?}");
            }
        }
    }
    #[cfg(not(target_os = "wasi"))]
    assert!(
        gpu.is_some() || std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
        "FIN_REQUIRE_GPU=1 but there is no adapter"
    );
}

/// A random full-range matte of `w × h` (seeded), most texels high, some low.
fn speckled(w: u32, h: u32) -> Arc<MattePicture> {
    let mut seed = 0x2545_f491_u32;
    matte(w, h, Range::Full, move |_, _| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        if seed.is_multiple_of(97) {
            (seed % 200) as u8
        } else {
            200 + (seed % 56) as u8
        }
    })
}

/// A large choke (radius 700 along a 3840-texel axis; across 8 rows, the whole column) is the
/// brute-force min over the clamped window, texel for texel (min is exact, the matte drawn
/// 1:1), in the reference and within T1 on the GPU.
#[test]
fn large_choke_matches_brute_force_min() {
    let (w, h) = (3840u32, 8u32);
    let m = speckled(w, h);
    let src = provider(vec![("w", white(w, h))], vec![("m1", m.clone())]);
    let p = plan(
        w,
        h,
        vec![masked(image("w"), mask_of("m1", 700.0, 0.0, false))],
    );
    let out = Size::new(w, h);
    let r = render_alpha(&p, &src, out);
    let luma = |x: i64, y: i64| m.luma[(y * i64::from(w) + x) as usize];
    for y in 0..i64::from(h) {
        // The horizontal min of each row's window, then the vertical min of those.
        for x in (0..i64::from(w)).step_by(37) {
            let mut want = 255u8;
            for yy in 0..i64::from(h) {
                for xx in (x - 700).max(0)..=(x + 700).min(i64::from(w) - 1) {
                    want = want.min(luma(xx, yy));
                }
            }
            assert_eq!(alpha(&r, x as u32, y as u32), want, "({x}, {y})");
        }
    }
    #[cfg(not(target_os = "wasi"))]
    if let Some(gpu) = fin_compositor::AdapterChoice::from_env()
        .ok()
        .and_then(|c| fin_compositor::Gpu::new(c).ok())
    {
        let mut c = fin_compositor::Compositor::new(&gpu);
        let got = c
            .render_with(&gpu, &p, &mut src.clone(), out, Start::Transparent)
            .unwrap();
        let m = fin_compositor::compare::t1(&r.rgba8, &got.rgba8);
        assert!(fin_compositor::compare::passes(&m), "{m:?}");
    }
}

/// The max over `[x − r, x + r] × all rows` of `m` within it (the brute-force dilation of a
/// matte drawn 1:1), at column `x`.
fn brute_max(m: &MattePicture, x: i64, r: i64) -> u8 {
    let w = i64::from(m.size.width);
    let mut want = 0u8;
    for yy in 0..i64::from(m.size.height) {
        for xx in (x - r).max(0)..=(x + r).min(w - 1) {
            want = want.max(m.luma[(yy * w + xx) as usize]);
        }
    }
    want
}

/// A speckled matte turned over: most texels low, some high (dilation has something to grow).
fn sparse(w: u32, h: u32) -> Arc<MattePicture> {
    let mut m = (*speckled(w, h)).clone();
    m.luma.iter_mut().for_each(|v| *v = 255 - *v);
    Arc::new(m)
}

/// A large negative choke (−37: one contiguous pass; −700: contiguous, strided, contiguous, along
/// a 3840-texel axis, across 8 rows the whole column) is the brute-force max over the clamped
/// window, texel for texel, in the reference and within T1 on the GPU.
#[test]
fn large_negative_choke_matches_brute_force_max() {
    let (w, h) = (3840u32, 8u32);
    let m = sparse(w, h);
    let src = provider(vec![("w", white(w, h))], vec![("m1", m.clone())]);
    let out = Size::new(w, h);
    for r in [37i64, 700] {
        let p = plan(
            w,
            h,
            vec![masked(image("w"), mask_of("m1", -(r as f64), 0.0, false))],
        );
        let got = render_alpha(&p, &src, out);
        for y in 0..h {
            for x in (0..i64::from(w)).step_by(37) {
                let want = brute_max(&m, x, r);
                assert_eq!(alpha(&got, x as u32, y), want, "r {r} ({x}, {y})");
            }
        }
        #[cfg(not(target_os = "wasi"))]
        if let Some(gpu) = fin_compositor::AdapterChoice::from_env()
            .ok()
            .and_then(|c| fin_compositor::Gpu::new(c).ok())
        {
            let mut c = fin_compositor::Compositor::new(&gpu);
            let g = c
                .render_with(&gpu, &p, &mut src.clone(), out, Start::Transparent)
                .unwrap();
            let t = fin_compositor::compare::t1(&got.rgba8, &g.rgba8);
            assert!(fin_compositor::compare::passes(&t), "r {r}: {t:?}");
        }
    }
}

/// The brute-force min or max (`grow`) over `[x − r, x + r] × all rows` of `m` at column `x`.
fn brute_filter(m: &MattePicture, x: i64, r: i64, grow: bool) -> u8 {
    if grow {
        return brute_max(m, x, r);
    }
    let w = i64::from(m.size.width);
    let mut want = 255u8;
    for yy in 0..i64::from(m.size.height) {
        for xx in (x - r).max(0)..=(x + r).min(w - 1) {
            want = want.min(m.luma[(yy * w + xx) as usize]);
        }
    }
    want
}

/// A choke at the reach boundary of its passes, on an 8448-texel axis: one isolated impulse (255
/// on 0 for a growing choke, 0 on 255 for a shrinking one; row 0 only, the vertical passes carry
/// it to the other row) sits 50 texels from one end, so on the far side its reach ends inside
/// the picture, with texels past it. A texel at distance `r` is changed, one
/// at `r + 1` is not, and every texel around the boundary is the brute-force filter: a choke that
/// drops its last pass (radii 8320, 8384 and 8385 need 2, 3 and 4 passes a side: contiguous,
/// strided by 129, contiguous, contiguous) falls short by the texels that pass reached.
fn assert_choke_reach_boundary(grow: bool) {
    let (w, h) = (8448u32, 2u32);
    let (bg, hit) = if grow { (0u8, 255u8) } else { (255u8, 0u8) };
    for r in [8320i64, 8384, 8385] {
        // An impulse near each end: the choke reaches across to its far side and stops.
        for p in [50, i64::from(w) - 1 - 50] {
            let m = matte(w, h, Range::Full, |x, y| {
                if y == 0 && i64::from(x) == p { hit } else { bg }
            });
            let src = provider(vec![("w", white(w, h))], vec![("m1", m.clone())]);
            let signed = if grow { -(r as f64) } else { r as f64 };
            let plan = plan(
                w,
                h,
                vec![masked(image("w"), mask_of("m1", signed, 0.0, false))],
            );
            let got = render_alpha(&plan, &src, Size::new(w, h));
            // The far side of the impulse from the picture's nearer edge.
            let dir = if p < i64::from(w) / 2 { 1 } else { -1 };
            let last = p + dir * r;
            for x in (last - 3 * dir..=last + 3 * dir).chain([p, 0, i64::from(w) - 1]) {
                if !(0..i64::from(w)).contains(&x) {
                    continue;
                }
                let want = brute_filter(&m, x, r, grow);
                for y in 0..h {
                    assert_eq!(alpha(&got, x as u32, y), want, "r {r} p {p} ({x}, {y})");
                }
                // The brute force itself puts the boundary exactly at distance r.
                assert_eq!(want == hit, (x - p).abs() <= r, "r {r} p {p} x {x}");
            }
            assert_eq!(
                alpha(&got, last as u32, 1),
                hit,
                "r {r} p {p}: last reached"
            );
            assert_eq!(alpha(&got, (last + dir) as u32, 1), bg, "r {r} p {p}: next");
        }
    }
}

/// A negative choke needing all 4 passes a side (radius 8385; an 8448-texel axis) grows an
/// isolated impulse by exactly the radius in the reference (the plan's choke past the ±1000 px
/// domain, as a picture processed at 8.4 px per timeline px would make it).
#[test]
fn four_pass_negative_choke_reaches_exactly_the_radius() {
    assert_choke_reach_boundary(true);
}

/// The same for a positive choke: an isolated hole in a full matte grows by exactly the radius.
#[test]
fn four_pass_choke_reaches_exactly_the_radius() {
    assert_choke_reach_boundary(false);
}

/// A choke's pass targets go back to the pool as soon as the next pass has read them: on a
/// 3840 × 8 masked image the pool's peak with any choke (1 to 3000 px: one contiguous pass up
/// to several strided ones) is at most one single-value target over the peak without one.
#[cfg(not(target_os = "wasi"))]
#[test]
fn choke_targets_go_back_to_the_pool() {
    let Some(gpu) = fin_compositor::AdapterChoice::from_env()
        .ok()
        .and_then(|c| fin_compositor::Gpu::new(c).ok())
    else {
        assert!(
            std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
            "FIN_REQUIRE_GPU=1 but there is no adapter"
        );
        return;
    };
    let (w, h) = (3840u32, 8u32);
    let src = provider(vec![("w", white(w, h))], vec![("m1", speckled(w, h))]);
    let peak = |choke: f64| {
        let p = plan(
            w,
            h,
            vec![masked(image("w"), mask_of("m1", choke, 0.0, false))],
        );
        let mut c = fin_compositor::Compositor::new(&gpu);
        c.render(&gpu, &p, &mut src.clone(), Size::new(w, h))
            .unwrap();
        c.pool_stats().peak
    };
    let base = peak(0.0);
    // A single-value (`r16float`) target of the picture's size.
    let one = u64::from(w * h) * 2;
    for choke in [1.0, 64.0, 700.0, 3000.0, -1.0, -700.0, -3000.0] {
        let p = peak(choke);
        assert!(
            p <= base + one,
            "choke {choke}: peak {p}, {base} without one"
        );
    }
}

/// A choke of 1000 timeline px on a 4K picture (3840 × 2160 processed 1:1, a 4K matte) fits
/// the frame cap with room to spare: the walk's bound of the frame with that draw.
#[test]
fn choke_1000_at_4k_fits_the_frame_cap() {
    use fin_compositor::memory::{
        OUT_TEXEL, draw_bytes, frame_cap, input_bytes, pair_bytes, px, upload_bytes,
    };
    use fin_compositor::stages::{Resources, StageChain, StageContext};
    let out = Size::new(3840, 2160);
    let res = Resources {
        luts: BTreeMap::new(),
        matte: Some(Ok(Arc::new(MattePicture {
            size: out,
            luma: vec![255; px(out) as usize],
            range: Range::Full,
        }))),
        ..Resources::default()
    };
    let l = masked(image("w"), mask_of("m1", 1000.0, 0.0, false));
    let context = StageContext {
        level: 0,
        processed: out,
        axis_scale: [1.0, 1.0],
        input_level: 0,
        rotation: Rotation::R0,
        part: None,
        frame: None,
    };
    let (chain, issues) = StageChain::build(&l, context, &res);
    assert!(issues.is_empty());
    let passes = chain.stages[0].passes.len();
    assert!(passes <= 10, "{passes} passes");
    let bound = pair_bytes(out)
        + px(out) * OUT_TEXEL
        + upload_bytes(out)
        + input_bytes(&chain)
        + draw_bytes(out, &chain, out);
    assert!(bound < frame_cap(out), "{bound} ≥ {}", frame_cap(out));
}

/// A fresh provider for each render.
#[cfg(not(target_os = "wasi"))]
type Provider = Box<dyn Fn() -> Box<dyn PictureProvider>>;

/// Every case both compositors render: name, plan, provider, output and start.
#[cfg(not(target_os = "wasi"))]
fn t1_cases() -> Vec<(String, FramePlan, Provider, Size, Start)> {
    let mut out: Vec<(String, FramePlan, Provider, Size, Start)> = Vec::new();
    let mut add = |name: &str, p: FramePlan, src: Masks, size: Size, start: Start| {
        let make = move || Box::new(src.clone()) as Box<dyn PictureProvider>;
        out.push((name.into(), p, Box::new(make), size, start));
    };
    let lumas = |x: u32, y: u32| ((x * 37 + y * 11) % 256) as u8;
    for range in [Range::Limited, Range::Full] {
        let src = provider(
            vec![("w", white(24, 12))],
            vec![("m1", matte(10, 7, range, lumas))],
        );
        let mut l = image_layer("i1", "w", BlendMode::Normal, 0.9, 1.3, [1.5, -2.0]);
        l.transform.rotation = 21.0;
        l.mask = Some(mask_of("m1", 1.0, 3.0, false));
        add(
            &format!("stretched-{range:?}"),
            plan(24, 12, vec![l]),
            src,
            Size::new(48, 24),
            Start::Transparent,
        );
    }
    let line = |x: u32, _| {
        if x == 5 || (9..14).contains(&x) {
            255
        } else {
            0
        }
    };
    let src = provider(
        vec![("w", white(16, 4))],
        vec![("m1", matte(16, 4, Range::Full, line))],
    );
    for choke in [1.0, 2.0, 70.0, -1.0, -2.0, -70.0] {
        let p = plan(
            16,
            4,
            vec![masked(image("w"), mask_of("m1", choke, 0.0, true))],
        );
        add(
            &format!("choke-{choke}"),
            p,
            src.clone(),
            Size::new(16, 4),
            Start::OpaqueBlack,
        );
    }
    let edge = provider(
        vec![("p", halves(32, 32))],
        vec![(
            "m1",
            matte(32, 32, Range::Full, |x, y| if x + y < 32 { 255 } else { 0 }),
        )],
    );
    for feather in [6.0, 600.0] {
        let mut l = masked(image("p"), mask_of("m1", 0.0, feather, false));
        l.effects = vec![blur(4.0)];
        l.crop.right = 0.2;
        add(
            &format!("feather-{feather}"),
            plan(32, 32, vec![l]),
            edge.clone(),
            Size::new(32, 32),
            Start::Transparent,
        );
    }
    let top = matte(8, 16, Range::Full, |_, y| if y < 8 { 255 } else { 0 });
    for rotation in [Rotation::R90, Rotation::R180, Rotation::R270] {
        let (w, h) = if rotation == Rotation::R180 {
            (8, 16)
        } else {
            (16, 8)
        };
        let mut src = provider(vec![], vec![("m1", top.clone())]);
        src.clips
            .insert("v".into(), Flat::new(w, h, rotation, Rational::from_int(1)));
        let p = plan(
            8,
            16,
            vec![masked(clip("v"), mask_of("m1", 0.0, 1.5, false))],
        );
        add(
            &format!("rotation-{rotation:?}"),
            p,
            src,
            Size::new(8, 16),
            Start::OpaqueBlack,
        );
    }
    let mut src = provider(vec![], vec![("m1", matte(16, 16, Range::Full, lumas))]);
    src.clips.insert(
        "v".into(),
        Flat::new(8, 16, Rotation::R0, Rational::from_int(2)),
    );
    let p = plan(
        16,
        16,
        vec![masked(clip("v"), mask_of("m1", 0.0, 0.0, false))],
    );
    add(
        "pixel-aspect",
        p,
        src,
        Size::new(16, 16),
        Start::OpaqueBlack,
    );
    let src = provider(vec![("w", white(8, 4))], vec![]);
    let p = plan(
        8,
        4,
        vec![masked(image("w"), mask_of("gone", 0.0, 2.0, true))],
    );
    add("missing", p, src, Size::new(8, 4), Start::Transparent);
    for (invert, opacity, feather, choke) in [
        (false, 1.0, 0.0, 1.0),
        (true, 1.0, 0.0, 1.0),
        (false, 0.5, 3.0, 1.0),
        (false, 1.0, 2.0, -1.0),
    ] {
        let m = mask_of("m1", choke, feather, invert);
        let p = plan(16, 8, vec![image("ramp"), adjustment(opacity, Some(m))]);
        add(
            &format!("adjustment-{invert}-{opacity}-{choke}"),
            p,
            adjustment_src(),
            Size::new(32, 16),
            Start::OpaqueBlack,
        );
    }
    let src = provider(
        vec![("w", white(16, 8)), ("ramp", opaque_ramp(16, 8))],
        vec![("m1", matte(16, 8, Range::Full, lumas))],
    );
    let mut g = masked(group(vec![image("w")]), mask_of("m1", 1.0, 2.0, false));
    g.transform.rotation = 12.0;
    let p = plan(16, 8, vec![image("ramp"), g]);
    add(
        "group",
        p,
        src.clone(),
        Size::new(32, 16),
        Start::OpaqueBlack,
    );
    let inner = adjustment(0.8, Some(mask_of("m1", 0.0, 1.0, true)));
    let p = plan(16, 8, vec![group(vec![image("ramp"), inner])]);
    add(
        "adjustment-in-group",
        p,
        src,
        Size::new(16, 8),
        Start::OpaqueBlack,
    );
    for (name, p, project) in corpus_plans() {
        let make = move || Box::new(Corpus::new(&project)) as Box<dyn PictureProvider>;
        out.push((name, p, Box::new(make), CORPUS_OUT, Start::OpaqueBlack));
    }
    out
}

/// The GPU within T1 of the reference on every mask case (`FIN_GPU`; `FIN_REQUIRE_GPU=1`
/// fails without an adapter).
#[cfg(not(target_os = "wasi"))]
#[test]
fn mask_within_t1() {
    use fin_compositor::compare::{passes, t1};
    use fin_compositor::{AdapterChoice, Compositor, Gpu};

    let choice = AdapterChoice::from_env().expect("FIN_GPU");
    let gpu = match Gpu::new(choice) {
        Ok(g) => g,
        Err(e) => {
            assert!(
                std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
                "FIN_REQUIRE_GPU=1 but there is no adapter for {choice:?}: {e}"
            );
            eprintln!("notice: no GPU adapter for {choice:?}, skipping ({e})");
            return;
        }
    };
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
