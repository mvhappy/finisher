//! `blur` (6D Decision 8, Task 11): a separable Gaussian, `σ = radius / 3` timeline pixels
//! (so `radius` is the kernel's visible reach, ±3σ), converted per axis to the stage input's
//! pixels by [`crate::placement::axis_scale`] ([`StageContext::axis_scale`], at `ℓ`; a texel
//! `input_level` levels below spans `2^input_level` times as much), so a blur looks the same at
//! any output size and source resolution, and is anisotropic in source space under a
//! non-uniform scale (round on screen).
//!
//! - **Taps** ([`gauss`]): half-width `⌈3σ⌉`, weights `exp(−x²/2σ²)` in `f64` (`libm`),
//!   normalised to sum 1, handed to both compositors as `f32` uniforms (centre first), so the
//!   GPU (`blur.wgsl`) and the reference (`reference/blur.rs`) take the same weights.
//! - **Large radii:** a half-width above [`MAX_HALF`] runs on the box mip `k = ⌈log2(half /
//!   64)⌉` levels below the input (`k` box-down passes, σ divided by `2^k`); the larger axis
//!   picks `k` for both. The chain then ends `k` levels lower
//!   ([`super::StageChain::level_delta`]) and the layer pass samples the blurred copy back
//!   bilinearly.
//! - **Passes:** one horizontal, one vertical, on premultiplied values (so transparent texels
//!   never darken an edge), samples outside the picture clamped to its edge; each texel is
//!   `centre·w₀ + Σᵢ (left_i + right_i)·wᵢ` in that order. An axis whose kernel is one tap has
//!   no pass.
//! - **`radius = 0`** (or kernels of one tap on both axes) is a stage with no passes: the walk
//!   hands its input on untouched, bit-exact.

use fin_core::eval::{EffectPlan, PlanValue};
use fin_media::Size;

use super::pass::{StagePass, level_size};
use super::{Resources, Stage, StageContext, StageKind, StageShader};
use crate::source::LayerIssue;

/// The largest half-width a pass runs at (65 taps, centre included); a wider kernel runs on a
/// box mip of the input.
pub const MAX_HALF: u32 = 64;

/// The uniform block (`blur.wgsl`'s `Blur`): a header `vec4f` (the tap count in `x`), then the
/// taps in 17 `vec4f`s.
const UNIFORMS: usize = 4 + 4 * (MAX_HALF as usize + 1).div_ceil(4);

pub(crate) const H_SHADER: StageShader = StageShader {
    module: "stage blur",
    source: include_str!("../shaders/blur.wgsl"),
    entry: "fs_blur_h",
};

pub(crate) const V_SHADER: StageShader = StageShader {
    entry: "fs_blur_v",
    ..H_SHADER
};

/// A Gaussian's taps (centre first, normalised to sum 1) and the downsampled level it runs at.
#[derive(Debug, Clone, PartialEq)]
pub struct GaussKernel {
    pub taps: Vec<f32>,
    pub level: u32,
}

/// The kernel of `sigma_px` input pixels (Decision 8): its level `k = ⌈log2(⌈3σ⌉ / 64)⌉` (0
/// when `⌈3σ⌉ ≤ 64`) and the taps of `σ / 2^k` there (at most 65). A σ that is not finite
/// and positive is the single tap `[1]` at level 0.
pub fn gauss(sigma_px: f64) -> GaussKernel {
    let level = level_for(sigma_px);
    GaussKernel {
        taps: taps(sigma_px / f64::from(1u32 << level)),
        level,
    }
}

/// The blur of `radius` timeline pixels for a stage built for `c`: one kernel per axis of the
/// stage's input (x, y), both at one level, the larger of the two axes' [`gauss`] levels,
/// capped where the input's box chain reaches 1 × 1 (a half-width still above [`MAX_HALF`]
/// there is cut to it). `None` is a pass-through: `radius` not positive (or not finite), or
/// one tap on both axes at level 0.
pub fn axis_kernels(radius: f64, c: &StageContext) -> Option<[GaussKernel; 2]> {
    if !(radius.is_finite() && radius > 0.0) {
        return None;
    }
    let texel = f64::from(1u32 << c.input_level.min(31));
    let sigma = c.axis_scale.map(|s| radius / 3.0 / (s * texel));
    let level = level_for(sigma[0])
        .max(level_for(sigma[1]))
        .min(halvings(level_size(c.processed, c.input_level)));
    let k = f64::from(1u32 << level);
    let [x, y] = sigma.map(|s| GaussKernel {
        taps: taps(s / k),
        level,
    });
    if level == 0 && x.taps.len() == 1 && y.taps.len() == 1 {
        return None;
    }
    Some([x, y])
}

/// The smallest `k` with `⌈3σ⌉ ≤ 64 · 2^k`: `⌈log2(⌈3σ⌉ / 64)⌉`, exact in integers.
fn level_for(sigma: f64) -> u32 {
    let half = half_width(sigma);
    let mut k = 0;
    while k < 31 && half > u64::from(MAX_HALF) << k {
        k += 1;
    }
    k
}

/// `⌈3σ⌉` (0 for a σ that is not finite and positive).
fn half_width(sigma: f64) -> u64 {
    if !(sigma.is_finite() && sigma > 0.0) {
        return 0;
    }
    let h = (3.0 * sigma).ceil();
    if h >= u64::MAX as f64 {
        u64::MAX
    } else {
        h as u64
    }
}

/// How many halvings take `size` to 1 × 1.
fn halvings(size: Size) -> u32 {
    let (mut w, mut h, mut n) = (size.width.max(1), size.height.max(1), 0);
    while w > 1 || h > 1 {
        w = w.div_ceil(2);
        h = h.div_ceil(2);
        n += 1;
    }
    n
}

/// The taps of `sigma`, centre first: half-width `⌈3σ⌉` (at most [`MAX_HALF`]), weights
/// `exp(−x²/2σ²)` in `f64`, normalised so the whole kernel (both sides) sums to 1.
fn taps(sigma: f64) -> Vec<f32> {
    let half = half_width(sigma).min(u64::from(MAX_HALF)) as u32;
    if half == 0 {
        return vec![1.0];
    }
    let w: Vec<f64> = (0..=half)
        .map(|x| {
            let x = f64::from(x);
            libm::exp(-(x * x) / (2.0 * sigma * sigma))
        })
        .collect();
    let mut sum = w[0];
    for v in &w[1..] {
        sum += 2.0 * v;
    }
    w.iter().map(|v| (v / sum) as f32).collect()
}

/// A pass's uniforms: `[taps, 0, 0, 0]`, then the taps, padded to [`UNIFORMS`].
pub(crate) fn uniforms(k: &GaussKernel) -> Vec<f32> {
    let mut u = vec![k.taps.len() as f32, 0.0, 0.0, 0.0];
    u.extend_from_slice(&k.taps);
    u.resize(UNIFORMS, 0.0);
    u
}

/// The taps a pass's uniforms carry (the reference reads them, as the shader does).
#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) fn uniform_taps(u: &[f32]) -> &[f32] {
    &u[4..4 + u[0] as usize]
}

pub(crate) fn build(e: &EffectPlan, c: &StageContext, _: &Resources) -> Result<Stage, LayerIssue> {
    let radius = match e.params.get("radius") {
        Some(PlanValue::Number(r)) => *r,
        _ => 0.0,
    };
    let mut passes = Vec::new();
    if let Some([x, y]) = axis_kernels(radius, c) {
        passes.extend((0..x.level).map(|_| StagePass::box_down()));
        for (k, shader) in [(x, H_SHADER), (y, V_SHADER)] {
            if k.taps.len() > 1 {
                passes.push(StagePass::new(shader, uniforms(&k)));
            }
        }
    }
    Ok(Stage {
        kind: StageKind::Blur,
        passes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `k = ⌈log2(⌈3σ⌉ / 64)⌉`, never more than 65 taps.
    #[test]
    fn level_is_ceil_log2_of_half_over_64() {
        for (sigma, level) in [
            (1.0, 0),
            (64.0 / 3.0, 0),
            (64.1 / 3.0, 1),
            (128.0 / 3.0, 1),
            (129.0 / 3.0, 2),
            (200.0 / 3.0, 2),
            (1000.0, 6),
        ] {
            let k = gauss(sigma);
            assert_eq!(k.level, level, "{sigma}");
            assert!(k.taps.len() <= MAX_HALF as usize + 1, "{sigma}");
        }
        for s in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let one = GaussKernel {
                taps: vec![1.0],
                level: 0,
            };
            assert_eq!(gauss(s), one, "{s}");
        }
    }

    /// The level stops where the input's chain reaches 1 × 1, the taps cut to 65.
    #[test]
    fn level_capped_at_one_texel() {
        let c = StageContext {
            level: 0,
            processed: Size::new(4, 2),
            axis_scale: [1.0, 1.0],
            input_level: 0,
            rotation: fin_media::Rotation::R0,
            part: None,
            frame: None,
        };
        let [x, y] = axis_kernels(3000.0, &c).unwrap();
        assert_eq!((x.level, y.level), (2, 2));
        assert_eq!(x.taps.len(), MAX_HALF as usize + 1);
    }

    #[test]
    fn uniforms_round_trip() {
        let k = gauss(5.0);
        let u = uniforms(&k);
        assert_eq!(u.len(), UNIFORMS);
        assert_eq!(uniform_taps(&u), &k.taps[..]);
    }
}
