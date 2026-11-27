//! The mask list's coverage passes that read no matte (arch D47, #314; plan arch-vocabularies
//! Task 7 points 1 and 5), and the fold's pass (`mask.wgsl`; the reference twins are
//! `reference/mask.rs`'s). Each writes one value ([`super::PassFormat::Single`]) at its input's
//! size.
//!
//! - **Shape** (`fs_mask_shape`): each texel centre is mapped to the item's display box
//!   before crop in timeline px ([`BoxMap`]), moved to the shape's frame (`q = Rᵀ(p − c)`, `R`
//!   the clockwise rotation of the layer matrix's convention), and its signed distance `d`
//!   (positive outside) taken: the rounded rectangle's exactly (`k = |q| − h + r`,
//!   `d = |max(k, 0)| + min(max(kx, ky), 0) − r`, `r = radius · min(hx, hy)`), the ellipse's by
//!   the scaled-circle approximation over its gradient (`k0 = |q / h|`, `k1 = |q / h²|`,
//!   `d = k0·(k0 − 1) / k1`; `−min(hx, hy)` at the centre). The choke moves it (`d + choke`);
//!   the coverage is `clamp(½ − d, 0, 1)` (the edge-coverage rule, media §5.1) unfeathered,
//!   else the Gaussian edge `½·erfc(d / (σ√2))`, `σ = feather / 3`: no blur pass (a feather
//!   below [`MIN_FEATHER`] is none). A shape whose half-width or half-height is below
//!   [`MIN_HALF`] box px (0 included) covers nothing.
//! - **Track** (`fs_mask_track`): each texel centre is mapped to its instance's composite
//!   (output px of the accumulation it is drawn into, through the layer's placement) and the
//!   composite read bilinearly there at level 0, texels outside it transparent: its alpha, or
//!   the Rec. 709 luma of its **premultiplied** linear colour (`α · Y(lin(c / α))`), so a
//!   translucent matte pixel masks in proportion. The matte's choke and feather passes follow.
//! - **Fold** (`fs_mask_first`, `fs_mask_fold`): a coverage read as the matte stage's apply
//!   reads its alpha (own texel, bilinear below the input's size, a part's domain), clamped,
//!   inverted when asked, combined with the accumulated `m` (the start value for the first:
//!   1, or 0 when the first mask adds) by its mode: `m·c`, `m·(1 − c)` or `m + c − m·c`.
//!
//! Every pass of the module takes one uniform block of four `vec4f`s.

use fin_core::model::{MaskMode, MatteChannel, ShapeKind};
use fin_media::Size;

use super::StageShader;
use super::pass::{PassInput, StageInput, StagePass};
use crate::geometry::degrees_sin_cos;
use crate::matte_track::MatteKey;

const SHADER: StageShader = StageShader {
    module: "stage mask",
    source: include_str!("../shaders/mask.wgsl"),
    entry: "fs_mask_shape",
};

const TRACK: StageShader = StageShader {
    entry: "fs_mask_track",
    ..SHADER
};

pub(crate) const FIRST: StageShader = StageShader {
    entry: "fs_mask_first",
    ..SHADER
};

pub(crate) const FOLD: StageShader = StageShader {
    entry: "fs_mask_fold",
    ..SHADER
};

/// Where a shape is drawn: the map from a texel centre of the stage's input to the display
/// box's timeline px, and the box's size there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BoxMap {
    pub affine: [f64; 6],
    pub size: [f64; 2],
}

/// A shape entry's resolved numbers (the plan's [`fin_core::eval::MaskSourcePlan::Shape`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shape {
    pub kind: ShapeKind,
    pub center: [f64; 2],
    pub size: [f64; 2],
    pub rotation: f64,
    pub radius: f64,
}

/// The smallest half-size a shape covers anything with, in box px: below it a side is no side
/// (an ellipse's `q / h²` overflows `f32` near 1e-18 px), so the shape covers nothing.
pub(crate) const MIN_HALF: f32 = 1.0e-4;

/// The smallest feather a shape's edge is feathered by, in px: below it the `erfc` edge would
/// be steeper than `f32` positions resolve, so the edge is the unfeathered one.
pub(crate) const MIN_FEATHER: f64 = 1.0e-3;

fn flag(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

/// The shape's coverage pass: `[a, b, c, ellipse]`, `[d, e, f, r]`, `[cx, cy, hx, hy]`,
/// `[cos, sin, choke, σ]`, lengths in box px.
pub(crate) fn shape_pass(s: &Shape, choke: f64, feather: f64, b: &BoxMap) -> StagePass {
    let [w, h] = b.size;
    let [a, b0, c, d, e, f] = b.affine;
    let mut half = [0.5 * (s.size[0] * w).abs(), 0.5 * (s.size[1] * h).abs()];
    if half[0].min(half[1]) < f64::from(MIN_HALF) {
        half = [0.0; 2];
    }
    let r = s.radius.clamp(0.0, 1.0) * half[0].min(half[1]);
    let (sin, cos) = degrees_sin_cos(s.rotation);
    let sigma = if feather >= MIN_FEATHER {
        feather / 3.0
    } else {
        0.0
    };
    let u = [
        [a, b0, c, f64::from(flag(s.kind == ShapeKind::Ellipse))],
        [d, e, f, r],
        [s.center[0] * w, s.center[1] * h, half[0], half[1]],
        [cos, sin, choke, sigma],
    ];
    StagePass::new(SHADER, u.iter().flatten().map(|&v| v as f32).collect())
        .reading(PassInput::StageInput)
        .single()
}

/// A shape pass's parameters, read from its uniforms as the shader reads them.
#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) struct ShapeParams {
    pub affine: [f32; 6],
    pub ellipse: bool,
    pub radius: f32,
    pub center: [f32; 2],
    pub half: [f32; 2],
    pub cos: f32,
    pub sin: f32,
    pub choke: f32,
    pub sigma: f32,
}

#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) fn shape_params(u: &[f32]) -> ShapeParams {
    ShapeParams {
        affine: [u[0], u[1], u[2], u[4], u[5], u[6]],
        ellipse: u[3] > 0.5,
        radius: u[7],
        center: [u[8], u[9]],
        half: [u[10], u[11]],
        cos: u[12],
        sin: u[13],
        choke: u[14],
        sigma: u[15],
    }
}

/// A track entry's first pass: the composite of `key` read through `affine` (texel centre to
/// composite px), its alpha or luma: `[a, b, c, luma]`, `[d, e, f, 0]`, then 8 unused.
pub(crate) fn track_pass(key: MatteKey, channel: MatteChannel, affine: [f64; 6]) -> StagePass {
    let [a, b, c, d, e, f] = affine.map(|v| v as f32);
    let luma = flag(channel == MatteChannel::Luma);
    StagePass::new(
        TRACK,
        [a, b, c, luma, d, e, f, 0.0]
            .into_iter()
            .chain([0.0; 8])
            .collect(),
    )
    .reading(PassInput::StageInput)
    .with(StageInput::Track(key))
    .single()
}

#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) struct TrackParams {
    pub affine: [f32; 6],
    pub luma: bool,
}

#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) fn track_params(u: &[f32]) -> TrackParams {
    TrackParams {
        affine: [u[0], u[1], u[2], u[4], u[5], u[6]],
        luma: u[3] > 0.5,
    }
}

/// How a fold pass reads its coverage: `sampled` (below the input's size) and a part domain's
/// `at` (`[domain, before x, before y, 1 / 2^k, 1 / 2^k]`, [`super::matte::Coverage`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Read {
    pub sampled: bool,
    pub at: [f32; 5],
}

/// A fold pass: `[invert, sampled, domain, mode]`, `[before x, before y, 1 / 2^k, 1 / 2^k]`,
/// `[start, 0, 0, 0]`, then 4 unused; mode 0 `intersect`, 1 `subtract`, 2 `add`.
pub(crate) fn fold_uniforms(invert: bool, read: Read, mode: MaskMode, start: f32) -> Vec<f32> {
    let mode = match mode {
        MaskMode::Intersect => 0.0,
        MaskMode::Subtract => 1.0,
        MaskMode::Add => 2.0,
    };
    let [domain, bx, by, sx, sy] = read.at;
    vec![
        flag(invert),
        flag(read.sampled),
        domain,
        mode,
        bx,
        by,
        sx,
        sy,
        start,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
    ]
}

#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) struct FoldParams {
    pub invert: bool,
    pub sampled: bool,
    pub domain: Option<([f32; 2], [f32; 2])>,
    pub mode: u32,
    pub start: f32,
}

#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) fn fold_params(u: &[f32]) -> FoldParams {
    FoldParams {
        invert: u[0] > 0.5,
        sampled: u[1] > 0.5,
        domain: (u[2] > 0.5).then(|| ([u[4], u[5]], [u[6], u[7]])),
        mode: u[3] as u32,
        start: u[8],
    }
}

/// `m` combined with coverage `c` by `mode` (0 `intersect`, 1 `subtract`, 2 `add`), as
/// `fs_mask_first` and `fs_mask_fold` combine them.
#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) fn combine(mode: u32, m: f32, c: f32) -> f32 {
    match mode {
        0 => m * c,
        1 => m * (1.0 - c),
        _ => m + c - m * c,
    }
}

/// The affine map from a texel centre of an input of `input` texels to box px, for a picture
/// whose display box `matte_mapping` (with a 1 × 1 matte) normalises and that spans `box_px`.
pub(crate) fn box_affine(normalised: [f64; 6], box_px: [f64; 2]) -> [f64; 6] {
    let [a, b, c, d, e, f] = normalised;
    let [w, h] = box_px;
    [a * w, b * w, c * w, d * h, e * h, f * h]
}

/// The map from a texel centre of `input` texels (coded-normalised `(x + ½) / w`) to the
/// accumulation's px through the layer's frame matrix and output scale.
pub(crate) fn out_affine(matrix: [f64; 6], out: [f64; 2], input: Size) -> [f64; 6] {
    let [a, b, c, d, e, f] = matrix;
    let (w, h) = (
        f64::from(input.width.max(1)),
        f64::from(input.height.max(1)),
    );
    let [sx, sy] = out;
    [
        sx * a / w,
        sx * b / h,
        sx * c,
        sy * d / w,
        sy * e / h,
        sy * f,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shader's guard is `MIN_HALF`'s value.
    #[test]
    fn the_shader_floors_half_sizes_at_min_half() {
        assert_eq!(MIN_HALF, 1.0e-4);
        assert!(SHADER.source.contains("h.x >= 1.0e-4 && h.y >= 1.0e-4"));
    }
}
