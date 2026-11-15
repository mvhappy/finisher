//! The mask's matte stage (6D Decision 9, Task 16; spec §11.3): the one definition both
//! compositors take a mask from. Its passes, in order, on the stage's input (the picture after
//! its effects, at the chain's processed level and `input_level` below it):
//!
//! 1. **Alpha** (`matte.wgsl` `fs_matte`): each texel centre `(x + ½, y + ½)` of a picture the
//!    input's size is mapped by an affine map (for a layer [`matte_mapping`], through the
//!    source's coded → display orientation; for an adjustment layer [`frame_matte_mapping`],
//!    the matte contain-fitted to the frame) to the matte's pixel coordinates `(mx, my)`, and
//!    the matte is read **bilinearly** there: its texels at `⌊m − ½⌋` and the next, clamped to
//!    its edge, each **range-expanded** first (full range `Y / 255`; limited `(Y − 16) / 219`
//!    clamped to 0…1), mixed by the fraction as `a + (b − a)·t` (x, then y). In frame space a
//!    centre outside the matte (`mx < 0`, `my < 0`, `mx ≥ width`, `my ≥ height`) reads 0. The
//!    picture written holds the alpha in every channel.
//! 2. **Choke** (`choke.wgsl`): a separable **min filter** of radius [`choke_radius`] per axis
//!    (`choke` timeline px over the stage input's texel size in timeline px, rounded to whole
//!    texels, at most the axis's length − 1), samples clamped to the edge; a radius above
//!    [`MAX_CHOKE_PASS`] runs as consecutive passes whose radii add up to it (the min of mins
//!    is the min over the summed window, exactly). An axis of radius 0 has no pass.
//! 3. **Feather**: Decision 8's Gaussian (`blur::axis_kernels` with `σ = feather / 3`
//!    timeline px), the blur's own passes on the alpha picture; a large one on its box mip `k`
//!    levels below.
//! 4. **Apply** (`matte.wgsl` `fs_matte_apply`): the alpha `m` at each texel of the stage's
//!    input (its own texel when the alpha is the input's size, else bilinear at the texel
//!    centre in the alpha's texel space, `(x + ½)·w_m / w − ½`, as in pass 1), clamped to 0…1,
//!    **inverted** (`1 − m`) when the mask says so; then for a layer the input's premultiplied
//!    texel times `m` (alpha and colour), for an adjustment layer `m` itself in every channel:
//!    the weight its mix multiplies ([`crate::adjust`]).
//!
//! The stage is the last of a layer's chain, after its effects and before the layer pass's crop
//! and coverage (Decision 9's recorded deviation from §11.3's order: the product is the same
//! per pixel but where bilinear sampling straddles the crop edge). It writes at its input's size
//! and level, so the chain's level delta is unchanged.

use std::sync::Arc;

use fin_core::Resolution;
use fin_core::eval::{Layer, MaskPlan};
use fin_media::{Range, Size};

use super::blur::{self, axis_kernels};
use super::pass::{PassInput, StageInput, StagePass, level_size};
use super::{Resources, Stage, StageChain, StageContext, StageKind, StageShader};
use crate::placement::{frame_matte_mapping, matte_mapping};
use crate::source::LayerIssue;

/// The largest choke radius one pass runs (129 taps); a larger radius runs as several.
pub const MAX_CHOKE_PASS: u32 = 64;

/// A matte frame as the provider hands it over (owned, so it is held beside the layer's
/// picture): its 8-bit luma in the matte file's display orientation (its own rotation tag
/// applied), row-major, tight (`width × height` bytes), and the luma's range (the stage
/// expands limited range, Decision 9). A stage binds it as a [`super::StageInput::Matte`].
#[derive(Debug, Clone, PartialEq)]
pub struct MattePicture {
    pub size: Size,
    pub luma: Vec<u8>,
    pub range: Range,
}

const MATTE: StageShader = StageShader {
    module: "stage matte",
    source: include_str!("../shaders/matte.wgsl"),
    entry: "fs_matte",
};

const APPLY: StageShader = StageShader {
    entry: "fs_matte_apply",
    ..MATTE
};

const CHOKE_H: StageShader = StageShader {
    module: "stage choke",
    source: include_str!("../shaders/choke.wgsl"),
    entry: "fs_choke_h",
};

const CHOKE_V: StageShader = StageShader {
    entry: "fs_choke_v",
    ..CHOKE_H
};

/// The choke of `choke_timeline_px` timeline pixels in whole texels of a picture whose texel
/// spans `axis_scale` timeline pixels along the axis (Decision 9): `choke / axis_scale`
/// rounded (halves away from 0); 0 when that is not finite and positive.
pub fn choke_radius(choke_timeline_px: f64, axis_scale: f64) -> u32 {
    let r = choke_timeline_px / axis_scale;
    if !(r.is_finite() && r > 0.0) {
        return 0;
    }
    let r = r.round();
    if r >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        r as u32
    }
}

/// Where the alpha pass reads the matte (pass 1 of the module docs).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sampling {
    /// Texel centre → matte pixel coordinates: `[a, b, c, d, e, f]`.
    affine: [f64; 6],
    /// Whether centres outside the matte read 0 (frame space) rather than its edge.
    outside_zero: bool,
}

fn flag(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

/// The alpha pass's uniforms: `[a, b, c, 0]`, `[d, e, f, 0]`, `[limited, outside_zero, 0, 0]`.
fn alpha_uniforms(s: &Sampling, range: Range) -> Vec<f32> {
    let [a, b, c, d, e, f] = s.affine.map(|v| v as f32);
    vec![
        a,
        b,
        c,
        0.0,
        d,
        e,
        f,
        0.0,
        flag(range == Range::Limited),
        flag(s.outside_zero),
        0.0,
        0.0,
    ]
}

/// The alpha pass's parameters, read from its uniforms (the reference reads them as the
/// shader does).
#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) struct AlphaParams {
    pub affine: [f32; 6],
    pub limited: bool,
    pub outside_zero: bool,
}

#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) fn alpha_params(u: &[f32]) -> AlphaParams {
    AlphaParams {
        affine: [u[0], u[1], u[2], u[4], u[5], u[6]],
        limited: u[8] > 0.5,
        outside_zero: u[9] > 0.5,
    }
}

/// The apply pass's parameters (`[invert, sampled, weight only, 0]`, then 8 unused).
#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) struct ApplyParams {
    pub invert: bool,
    pub sampled: bool,
    pub weight_only: bool,
}

#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) fn apply_params(u: &[f32]) -> ApplyParams {
    ApplyParams {
        invert: u[0] > 0.5,
        sampled: u[1] > 0.5,
        weight_only: u[2] > 0.5,
    }
}

/// A choke pass's radius (`[radius, 0, 0, 0]`).
#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) fn choke_pass_radius(u: &[f32]) -> usize {
    u[0] as usize
}

/// One axis's choke passes: radii of at most [`MAX_CHOKE_PASS`] adding up to `radius`.
fn choke_passes(radius: u32, shader: StageShader) -> impl Iterator<Item = StagePass> {
    let mut left = radius;
    std::iter::from_fn(move || {
        if left == 0 {
            return None;
        }
        let r = left.min(MAX_CHOKE_PASS);
        left -= r;
        Some(StagePass::new(shader, vec![r as f32, 0.0, 0.0, 0.0]))
    })
}

/// The stage's passes on an input built for `c` (module docs): alpha, choke, feather, apply.
fn passes(
    m: &MaskPlan,
    matte: &Arc<MattePicture>,
    sampling: Sampling,
    c: &StageContext,
    weight_only: bool,
) -> Vec<StagePass> {
    let input = level_size(c.processed, c.input_level);
    let texel = f64::from(1u32 << c.input_level.min(31));
    let mut out = vec![
        StagePass::new(MATTE, alpha_uniforms(&sampling, matte.range))
            .reading(PassInput::StageInput)
            .with(StageInput::Matte(matte.clone())),
    ];
    let radius = |k: usize, len: u32| {
        choke_radius(m.choke, c.axis_scale[k] * texel).min(len.saturating_sub(1))
    };
    out.extend(choke_passes(radius(0, input.width), CHOKE_H));
    out.extend(choke_passes(radius(1, input.height), CHOKE_V));
    let mut level = 0;
    if let Some([x, y]) = axis_kernels(m.feather, c) {
        level = x.level;
        out.extend((0..level).map(|_| StagePass::box_down()));
        for (k, shader) in [(x, blur::H_SHADER), (y, blur::V_SHADER)] {
            if k.taps.len() > 1 {
                out.push(StagePass::new(shader, blur::uniforms(&k)));
            }
        }
    }
    out.push(
        StagePass::new(
            APPLY,
            // The module's one uniform block: three `vec4f`s, the last two unused here.
            [flag(m.invert), flag(level > 0), flag(weight_only)]
                .into_iter()
                .chain([0.0; 9])
                .collect(),
        )
        .reading(PassInput::StageInput)
        .with(StageInput::Picture(PassInput::Previous)),
    );
    out
}

/// The matte stage of a layer's mask `m`, for a chain built for `c` (the matte sampled through
/// the picture's display rotation, [`matte_mapping`]); the provider's issue (`MATTE_MISSING`,
/// …) when it gave no matte.
pub(crate) fn build(
    _: &Layer,
    m: &MaskPlan,
    c: &StageContext,
    res: &Resources,
) -> Result<Stage, LayerIssue> {
    let matte = res.matte()?;
    let input = level_size(c.processed, c.input_level);
    let sampling = Sampling {
        affine: matte_mapping(c.rotation, input, matte.size),
        outside_zero: false,
    };
    Ok(Stage {
        kind: StageKind::Matte,
        passes: passes(m, &matte, sampling, c, false),
    })
}

/// An adjustment layer's mask weight (6D Decision 10): a chain over the accumulation (`target`
/// pixels for a frame of `frame`, built for [`crate::adjust::context`]) whose one stage writes
/// the mask's weight at every pixel, the matte contain-fitted to the frame
/// ([`frame_matte_mapping`]); the provider's issue when it gave no matte.
pub(crate) fn frame_weight(
    m: &MaskPlan,
    frame: Resolution,
    target: Size,
    res: &Resources,
) -> Result<StageChain, LayerIssue> {
    let matte = res.matte()?;
    let context = crate::adjust::context(frame, target);
    let sampling = Sampling {
        affine: frame_matte_mapping(frame, target, matte.size),
        outside_zero: true,
    };
    let stage = Stage {
        kind: StageKind::Matte,
        passes: passes(m, &matte, sampling, &context, true),
    };
    Ok(StageChain {
        stages: vec![stage],
        context,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whole texels, halves away from 0; nothing for a choke that is not positive.
    #[test]
    fn choke_radius_rounds_to_whole_texels() {
        assert_eq!(choke_radius(1.0, 1.0), 1);
        assert_eq!(choke_radius(1.0, 0.5), 2);
        assert_eq!(choke_radius(3.0, 2.0), 2);
        assert_eq!(choke_radius(0.4, 1.0), 0);
        for bad in [0.0, -2.0, f64::NAN, f64::INFINITY] {
            assert_eq!(choke_radius(bad, 1.0), 0, "{bad}");
        }
        assert_eq!(choke_radius(1.0, 0.0), 0);
    }

    /// A radius above one pass's runs as passes adding up to it.
    #[test]
    fn large_chokes_split_into_passes() {
        let radii: Vec<f32> = choke_passes(150, CHOKE_H).map(|p| p.uniforms[0]).collect();
        assert_eq!(radii, [64.0, 64.0, 22.0]);
        assert_eq!(choke_passes(0, CHOKE_H).count(), 0);
    }
}
