//! Clip transitions (spec §5.1 step 8; 6D Decisions 4 and 10, owner decision 2026-11-15): the
//! pro dissolve. With `below` the accumulation under the lower of the two sides, `A′` the
//! outgoing layer over `below` as it would be with no transition and `B′` the incoming one
//! over the same `below` (layers between the two sides are part of both), the frame is
//! `(1 − s)·A′ + s·B′`, `s = p` (`linear`) or the ease `3p² − 2p³` (`equalPower`, video only),
//! `crossfade` in display-encoded premultiplied values and `dissolve` in linear light.

use std::collections::BTreeMap;

use fin_compositor::RgbaColour;
use fin_core::BlendMode;
use fin_core::eval::{EffectPlan, FramePlan, ItemKind, Layer, PlanValue, Role, TransitionState};
use fin_media::Size;
use fin_media::colour::convert::{from_linear, to_linear};
use serde_json::json;

use super::chains::effect;
use super::pictures::{
    Raster, Rasters, gradient, image_layer, opaque_ramp, plan, premultiply, solid, square,
};

/// Clip A's colour (opaque, Rec.709 encoded).
pub const A: [u8; 4] = [200, 60, 20, 255];
/// Clip B's colour.
pub const B: [u8; 4] = [30, 120, 220, 255];
/// The non-black backdrop's colour.
pub const BELOW: [u8; 4] = [90, 140, 60, 255];
/// The frame and output size.
pub const SIZE: Size = Size {
    width: 16,
    height: 16,
};
pub const KINDS: [&str; 2] = ["crossfade", "dissolve"];
pub const CURVES: [&str; 2] = ["linear", "equalPower"];
/// Progress values strictly inside the window.
pub const MID: [f64; 3] = [0.25, 0.5, 0.75];
/// Just before the window's end (eval's progress is below 1).
pub const END: f64 = 1.0 - 1e-6;

pub fn transition(kind: &str, curve: &str, progress: f64, role: &str) -> TransitionState {
    transition_id("tr1", kind, curve, progress, role)
}

/// [`transition`] with the id `id` (one per track when several are open in a frame).
pub fn transition_id(
    id: &str,
    kind: &str,
    curve: &str,
    progress: f64,
    role: &str,
) -> TransitionState {
    serde_json::from_value(json!({
        "id": id,
        "kind": kind,
        "curve": curve,
        "progress": progress,
        "role": role
    }))
    .unwrap()
}

/// A full-frame clip of `asset` (a raster through the picture provider), in `t`.
pub fn clip(item: &str, asset: &str, t: Option<TransitionState>) -> Layer {
    let mut l = image_layer(item, asset, BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    l.kind = ItemKind::Clip;
    l.transition = t;
    l
}

/// `c` at straight alpha `a`, premultiplied.
fn translucent(c: [u8; 4], a: u8) -> [u8; 4] {
    [
        premultiply(c[0], a),
        premultiply(c[1], a),
        premultiply(c[2], a),
        a,
    ]
}

/// The rasters: `a` and `b` opaque, `ah` and `bh` partly transparent, `as` a partly
/// transparent small square of A, `m` an opaque small square (a layer between the two sides),
/// `below` the opaque non-black backdrop.
pub fn rasters() -> Rasters {
    let s = |c| solid(SIZE.width, SIZE.height, c, RgbaColour::Rec709Encoded);
    let w = SIZE.width;
    Rasters(
        [
            ("a", s(A)),
            ("b", s(B)),
            ("ah", s(translucent(A, 160))),
            ("bh", s(translucent(B, 100))),
            ("as", square(w, 3, 11, translucent(A, 200))),
            ("m", square(w, 6, 14, [250, 240, 30, 255])),
            ("below", s(BELOW)),
        ]
        .map(|(k, v)| (k.to_string(), v))
        .into(),
    )
}

/// [`rasters`]' names with gradients instead of flat colours (the same opacity layout: `a`,
/// `b`, `m` and `below` opaque, `ah` and `bh` partly transparent with alpha ramps, `as` and
/// `m` squares in a transparent raster), so a one-LSB rounding offset shows on only some
/// pixels and strict T1 holds against the reference. The straight colours are even, so the
/// crossfade of two opaque sides at 0.5 lands on whole values rather than on rounding ties.
pub fn gradient_rasters() -> Rasters {
    let n = SIZE.width;
    let raster = |seed: u32, alpha: &dyn Fn(u32, u32) -> u8| {
        let mut data = Vec::with_capacity((n * n * 4) as usize);
        for y in 0..n {
            for x in 0..n {
                let a = alpha(x, y);
                let c = [
                    ((x * 15 + seed * 31) % 256) as u8 & !1,
                    ((y * 13 + seed * 17) % 256) as u8 & !1,
                    (((x + y) * 7 + seed * 11) % 256) as u8 & !1,
                ];
                data.extend(c.map(|c| premultiply(c, a)));
                data.push(a);
            }
        }
        Raster {
            size: SIZE,
            data,
            colour: RgbaColour::Rec709Encoded,
        }
    };
    let inside = |lo: u32, hi: u32, a: u8| {
        move |x: u32, y: u32| {
            if (lo..hi).contains(&x) && (lo..hi).contains(&y) {
                a
            } else {
                0
            }
        }
    };
    Rasters(
        [
            ("a", raster(1, &|_, _| 255)),
            ("b", raster(2, &|_, _| 255)),
            ("ah", raster(3, &|x, _| (60 + x * 12) as u8)),
            ("bh", raster(4, &|_, y| (40 + y * 13) as u8)),
            ("as", raster(5, &inside(3, 11, 200))),
            ("m", raster(6, &inside(6, 14, 255))),
            ("below", raster(7, &|_, _| 255)),
        ]
        .map(|(k, v)| (k.to_string(), v))
        .into(),
    )
}

/// An adjustment layer at `opacity` applying `effects`.
pub fn adjustment(item: &str, opacity: f64, effects: Vec<EffectPlan>) -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": item, "kind": "adjustment", "track": "V9", "local": "0",
        "transform": {"position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5]},
        "crop": {"left": 0, "right": 0, "top": 0, "bottom": 0},
        "opacity": opacity, "blend": "normal"
    }))
    .unwrap();
    l.effects = effects;
    l
}

/// The output size of [`blend_stacks`].
pub const STACK_SIZE: Size = Size {
    width: 64,
    height: 48,
};

/// [`blend_stacks`]' rasters: an opaque ramp under gradients with alpha ramps.
pub fn stack_rasters() -> Rasters {
    Rasters(
        [
            ("ramp", opaque_ramp(64, 48)),
            ("g1", gradient(40, 30, 1)),
            ("g2", gradient(50, 36, 2)),
            ("g3", gradient(64, 48, 3)),
            ("g4", gradient(30, 40, 4)),
        ]
        .map(|(k, v)| (k.to_string(), v))
        .into(),
    )
}

/// Stacks the pro rule must hold on beyond [`pro_cases`] (6D Task 12 review O3), at `p`: two
/// tracks' transitions in one frame, sides with `multiply`, `screen`, `overlay`, `add` and
/// `lighten`, and both sides adjustment layers.
pub fn blend_stacks(kind: &str, curve: &str, p: f64) -> Vec<(&'static str, FramePlan)> {
    let il = |i: &str,
              a: &str,
              b: BlendMode,
              o: f64,
              s: f64,
              pos: [f64; 2],
              t: Option<(&str, f64, &str)>| {
        let mut l = image_layer(i, a, b, o, s, pos);
        l.transition = t.map(|(id, p, role)| transition_id(id, kind, curve, p, role));
        l
    };
    let with = |mut l: Layer, role: &str| {
        l.transition = Some(transition_id("t1", kind, curve, p, role));
        l
    };
    let desat = EffectPlan {
        params: BTreeMap::from([("saturation".into(), PlanValue::Number(0.0))]),
        ..effect("fxColour", "colorAdjust")
    };
    let blur = EffectPlan {
        params: BTreeMap::from([("radius".into(), PlanValue::Number(6.0))]),
        ..effect("fxBlur", "blur")
    };
    let base = || {
        il(
            "base",
            "ramp",
            BlendMode::Normal,
            1.0,
            1.0,
            [0.0, 0.0],
            None,
        )
    };
    let (w, h) = (STACK_SIZE.width, STACK_SIZE.height);
    vec![
        (
            "two-tracks",
            plan(
                w,
                h,
                vec![
                    base(),
                    il(
                        "a1",
                        "g1",
                        BlendMode::Normal,
                        0.8,
                        1.2,
                        [-5.0, 3.0],
                        Some(("t1", p, "out")),
                    ),
                    il(
                        "b1",
                        "g2",
                        BlendMode::Multiply,
                        0.9,
                        1.0,
                        [6.0, -2.0],
                        Some(("t1", p, "in")),
                    ),
                    il(
                        "a2",
                        "g3",
                        BlendMode::Screen,
                        0.7,
                        0.9,
                        [0.0, 0.0],
                        Some(("t2", 1.0 - p, "out")),
                    ),
                    il(
                        "b2",
                        "g4",
                        BlendMode::Overlay,
                        1.0,
                        1.1,
                        [3.0, 4.0],
                        Some(("t2", 1.0 - p, "in")),
                    ),
                ],
            ),
        ),
        (
            "both-adjustments",
            plan(
                w,
                h,
                vec![
                    base(),
                    il("mid", "g1", BlendMode::Normal, 1.0, 1.3, [0.0, 0.0], None),
                    with(adjustment("x1", 0.8, vec![desat]), "out"),
                    with(adjustment("x2", 1.0, vec![blur]), "in"),
                ],
            ),
        ),
        (
            "add-side-and-lighten",
            plan(
                w,
                h,
                vec![
                    base(),
                    il(
                        "a1",
                        "g3",
                        BlendMode::Add,
                        0.6,
                        1.0,
                        [0.0, 0.0],
                        Some(("t1", p, "out")),
                    ),
                    il(
                        "b1",
                        "g2",
                        BlendMode::Lighten,
                        0.9,
                        1.0,
                        [6.0, -2.0],
                        Some(("t1", p, "in")),
                    ),
                ],
            ),
        ),
    ]
}

/// Clip A going out and clip B coming in, at `p`.
pub fn a_to_b(kind: &str, curve: &str, p: f64) -> FramePlan {
    plan(
        SIZE.width,
        SIZE.height,
        vec![
            clip("c1", "a", Some(transition(kind, curve, p, "out"))),
            clip("c2", "b", Some(transition(kind, curve, p, "in"))),
        ],
    )
}

/// One clip alone, no transition.
pub fn only(asset: &str) -> FramePlan {
    plan(SIZE.width, SIZE.height, vec![clip("c1", asset, None)])
}

/// The ease the owner chose for video (2026-11-15): `p` linear, smoothstep `3p² − 2p³`
/// equal power (true equal power stays audio's).
pub fn ease(curve: &str, p: f64) -> f64 {
    match curve {
        "linear" => p,
        "equalPower" => 3.0 * p * p - 2.0 * p * p * p,
        _ => unreachable!("{curve}"),
    }
}

/// The weights at `p`: (outgoing, incoming), always summing to 1.
pub fn weights(curve: &str, p: f64) -> (f64, f64) {
    let s = ease(curve, p);
    (1.0 - s, s)
}

/// The texel A → B gives at `p` over the opaque black frame: `(1 − s)·A + s·B`,
/// display-encoded for `crossfade`, in linear light for `dissolve`.
pub fn expected(kind: &str, curve: &str, p: f64) -> [u8; 4] {
    let (wo, wi) = weights(curve, p);
    let [r, g, b] = [0, 1, 2].map(|k| {
        let (a, b) = (f64::from(A[k]) / 255.0, f64::from(B[k]) / 255.0);
        let v = match kind {
            "crossfade" => wo * a + wi * b,
            "dissolve" => {
                let (a, b) = (
                    f64::from(to_linear(a as f32)),
                    f64::from(to_linear(b as f32)),
                );
                f64::from(from_linear((wo * a + wi * b) as f32))
            }
            _ => unreachable!("{kind}"),
        };
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    });
    [r, g, b, 255]
}

/// `(1 − w)·a + w·b` per premultiplied 8-bit texel: encoded for `crossfade`; for `dissolve`
/// premultiplied linear light, `L = (1 − w)·αa·lin(Ca) + w·αb·lin(Cb)`, re-encoded as
/// `from_linear(L / αm)·αm` with `αm` the mixed alpha (0 where `αm` is 0).
pub fn mix(kind: &str, a: &[u8], b: &[u8], w: f64) -> Vec<u8> {
    let mut out = Vec::with_capacity(a.len());
    for (pa, pb) in a.chunks(4).zip(b.chunks(4)) {
        let f = |v: u8| f64::from(v) / 255.0;
        let alpha = (1.0 - w) * f(pa[3]) + w * f(pb[3]);
        for k in 0..3 {
            let v = match kind {
                "crossfade" => (1.0 - w) * f(pa[k]) + w * f(pb[k]),
                "dissolve" => {
                    let straight = |p: &[u8]| {
                        let a = f(p[3]);
                        if a > 0.0 { f(p[k]) / a } else { 0.0 }
                    };
                    let lin = |c: f64| f64::from(to_linear(c as f32));
                    let l =
                        (1.0 - w) * f(pa[3]) * lin(straight(pa)) + w * f(pb[3]) * lin(straight(pb));
                    if alpha > 0.0 {
                        f64::from(from_linear((l / alpha) as f32)) * alpha
                    } else {
                        0.0
                    }
                }
                _ => unreachable!("{kind}"),
            };
            out.push((v.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        out.push((alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    }
    out
}

/// A transition case: the plan, and the two plans whose frames it mixes, `A′` (without the
/// incoming side) and `B′` (without the outgoing side), each with no transition.
pub struct Pro {
    pub name: String,
    pub kind: &'static str,
    pub curve: &'static str,
    pub p: f64,
    pub plan: FramePlan,
    pub a: FramePlan,
    pub b: FramePlan,
}

impl Pro {
    /// The incoming weight `s(p)`.
    pub fn w(&self) -> f64 {
        weights(self.curve, self.p).1
    }
}

/// `layers` without the side `drop`, and with no transition left.
pub fn side(layers: &[Layer], drop: Role) -> FramePlan {
    let kept = layers
        .iter()
        .filter(|l| l.transition.as_ref().is_none_or(|t| t.role != drop))
        .map(|l| Layer {
            transition: None,
            ..l.clone()
        })
        .collect();
    plan(SIZE.width, SIZE.height, kept)
}

/// A stack: its name and its layers bottom first, each an asset and its side (`None`: not in
/// the transition).
type Stack = (&'static str, Vec<(&'static str, Option<&'static str>)>);

/// The stacks the pro rule is checked on.
fn stacks() -> Vec<Stack> {
    vec![
        ("opaque", vec![("a", Some("out")), ("b", Some("in"))]),
        (
            "transparent-out",
            vec![("below", None), ("ah", Some("out")), ("b", Some("in"))],
        ),
        (
            "transparent-in",
            vec![("below", None), ("a", Some("out")), ("bh", Some("in"))],
        ),
        (
            "both-transparent-small",
            vec![("below", None), ("as", Some("out")), ("bh", Some("in"))],
        ),
        (
            "between",
            vec![
                ("below", None),
                ("ah", Some("out")),
                ("m", None),
                ("bh", Some("in")),
            ],
        ),
        (
            "in-below-out",
            vec![("below", None), ("bh", Some("in")), ("ah", Some("out"))],
        ),
        ("fade-in", vec![("below", None), ("bh", Some("in"))]),
        ("fade-out", vec![("below", None), ("ah", Some("out"))]),
    ]
}

/// Every stack under both kinds and both curves at each progress of `ps`.
pub fn pro_cases(ps: &[f64]) -> Vec<Pro> {
    let mut out = Vec::new();
    for (name, stack) in stacks() {
        for kind in KINDS {
            for curve in CURVES {
                for &p in ps {
                    let layers: Vec<Layer> = stack
                        .iter()
                        .enumerate()
                        .map(|(i, (asset, role))| {
                            let t = role.map(|r| transition(kind, curve, p, r));
                            clip(&format!("c{i}"), asset, t)
                        })
                        .collect();
                    out.push(Pro {
                        name: format!("{name} {kind} {curve} at {p}"),
                        kind,
                        curve,
                        p,
                        a: side(&layers, Role::In),
                        b: side(&layers, Role::Out),
                        plan: plan(SIZE.width, SIZE.height, layers),
                    });
                }
            }
        }
    }
    out
}

/// Whether every pixel of `rgba8` is within `tol` of `want` on each channel; the first pixel
/// that is not, otherwise.
pub fn every_pixel(rgba8: &[u8], want: [u8; 4], tol: u8) -> Result<(), [u8; 4]> {
    for p in rgba8.chunks(4) {
        if (0..4).any(|k| p[k].abs_diff(want[k]) > tol) {
            return Err([p[0], p[1], p[2], p[3]]);
        }
    }
    Ok(())
}

/// The first texel where `got` and `want` differ by more than `tol`: (index, got, want).
pub fn first_off(got: &[u8], want: &[u8], tol: u8) -> Option<(usize, Vec<u8>, Vec<u8>)> {
    got.chunks(4)
        .zip(want.chunks(4))
        .enumerate()
        .find(|(_, (g, w))| (0..4).any(|k| g[k].abs_diff(w[k]) > tol))
        .map(|(i, (g, w))| (i, g.to_vec(), w.to_vec()))
}
