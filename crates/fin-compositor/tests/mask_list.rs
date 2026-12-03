//! The mask list (arch D47, #314; plan arch-vocabularies Task 7): after the legacy `mask`, each
//! enabled entry's coverage (a `matte` asset's, an analytic rectangle's or ellipse's, or the
//! composite of another track of the same timeline instance) folded in list order by its mode
//! (`intersect`: `m·c`, `subtract`: `m·(1 − c)`, `add`: `m + c − m·c`; `m` starts at 1, or 0
//! when the first mask adds), multiplying the layer's alpha (an adjustment layer's mix weight).
//! At most 16 enabled masks per item and 4 matte composites per frame, each over a limit a
//! `MEDIA_LIMIT` issue. The reference's goldens are T0 (`golden/mask_list.json`), the GPU within
//! T1 of the reference (`FIN_GPU`, as `gpu.rs`).

use crate::common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::chains::effect;
use common::pictures::{Raster, Rasters, image_layer, opaque_ramp, plan, solid};
use fin_compositor::{
    LayerIssue, MattePicture, Picture, PictureProvider, RenderOutput, RgbaColour, Start,
    caption_quads, reference,
};
use fin_core::BlendMode;
use fin_core::eval::{EffectPlan, FramePlan, ItemKind, Layer, MaskPlan};
use fin_media::{RENDER_VERSION, Range, Size};
use serde::Deserialize;
use serde_json::{Value, json};

const GOLDEN: &str = include_str!("golden/mask_list.json");

const W: u32 = 64;
const H: u32 = 48;
const OUT: Size = Size {
    width: W,
    height: H,
};

/// Image layers' rasters and mattes by asset id (any other matte is `MATTE_MISSING`).
#[derive(Clone, Default)]
struct Src {
    rasters: Rasters,
    mattes: BTreeMap<String, Arc<MattePicture>>,
}

impl PictureProvider for Src {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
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

fn src(rasters: Vec<(&str, Raster)>, mattes: Vec<(&str, Arc<MattePicture>)>) -> Src {
    Src {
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
    }
}

/// A full-range matte of `W × H` whose texel `(x, y)` is `f(x, y)`.
fn matte(f: impl Fn(u32, u32) -> u8) -> Arc<MattePicture> {
    let luma = (0..H)
        .flat_map(|y| (0..W).map(move |x| (x, y)))
        .map(|(x, y)| f(x, y));
    Arc::new(MattePicture {
        size: OUT,
        luma: luma.collect(),
        range: Range::Full,
    })
}

fn ramp_x(x: u32, _: u32) -> u8 {
    (x * 4) as u8
}

fn ramp_y(_: u32, y: u32) -> u8 {
    (y * 5) as u8
}

fn white(w: u32, h: u32) -> Raster {
    solid(w, h, [255; 4], RgbaColour::Rec709Encoded)
}

/// A raster whose columns below `split` are `left`, the rest `right` (premultiplied RGBA8).
fn halves(left: [u8; 4], right: [u8; 4], split: u32) -> Raster {
    let mut data = Vec::new();
    for _ in 0..H {
        for x in 0..W {
            data.extend(if x < split { left } else { right });
        }
    }
    Raster {
        size: OUT,
        data,
        colour: RgbaColour::Rec709Encoded,
    }
}

fn entry(id: &str, mode: &str, source: Value) -> Value {
    json!({ "id": id, "mode": mode, "feather": 0, "choke": 0, "invert": false, "source": source })
}

fn with(mut v: Value, k: &str, x: Value) -> Value {
    v[k] = x;
    v
}

fn shape(kind: &str, center: [f64; 2], size: [f64; 2], rotation: f64, radius: f64) -> Value {
    json!({ "kind": "shape", "shape": kind, "center": center, "size": size,
            "rotation": rotation, "radius": radius })
}

fn matte_src(m: &str) -> Value {
    json!({ "kind": "matte", "matte": m, "time": "0" })
}

fn track_src(track: &str, channel: &str) -> Value {
    json!({ "kind": "track", "track": track, "channel": channel })
}

fn masked(mut l: Layer, masks: Vec<Value>) -> Layer {
    l.masks = masks
        .into_iter()
        .map(|v| serde_json::from_value(v).unwrap())
        .collect();
    l
}

/// The white image layer `i1` drawn 1:1 over the frame.
fn image(asset: &str) -> Layer {
    image_layer("i1", asset, BlendMode::Normal, 1.0, 1.0, [0.0, 0.0])
}

/// Layer `item` of raster `asset` on track `track`, drawn 1:1 at `opacity`.
fn on_track(item: &str, asset: &str, track: &str, opacity: f64) -> Layer {
    let mut l = image_layer(item, asset, BlendMode::Normal, opacity, 1.0, [0.0, 0.0]);
    l.track = track.into();
    l
}

fn with_mattes(mut p: FramePlan, mattes: Vec<(&str, Vec<Layer>)>) -> FramePlan {
    p.mattes = mattes
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    p
}

/// The reference from a transparent start, so alpha reads back as the mask.
fn render(p: &FramePlan, s: &Src) -> RenderOutput {
    reference::render_with(p, &mut s.clone(), OUT, Start::Transparent)
}

fn render_clean(p: &FramePlan, s: &Src) -> RenderOutput {
    let r = render(p, s);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    r
}

fn alpha(r: &RenderOutput, x: u32, y: u32) -> u8 {
    r.rgba8[(4 * (y * r.size.width + x) + 3) as usize]
}

fn to_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The coverage the decision defines, in `f64`: the signed distance (positive outside) to the
/// rounded rectangle, or the gradient-normalised scaled-circle distance to the ellipse, in
/// box px, moved by `choke`; `clamp(½ − d)` unfeathered, `½·erfc(d / (σ√2))` with `σ =
/// feather / 3`.
fn model(shape: &str, p: [f64; 2], s: ([f64; 2], [f64; 2], f64, f64), cf: (f64, f64)) -> f64 {
    let (c, half, rotation, radius) = s;
    let (sn, cs) = rotation.to_radians().sin_cos();
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    let q = [cs * dx + sn * dy, -sn * dx + cs * dy];
    let d = if shape == "rect" {
        let r = radius * half[0].min(half[1]);
        let k = [q[0].abs() - half[0] + r, q[1].abs() - half[1] + r];
        let outside = (k[0].max(0.0).powi(2) + k[1].max(0.0).powi(2)).sqrt();
        outside + k[0].max(k[1]).min(0.0) - r
    } else {
        let k0 = ((q[0] / half[0]).powi(2) + (q[1] / half[1]).powi(2)).sqrt();
        let k1 = ((q[0] / half[0].powi(2)).powi(2) + (q[1] / half[1].powi(2)).powi(2)).sqrt();
        if k1 > 0.0 {
            k0 * (k0 - 1.0) / k1
        } else {
            -half[0].min(half[1])
        }
    };
    let (choke, feather) = cf;
    let d = d + choke;
    if feather > 0.0 {
        let sigma = feather / 3.0;
        0.5 * libm::erfc(d / (sigma * std::f64::consts::SQRT_2))
    } else {
        (0.5 - d).clamp(0.0, 1.0)
    }
}

/// Every pixel's alpha against the model, within one code.
fn assert_model(r: &RenderOutput, want: impl Fn(f64, f64) -> f64, what: &str) {
    let mut worst = 0;
    for y in 0..H {
        for x in 0..W {
            let m = to_u8(want(f64::from(x) + 0.5, f64::from(y) + 0.5));
            let got = alpha(r, x, y);
            worst = worst.max(got.abs_diff(m));
            assert!(got.abs_diff(m) <= 1, "{what} at ({x}, {y}): {got} vs {m}");
        }
    }
    eprintln!("{what}: worst {worst}");
}

fn rect_case() -> (FramePlan, Src) {
    let s = shape("rect", [0.45, 0.55], [0.5, 0.6], 30.0, 0.4);
    let l = masked(image("w"), vec![entry("mk1", "intersect", s)]);
    (plan(W, H, vec![l]), src(vec![("w", white(W, H))], vec![]))
}

fn ellipse_case(choke: f64, feather: f64) -> (FramePlan, Src) {
    let s = shape("ellipse", [0.5, 0.5], [0.8, 0.5], -20.0, 0.0);
    let e = with(
        with(entry("mk1", "intersect", s), "choke", json!(choke)),
        "feather",
        json!(feather),
    );
    let l = masked(image("w"), vec![e]);
    (plan(W, H, vec![l]), src(vec![("w", white(W, H))], vec![]))
}

/// A rotated rounded rectangle and an ellipse: each pixel's coverage is the distance model's
/// (the box is the frame here: centre and size are fractions of 64 × 48 px).
#[test]
fn rect_and_ellipse_coverage_matches_the_reference() {
    let (p, s) = rect_case();
    let r = render_clean(&p, &s);
    let geom = ([0.45 * 64.0, 0.55 * 48.0], [16.0, 14.4], 30.0, 0.4);
    assert_model(&r, |x, y| model("rect", [x, y], geom, (0.0, 0.0)), "rect");
    let (p, s) = ellipse_case(0.0, 0.0);
    let r = render_clean(&p, &s);
    let geom = ([32.0, 24.0], [25.6, 12.0], -20.0, 0.0);
    assert_model(
        &r,
        |x, y| model("ellipse", [x, y], geom, (0.0, 0.0)),
        "ellipse",
    );
    // Unrounded and unrotated: the edge-coverage rule exactly at the box's texel edges.
    let s = shape("rect", [0.5, 0.5], [0.5, 0.5], 0.0, 0.0);
    let l = masked(image("w"), vec![entry("mk1", "intersect", s)]);
    let r = render_clean(&plan(W, H, vec![l]), &src(vec![("w", white(W, H))], vec![]));
    for x in 0..W {
        let inside = (16..48).contains(&x);
        assert_eq!(alpha(&r, x, 24), if inside { 255 } else { 0 }, "x {x}");
    }
}

/// A feathered and choked ellipse follows the analytic Gaussian edge (`erfc`), no blur pass.
#[test]
fn feathered_shape_matches_the_reference() {
    for (choke, feather) in [(0.0, 6.0), (2.0, 4.5), (-3.0, 9.0)] {
        let (p, s) = ellipse_case(choke, feather);
        let r = render_clean(&p, &s);
        let geom = ([32.0, 24.0], [25.6, 12.0], -20.0, 0.0);
        assert_model(
            &r,
            |x, y| model("ellipse", [x, y], geom, (choke, feather)),
            &format!("ellipse choke {choke} feather {feather}"),
        );
    }
}

fn one_shape(s: Value, feather: f64) -> (FramePlan, Src) {
    let e = with(entry("mk1", "intersect", s), "feather", json!(feather));
    let l = masked(image("w"), vec![e]);
    (plan(W, H, vec![l]), src(vec![("w", white(W, H))], vec![]))
}

/// Shapes a half-size below 1e-4 box px leaves finite and, like a size of 0, covering nothing
/// (an ellipse's `q / h²` overflowed to `inf / inf` there), each kind, radius and rotation.
fn tiny_shapes() -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for kind in ["ellipse", "rect"] {
        for size in [[1e-22, 0.5], [0.5, 1e-22], [1e-22, 1e-22], [1e-7, 1e-7]] {
            for (rotation, radius) in [(0.0, 0.0), (33.0, 1.0)] {
                let name = format!("{kind} {size:?} rot {rotation} radius {radius}");
                // Centred on a texel centre, where a sliver would draw.
                let c = [32.5 / 64.0, 24.5 / 48.0];
                out.push((name, shape(kind, c, size, rotation, radius)));
            }
        }
    }
    out
}

#[test]
fn a_tiny_shape_covers_nothing_and_stays_finite() {
    for (name, s) in tiny_shapes() {
        for feather in [0.0, 3.0] {
            let (p, src) = one_shape(s.clone(), feather);
            let r = render_clean(&p, &src);
            for y in 0..H {
                for x in 0..W {
                    assert_eq!(alpha(&r, x, y), 0, "{name} feather {feather} at ({x}, {y})");
                }
            }
        }
    }
    // Just above the floor (1e-4 box px; 64 px wide here) a thin ellipse is drawn, finite.
    let (p, src) = one_shape(
        shape("ellipse", [32.5 / 64.0, 0.5], [4e-6, 0.5], 0.0, 0.0),
        0.0,
    );
    let r = render_clean(&p, &src);
    assert!(alpha(&r, 32, 24) > 0);
}

/// A feather below 1e-3 px is no feather (an `erfc` edge steeper than `f32` positions resolve):
/// the unfeathered edge's bytes; just above it the Gaussian edge, still finite.
#[test]
fn a_feather_below_the_floor_is_the_unfeathered_edge() {
    let s = shape("ellipse", [0.5, 0.5], [0.8, 0.5], -20.0, 0.0);
    let (p, src) = one_shape(s.clone(), 0.0);
    let hard = render_clean(&p, &src);
    for feather in [1e-9, 5e-4, 0.99e-3] {
        let (p, src) = one_shape(s.clone(), feather);
        assert_eq!(
            render_clean(&p, &src).rgba8,
            hard.rgba8,
            "feather {feather}"
        );
    }
    let (p, src) = one_shape(s, 1.01e-3);
    let geom = ([32.0, 24.0], [25.6, 12.0], -20.0, 0.0);
    assert_model(
        &render_clean(&p, &src),
        |x, y| model("ellipse", [x, y], geom, (0.0, 1.01e-3)),
        "feather just above the floor",
    );
}

fn two_mattes(modes: [&str; 2]) -> (FramePlan, Src) {
    let l = masked(
        image("w"),
        vec![
            entry("mk1", modes[0], matte_src("a")),
            entry("mk2", modes[1], matte_src("b")),
        ],
    );
    let s = src(
        vec![("w", white(W, H))],
        vec![("a", matte(ramp_x)), ("b", matte(ramp_y))],
    );
    (plan(W, H, vec![l]), s)
}

/// Two intersecting mattes multiply.
#[test]
fn two_mattes_intersect_like_their_product() {
    let (p, s) = two_mattes(["intersect", "intersect"]);
    let r = render_clean(&p, &s);
    for y in 0..H {
        for x in 0..W {
            let (a, b) = (
                f64::from(ramp_x(x, y)) / 255.0,
                f64::from(ramp_y(x, y)) / 255.0,
            );
            assert!(alpha(&r, x, y).abs_diff(to_u8(a * b)) <= 1, "({x}, {y})");
        }
    }
}

/// The fold: a first `add` starts from 0; `add` is the union `m + c − m·c`, `subtract` takes
/// `m·(1 − c)`.
#[test]
fn add_then_subtract_follows_the_fold() {
    for (modes, f) in [
        (
            ["add", "subtract"],
            (|a: f64, b: f64| a * (1.0 - b)) as fn(f64, f64) -> f64,
        ),
        (["add", "add"], |a, b| a + b - a * b),
        (["subtract", "add"], |a, b| {
            let m = 1.0 - a;
            m + b - m * b
        }),
    ] {
        let (p, s) = two_mattes(modes);
        let r = render_clean(&p, &s);
        for y in 0..H {
            for x in 0..W {
                let (a, b) = (
                    f64::from(ramp_x(x, y)) / 255.0,
                    f64::from(ramp_y(x, y)) / 255.0,
                );
                let got = alpha(&r, x, y);
                assert!(got.abs_diff(to_u8(f(a, b))) <= 1, "{modes:?} ({x}, {y})");
            }
        }
    }
}

/// One list matte, whatever its choke, feather and invert, renders the bytes the same matte in
/// the legacy `mask` does; so does the legacy mask followed by a full intersect.
#[test]
fn single_list_matte_equals_the_legacy_mask() {
    let s = src(
        vec![("ramp", opaque_ramp(W, H))],
        vec![("a", matte(ramp_x)), ("one", matte(|_, _| 255))],
    );
    for (choke, feather, invert) in [(0.0, 0.0, false), (2.0, 3.0, true), (-1.5, 40.0, false)] {
        let mut legacy = image("ramp");
        legacy.mask = Some(MaskPlan {
            matte: "a".into(),
            feather,
            choke,
            invert,
            time: fin_core::Rational::zero(),
        });
        let e = entry("mk1", "intersect", matte_src("a"));
        let e = with(
            with(with(e, "choke", json!(choke)), "feather", json!(feather)),
            "invert",
            json!(invert),
        );
        let list = masked(image("ramp"), vec![e]);
        let both = masked(
            legacy.clone(),
            vec![entry("mk1", "intersect", matte_src("one"))],
        );
        let want = render_clean(&plan(W, H, vec![legacy]), &s);
        let got = render_clean(&plan(W, H, vec![list]), &s);
        assert_eq!(got.rgba8, want.rgba8, "list {choke} {feather} {invert}");
        let got = render_clean(&plan(W, H, vec![both]), &s);
        assert_eq!(
            got.rgba8, want.rgba8,
            "legacy then one {choke} {feather} {invert}"
        );
    }
}

/// Track `V9`'s composite masks `i1`: by its alpha, or by the Rec. 709 luma of its linear
/// colour (a mid grey `0.5` display-encoded is `0.5^2.4` linear).
fn track_case(channel: &str, matte_layer: Layer) -> (FramePlan, Src) {
    let l = masked(
        image("w"),
        vec![entry("mk1", "intersect", track_src("V9", channel))],
    );
    let s = src(
        vec![
            ("w", white(W, H)),
            ("left", halves([255; 4], [0; 4], 32)),
            ("grey", halves([128, 128, 128, 255], [0, 0, 0, 255], 32)),
        ],
        vec![],
    );
    (
        with_mattes(plan(W, H, vec![l]), vec![("V9", vec![matte_layer])]),
        s,
    )
}

#[test]
fn track_matte_alpha_and_luma() {
    let (p, s) = track_case("alpha", on_track("m1", "left", "V9", 1.0));
    let r = render_clean(&p, &s);
    assert_eq!((alpha(&r, 10, 20), alpha(&r, 50, 20)), (255, 0));
    let (p, s) = track_case("luma", on_track("m1", "grey", "V9", 1.0));
    let r = render_clean(&p, &s);
    let grey = libm::pow(128.0 / 255.0, 2.4);
    assert!(
        alpha(&r, 10, 20).abs_diff(to_u8(grey)) <= 1,
        "{}",
        alpha(&r, 10, 20)
    );
    assert_eq!(alpha(&r, 50, 20), 0);
}

/// A hidden track (not among the frame's layers) still mattes: its composite is the plan's
/// `mattes` entry, and nothing of it is drawn into the frame.
#[test]
fn hidden_track_still_mattes() {
    let (p, s) = track_case("alpha", on_track("m1", "left", "V9", 1.0));
    assert!(p.layers.iter().all(|l| l.track != "V9"));
    let r = reference::render(&p, &mut s.clone(), OUT);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    // Over opaque black: white where the matte is, black elsewhere (the matte's own white is
    // not drawn).
    let px = |x: u32, y: u32| &r.rgba8[(4 * (y * W + x)) as usize..][..4];
    assert_eq!(px(10, 20), [255; 4]);
    assert_eq!(px(50, 20), [0, 0, 0, 255]);
}

/// The matte is in frame space: under a scaled, rotated layer it is read through the layer's
/// placement at each texel, so the drawn part is the frame's left half (away from the frame's
/// edge, where texels placed outside it read transparent, and from the matte's own, softened
/// over the layer's mip levels: the mask is in its source space).
#[test]
fn track_matte_under_a_rotated_scaled_layer() {
    let (mut p, s) = track_case("alpha", on_track("m1", "left", "V9", 1.0));
    p.layers[0].transform.scale = [0.75, 0.6];
    p.layers[0].transform.rotation = 35.0;
    let r = render_clean(&p, &s);
    let mut plain = p.clone();
    plain.layers[0].masks.clear();
    let unmasked = render_clean(&plain, &s);
    let mut inside_left = 0;
    for y in 0..H {
        for x in 0..W {
            let (a, u) = (alpha(&r, x, y), alpha(&unmasked, x, y));
            if x >= 35 {
                assert_eq!(a, 0, "({x}, {y})");
            } else if (2..=28).contains(&x) && (2..H - 2).contains(&y) {
                assert!(a.abs_diff(u) <= 1, "({x}, {y}): {a} vs {u}");
                inside_left += usize::from(u == 255);
            }
        }
    }
    assert!(
        inside_left > 100,
        "the layer covers the left half: {inside_left}"
    );
}

/// A matte layer at half opacity gives a premultiplied composite: its luma is half the white's,
/// not white's luma (straight colour) nor the luma of the encoded premultiplied value.
#[test]
fn translucent_matte_luma_is_premultiplied() {
    let (p, s) = track_case("luma", on_track("m1", "w", "V9", 0.5));
    let r = render_clean(&p, &s);
    assert!(
        alpha(&r, 20, 20).abs_diff(128) <= 1,
        "{}",
        alpha(&r, 20, 20)
    );
}

/// A nested group `item` of `children` (a 32 × 48 timeline) at `x` px from the centre, its
/// instance's track mattes `mattes`.
fn group(item: &str, x: f64, children: Vec<Layer>, mattes: Vec<(&str, Vec<Layer>)>) -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": item, "kind": "nested", "track": "V2", "local": "0",
        "transform": { "position": [x, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1.0, "blend": "normal",
        "nested": { "timeline": "tl2", "time": "0", "resolution": { "width": 32, "height": 48 } },
        "children": []
    }))
    .unwrap();
    l.children = Some(children);
    let n = l.nested.as_mut().unwrap();
    n.mattes = mattes
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    l
}

/// One timeline nested twice: each instance's child is masked by its own instance's composite
/// of `V9` (opaque in the first, transparent in the second), never the other's.
fn nested_twice() -> (FramePlan, Src) {
    let child = || {
        let mut c = masked(
            image_layer("c1", "w32", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]),
            vec![entry("mk1", "intersect", track_src("V9", "alpha"))],
        );
        c.track = "V1".into();
        c
    };
    let full = on_track("m1", "w32", "V9", 1.0);
    let none = on_track("m1", "w32", "V9", 0.0);
    let p = plan(
        W,
        H,
        vec![
            group("g1", -16.0, vec![child()], vec![("V9", vec![full])]),
            group("g2", 16.0, vec![child()], vec![("V9", vec![none])]),
        ],
    );
    (p, src(vec![("w32", white(32, 48))], vec![]))
}

#[test]
fn nested_instance_twice_uses_its_own_matte() {
    let (p, s) = nested_twice();
    let r = render_clean(&p, &s);
    assert_eq!((alpha(&r, 8, 20), alpha(&r, 24, 30)), (255, 255));
    assert_eq!((alpha(&r, 40, 20), alpha(&r, 56, 30)), (0, 0));
}

/// A caption with masks takes no word quads: the provider draws its words inline.
#[test]
fn masked_animated_caption_draws_inline_not_as_quads() {
    let mut c = image("w");
    c.kind = ItemKind::Caption;
    assert!(caption_quads(&c));
    let c = masked(
        c,
        vec![entry(
            "mk1",
            "intersect",
            shape("rect", [0.5; 2], [0.5; 2], 0.0, 0.0),
        )],
    );
    assert!(!caption_quads(&c));
}

fn desaturate() -> EffectPlan {
    EffectPlan {
        params: serde_json::from_value(json!({ "saturation": 0.0 })).unwrap(),
        ..effect("fxColour", "colorAdjust")
    }
}

fn adjustment(mask: Option<MaskPlan>, masks: Vec<Value>) -> Layer {
    let l: Layer = serde_json::from_value(json!({
        "item": "ad1", "kind": "adjustment", "track": "V9", "local": "0",
        "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 0.8, "blend": "normal"
    }))
    .unwrap();
    let mut l = masked(l, masks);
    l.effects = vec![desaturate()];
    l.mask = mask;
    l
}

fn legacy(matte: &str, invert: bool) -> MaskPlan {
    MaskPlan {
        matte: matte.into(),
        feather: 2.0,
        choke: 0.0,
        invert,
        time: fin_core::Rational::zero(),
    }
}

/// An adjustment layer's weight is the fold's: one list matte is the legacy mask's bytes, a
/// full intersect then a subtract the inverted legacy mask's, and a shape weights its rect.
#[test]
fn masked_adjustment_layer_weights_by_the_fold() {
    let s = src(
        vec![("ramp", opaque_ramp(W, H))],
        vec![("a", matte(ramp_x)), ("one", matte(|_, _| 255))],
    );
    let base = || image("ramp");
    let draw = |a: Layer| render_clean(&plan(W, H, vec![base(), a]), &s);
    let feathered = |e: Value| with(e, "feather", json!(2.0));
    let want = draw(adjustment(Some(legacy("a", false)), vec![]));
    let got = draw(adjustment(
        None,
        vec![feathered(entry("mk1", "intersect", matte_src("a")))],
    ));
    assert_eq!(got.rgba8, want.rgba8, "one matte");
    let want = draw(adjustment(Some(legacy("a", true)), vec![]));
    let got = draw(adjustment(
        None,
        vec![
            entry("mk1", "intersect", matte_src("one")),
            feathered(entry("mk2", "subtract", matte_src("a"))),
        ],
    ));
    assert_eq!(got.rgba8, want.rgba8, "intersect then subtract");
    // A rect over the frame's left half (an adjustment layer's box is the frame).
    let rect = shape("rect", [0.25, 0.5], [0.5, 1.0], 0.0, 0.0);
    let got = draw(adjustment(None, vec![entry("mk1", "intersect", rect)]));
    let plain = draw(adjustment(None, vec![]));
    let under = render_clean(&plan(W, H, vec![base()]), &s);
    let px = |r: &RenderOutput, x: u32| r.rgba8[(4 * (20 * W + x)) as usize..][..4].to_vec();
    assert_eq!(px(&got, 10), px(&plain, 10));
    assert_eq!(px(&got, 50), px(&under, 50));
    assert_ne!(px(&plain, 50), px(&under, 50));
}

fn limit_skips(r: &RenderOutput, limit: &str) -> usize {
    r.skipped
        .iter()
        .filter(|s| s.code == "MEDIA_LIMIT" && s.details["limit"] == limit)
        .inspect(|s| assert!(s.drawn, "{s:?}"))
        .count()
}

/// Over 16 enabled masks is one `MEDIA_LIMIT {limit: masks}` (the layer drawn without its
/// list); a fifth matte composite in a frame is `MEDIA_LIMIT {limit: matteTracks}` on the mask
/// that reads it. Disabled entries are not in the plan, so only enabled ones count.
#[test]
fn over_the_mask_limit_is_an_issue() {
    let s = src(
        vec![("w", white(W, H)), ("left", halves([255; 4], [0; 4], 32))],
        vec![],
    );
    let rect = || shape("rect", [0.5; 2], [0.5; 2], 0.0, 0.0);
    let n = |k: usize| {
        (0..k)
            .map(|i| entry(&format!("mk{i}"), "intersect", rect()))
            .collect()
    };
    let r = render(&plan(W, H, vec![masked(image("w"), n(16))]), &s);
    assert_eq!(limit_skips(&r, "masks"), 0);
    let r = render(&plan(W, H, vec![masked(image("w"), n(17))]), &s);
    assert_eq!(limit_skips(&r, "masks"), 1);
    // Unmasked: the whole frame.
    assert_eq!(alpha(&r, 2, 2), 255);
    let tracks: Vec<String> = (0..5).map(|i| format!("V{}", 10 + i)).collect();
    let masks = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| entry(&format!("mk{i}"), "intersect", track_src(t, "alpha")))
        .collect();
    let mattes = tracks
        .iter()
        .map(|t| (t.as_str(), vec![on_track("m1", "left", t, 1.0)]))
        .collect();
    let p = with_mattes(plan(W, H, vec![masked(image("w"), masks)]), mattes);
    let r = render(&p, &s);
    assert_eq!(limit_skips(&r, "matteTracks"), 1, "{:?}", r.skipped);
    assert_eq!((alpha(&r, 10, 10), alpha(&r, 50, 10)), (255, 0));
}

/// A layer missing from a matte track is reported on the layer it masks, naming the mask, the
/// track and the source; a list matte the provider lacks is `MATTE_MISSING` with the mask's id.
#[test]
fn matte_failures_name_the_mask_and_the_source() {
    let (p, s) = track_case("alpha", on_track("m1", "gone", "V9", 1.0));
    let r = render(&p, &s);
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    let k = &r.skipped[0];
    assert_eq!(
        (k.item.as_str(), k.code.as_str(), k.drawn),
        ("i1", "ORIGINALS_MISSING", true)
    );
    assert_eq!(k.details["mask"], "mk1");
    assert_eq!(k.details["track"], "V9");
    assert_eq!(k.details["source"], "m1");
    let l = masked(
        image("w"),
        vec![entry("mk7", "intersect", matte_src("nope"))],
    );
    let r = render(&plan(W, H, vec![l]), &src(vec![("w", white(W, H))], vec![]));
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    assert_eq!(
        (r.skipped[0].code.as_str(), r.skipped[0].drawn),
        ("MATTE_MISSING", true)
    );
    assert_eq!(r.skipped[0].details["mask"], "mk7");
    assert_eq!(alpha(&r, 2, 2), 255, "drawn without the entry");
    // A layer of the matte track this build does not draw keeps its details too.
    let mut generator = on_track("m1", "left", "V9", 1.0);
    generator.kind = ItemKind::Generator;
    let (p, s) = track_case("alpha", generator);
    let r = render(&p, &s);
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    let k = &r.skipped[0];
    assert_eq!(
        (k.item.as_str(), k.code.as_str()),
        ("i1", "LAYER_UNAVAILABLE")
    );
    assert_eq!(
        (&k.details["reason"], &k.details["source"]),
        (&json!("notYet"), &json!("m1"))
    );
    assert_eq!(
        (&k.details["mask"], &k.details["track"]),
        (&json!("mk1"), &json!("V9"))
    );
    // A later source kind draws nothing of itself, with an issue.
    let later = json!({ "kind": "unknown", "name": "bezier" });
    let l = masked(image("w"), vec![entry("mk2", "intersect", later)]);
    let r = render(&plan(W, H, vec![l]), &src(vec![("w", white(W, H))], vec![]));
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    assert_eq!(r.skipped[0].details["mask"], "mk2");
    assert_eq!(r.skipped[0].details["maskKind"], "bezier");
}

/// A matte track's layer masked by another matte track whose layer fails: the issue on the
/// layer drawn names the deepest failing source and track, and the masks between them.
#[test]
fn a_nested_matte_failure_names_the_deepest_source() {
    let reader = masked(
        on_track("m1", "left", "V9", 1.0),
        vec![entry("mkA", "intersect", track_src("V8", "alpha"))],
    );
    let (p, s) = track_case("alpha", reader);
    let p = with_mattes(
        p.clone(),
        vec![
            ("V9", p.mattes["V9"].clone()),
            ("V8", vec![on_track("m8", "gone", "V8", 1.0)]),
        ],
    );
    let r = render(&p, &s);
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    let k = &r.skipped[0];
    assert_eq!(
        (k.item.as_str(), k.code.as_str(), k.drawn),
        ("i1", "ORIGINALS_MISSING", true)
    );
    assert_eq!(k.details["mask"], "mk1");
    assert_eq!(k.details["track"], "V8");
    assert_eq!(k.details["source"], "m8");
    assert_eq!(
        k.details["via"],
        json!([{ "track": "V9", "source": "m1", "mask": "mkA" }])
    );
}

/// A list over the mask limit draws the legacy mask alone, so the tracks only it reads make
/// no composite and do not count against the frame's four.
#[test]
fn an_over_limit_list_makes_no_composites() {
    let s = src(
        vec![("w", white(W, H)), ("left", halves([255; 4], [0; 4], 32))],
        vec![],
    );
    let mut over: Vec<Value> = (0..16)
        .map(|i| {
            let rect = shape("rect", [0.5; 2], [1.0; 2], 0.0, 0.0);
            entry(&format!("mk{i}"), "intersect", rect)
        })
        .collect();
    over.push(entry("mkT", "intersect", track_src("A1", "alpha")));
    let mut big = masked(image("w"), over);
    big.item = "i0".into();
    let tracks: Vec<String> = (0..4).map(|i| format!("V{}", 10 + i)).collect();
    let masks = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| entry(&format!("mk{i}"), "intersect", track_src(t, "alpha")))
        .collect();
    let mut mattes: Vec<(&str, Vec<Layer>)> = tracks
        .iter()
        .map(|t| (t.as_str(), vec![on_track("m1", "left", t, 1.0)]))
        .collect();
    mattes.push(("A1", vec![on_track("a1", "left", "A1", 1.0)]));
    let p = with_mattes(plan(W, H, vec![big, masked(image("w"), masks)]), mattes);
    let r = render(&p, &s);
    assert_eq!(limit_skips(&r, "masks"), 1, "{:?}", r.skipped);
    assert_eq!(limit_skips(&r, "matteTracks"), 0, "{:?}", r.skipped);
}

/// The cases both the T0 goldens and the GPU's T1 check cover.
fn cases() -> Vec<(&'static str, FramePlan, Src)> {
    let (rect, rs) = rect_case();
    let (ellipse, es) = ellipse_case(2.0, 4.5);
    let (fold, fs) = two_mattes(["add", "subtract"]);
    let (luma, ls) = {
        let (mut p, s) = track_case("luma", on_track("m1", "grey", "V9", 0.7));
        p.layers[0].transform.scale = [0.75, 0.6];
        p.layers[0].transform.rotation = 35.0;
        (p, s)
    };
    let (nested, ns) = nested_twice();
    let adjust = {
        let s = src(
            vec![("ramp", opaque_ramp(W, H))],
            vec![("a", matte(ramp_x))],
        );
        let e = shape("ellipse", [0.5, 0.5], [0.7, 0.9], 10.0, 0.0);
        let masks = vec![
            with(entry("mk1", "add", e), "feather", json!(5.0)),
            with(
                entry("mk2", "subtract", matte_src("a")),
                "choke",
                json!(2.0),
            ),
        ];
        (plan(W, H, vec![image("ramp"), adjustment(None, masks)]), s)
    };
    vec![
        ("rotated-rounded-rect", rect, rs),
        ("feathered-ellipse", ellipse, es),
        ("matte-fold", fold, fs),
        ("track-luma-rotated", luma, ls),
        ("nested-twice", nested, ns),
        ("adjustment-fold", adjust.0, adjust.1),
    ]
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Golden {
    hashes: BTreeMap<String, String>,
    render_version: u32,
}

/// T0: the six mask plans' reference renders hash to `golden/mask_list.json`'s
/// (`FIN_BLESS_T0=1` re-blesses; `FIN_REFERENCE_PNG=<dir>` writes them for inspection).
#[test]
fn mask_list_t0() {
    let mut got = BTreeMap::new();
    for (name, p, s) in cases() {
        let r = render(&p, &s);
        assert!(r.skipped.is_empty(), "{name}: {:?}", r.skipped);
        if let Ok(dir) = std::env::var("FIN_REFERENCE_PNG") {
            common::write_png(&dir, &format!("mask-list-{name}"), r.size, &r.rgba8);
        }
        got.insert(
            name.to_string(),
            blake3::hash(&r.rgba8).to_hex().to_string(),
        );
    }
    if std::env::var("FIN_BLESS_T0").is_ok() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/mask_list.json");
        let doc = json!({ "hashes": got, "renderVersion": RENDER_VERSION });
        std::fs::write(path, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
        return;
    }
    let golden: Golden = serde_json::from_str(GOLDEN).unwrap();
    assert_eq!(golden.hashes, got);
    assert_eq!(golden.render_version, RENDER_VERSION);
}

/// The GPU within T1 of the reference on every mask list case (`FIN_GPU`; `FIN_REQUIRE_GPU=1`
/// fails without an adapter), with the same skips.
#[cfg(not(target_os = "wasi"))]
#[test]
fn mask_list_within_t1() {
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
    eprintln!("adapter: {:?}", gpu.info());
    let mut c = Compositor::new(&gpu);
    let mut failed = Vec::new();
    let mut all: Vec<(String, FramePlan, Src)> = cases()
        .into_iter()
        .map(|(n, p, s)| (n.to_string(), p, s))
        .collect();
    let (p, s) = track_case("alpha", on_track("m1", "gone", "V9", 1.0));
    all.push(("transitive-missing".into(), p, s));
    for (name, s) in tiny_shapes() {
        for feather in [0.0, 3.0] {
            let (p, src) = one_shape(s.clone(), feather);
            all.push((format!("tiny {name} feather {feather}"), p, src));
        }
    }
    for feather in [0.99e-3, 1.01e-3] {
        let s = shape("ellipse", [0.5, 0.5], [0.8, 0.5], -20.0, 0.0);
        let (p, src) = one_shape(s, feather);
        all.push((format!("feather {feather}"), p, src));
    }
    for (name, p, s) in all {
        for start in [Start::Transparent, Start::OpaqueBlack] {
            let want = reference::render_with(&p, &mut s.clone(), OUT, start);
            let got = c.render_with(&gpu, &p, &mut s.clone(), OUT, start).unwrap();
            assert_eq!(got.skipped, want.skipped, "{name}");
            let m = t1(&want.rgba8, &got.rgba8);
            eprintln!(
                "{name:<24} psnr {:>7.2} dB  max {:>2}  over2 {:.5}",
                m.psnr, m.max_abs, m.over_2
            );
            if !passes(&m) {
                failed.push((name.clone(), m));
            }
        }
    }
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );
}
