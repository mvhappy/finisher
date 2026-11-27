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
//! 2. **Choke** (`choke.wgsl`): a separable **min filter** (a positive `choke`: the edge
//!    shrinks) or **max filter** (a negative one: the edge grows, owner 2026-11-15, as After
//!    Effects' Mask Expansion and Resolve's Shrink/Grow) of radius [`choke_radius`] per axis
//!    (`|choke|` timeline px over the stage input's texel size in timeline px, rounded to whole
//!    texels, at most the axis's length − 1), samples clamped to the edge; a radius above
//!    [`MAX_CHOKE_PASS`] runs as a contiguous pass, then strided ones and a contiguous rest (the
//!    min of mins, or max of maxes, is the min or max over the composed window, exactly; at most
//!    4 passes a side for every radius below 40,000, `choke_passes`). An axis of radius 0 has no
//!    pass.
//! 3. **Feather**: Decision 8's Gaussian (`blur::axis_kernels` with `σ = feather / 3`
//!    timeline px), the blur's own passes on the alpha picture (so it is centred on the edge the
//!    choke moved); a large one on its box mip `k` levels below.
//! 4. **Apply** (`matte.wgsl` `fs_matte_apply`): the alpha `m` at each texel of the stage's
//!    input (its own texel when the alpha is the input's size, else bilinear at the texel
//!    centre in the alpha's texel space, `(x + ½)·w_m / w − ½`, as in pass 1), clamped to 0…1,
//!    **inverted** (`1 − m`) when the mask says so; then for a layer the input's premultiplied
//!    texel times `m` (alpha and colour), for an adjustment layer `m` itself in every channel:
//!    the weight its mix multiplies ([`crate::adjust`]).
//!
//! **Parts** (6D Task 20): the matte of a picture that is a part of its display box (a caption's
//! block, `StageContext::part`) is a frame-space matte, so its choke and feather must not
//! depend on where the part's raster ends. The alpha, choke and feather passes then run on the
//! part's texel grid extended by `domain::Domain`: on each axis by the filters' reach (the
//! choke's radius, the feather's half-width at its level and, on a box mip, two of its texels),
//! at most up to the display box's edge (texels whose centres lie in it) and, on a box mip `k`
//! levels down, from a texel `2^k`-aligned with the box's first, so its mip texels are the
//! box's own.
//! The feather's level is capped where the box's chain (not the part's) reaches 1 × 1 and the
//! choke's radius by the domain's length. The apply pass then reads the alpha at the part's
//! texel `p` as `((p + ½) + before) / 2^k − ½` (bilinear, clamped; its own texel at `k = 0`),
//! so a part's pixels are those of the whole box filtered in one picture, whatever the part's
//! bounds. A domain axis is at most [`MAX_DOMAIN`] texels (or the part's own length): past it
//! the box is cut and the filters clamp there.
//!
//! The alpha, choke and feather passes (and an adjustment layer's weight) write a single value
//! ([`super::PassFormat::Single`], `r16float`: a quarter of an RGBA target); the apply pass of a
//! layer writes its premultiplied picture.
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
use super::pass::{PassInput, PassSize, StageInput, StagePass, level_size};
use super::{Resources, Stage, StageChain, StageContext, StageKind, StageShader};
use crate::placement::{frame_matte_mapping, matte_mapping};
use crate::source::LayerIssue;

mod domain;

pub use domain::MAX_DOMAIN;
use domain::{box_texels, domain};

/// The most taps a side one choke pass reads (129 in all); a larger radius runs as several,
/// strided (`choke_passes`).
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
/// spans `axis_scale` timeline pixels along the axis (Decision 9): `|choke| / axis_scale`
/// rounded (halves away from 0), whichever way the choke moves the edge (its sign); 0 when
/// that is not finite and positive.
pub fn choke_radius(choke_timeline_px: f64, axis_scale: f64) -> u32 {
    let r = choke_timeline_px.abs() / axis_scale;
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
pub(crate) struct Sampling {
    /// Texel centre → matte pixel coordinates: `[a, b, c, d, e, f]`.
    pub affine: [f64; 6],
    /// Whether centres outside the matte read 0 (frame space) rather than its edge.
    pub outside_zero: bool,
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

/// The apply pass's parameters (`[invert, sampled, weight only, domain]`, `[before x, before
/// y, 1 / 2^k, 1 / 2^k]`, then 4 unused): with `domain` the alpha is a part's
/// `domain::Domain` at `k` levels below the input, read at `((p + ½) + before)·(1 / 2^k) − ½`.
#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) struct ApplyParams {
    pub invert: bool,
    pub sampled: bool,
    pub weight_only: bool,
    pub domain: Option<([f32; 2], [f32; 2])>,
}

#[cfg_attr(not(feature = "reference"), allow(dead_code))]
pub(crate) fn apply_params(u: &[f32]) -> ApplyParams {
    ApplyParams {
        invert: u[0] > 0.5,
        sampled: u[1] > 0.5,
        weight_only: u[2] > 0.5,
        domain: (u[3] > 0.5).then(|| ([u[4], u[5]], [u[6], u[7]])),
    }
}

/// A choke pass's taps a side, their stride, and whether it grows the edge (a max, else a
/// min), from its uniforms (`[taps, stride, grow, 0]`).
#[cfg_attr(not(any(feature = "reference", test)), allow(dead_code))]
pub(crate) struct ChokeTaps {
    pub taps: u32,
    pub stride: u32,
    pub grow: bool,
}

#[cfg_attr(not(any(feature = "reference", test)), allow(dead_code))]
pub(crate) fn choke_pass_taps(u: &[f32]) -> ChokeTaps {
    ChokeTaps {
        taps: u[0] as u32,
        stride: (u[1] as u32).max(1),
        grow: u[2] > 0.5,
    }
}

/// One axis's choke passes for `radius` (each at most [`MAX_CHOKE_PASS`] taps a side, `[taps,
/// stride, grow, 0]`, `grow` 1 for a max filter, 0 for a min one, so a shrinking choke's
/// uniforms are what they were before chokes grew): a min (max) filter of radius `R` composed
/// with one of `n` taps `s` apart, where `s ≤ 2R + 1`, is the min (max) filter of radius
/// `R + n·s` (the windows tile without a gap). Each
/// pass takes the stride `s = min(2R + 1, max(1, left / 64))` and `n = min(64, left / s)`
/// taps, `left` the radius still to reach: the first is contiguous (`a = min(r, 64)`), the
/// next ones strided as far as the reach allows, the last contiguous for the rest, so at most
/// 4 passes for every `r < 40,000` (beyond any picture's axis). Reads clamp to the edge, which
/// keeps it exact: a clamped read stands for a window that lies inside the full one (the min
/// over `[x − r, x + r]` within the picture, `choke_passes_are_bounded_and_exact`).
fn choke_passes(radius: u32, shader: StageShader, grow: bool) -> impl Iterator<Item = StagePass> {
    let mut reach = 0u32;
    std::iter::from_fn(move || {
        if reach >= radius {
            return None;
        }
        let left = radius - reach;
        let stride = (2 * reach + 1).min((left / MAX_CHOKE_PASS).max(1));
        let taps = (left / stride).min(MAX_CHOKE_PASS);
        reach += taps * stride;
        let uniforms = vec![taps as f32, stride as f32, flag(grow), 0.0];
        Some(StagePass::new(shader, uniforms).single())
    })
}

/// A mask's coverage passes (the alpha, choke and feather of the module docs) and how a later
/// pass reads their last picture: `sampled` when it lies below the input's size, `at` the
/// apply pass's domain uniforms (`[domain, before x, before y, 1 / 2^k, 1 / 2^k]`).
pub(crate) struct Coverage {
    pub passes: Vec<StagePass>,
    pub sampled: bool,
    pub at: [f32; 5],
}

/// The choke and feather (in timeline px) a mask's coverage passes apply.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Edge {
    pub choke: f64,
    pub feather: f64,
}

/// The coverage passes of a matte read through `sampling` on an input built for `c`: alpha,
/// choke, feather; a part picture's (`c.part`) on its `domain::Domain`.
pub(crate) fn coverage(
    m: Edge,
    matte: &Arc<MattePicture>,
    mut sampling: Sampling,
    c: &StageContext,
) -> Coverage {
    let input = level_size(c.processed, c.input_level);
    let texel = f64::from(1u32 << c.input_level.min(31));
    let choke = [0, 1].map(|k| choke_radius(m.choke, c.axis_scale[k] * texel));
    let room = c
        .part
        .and_then(|_| box_texels(&sampling.affine, matte.size, input));
    let kernels = match room {
        // The feather's level is the box's (Decision 8's cap where its chain reaches 1 × 1).
        Some(r) => {
            let side = |k: usize, len: u32| (r[k][0] + u64::from(len) + r[k][1]) as u32;
            let whole = StageContext {
                processed: Size::new(side(0, input.width), side(1, input.height)),
                axis_scale: c.axis_scale.map(|s| s * texel),
                input_level: 0,
                ..*c
            };
            axis_kernels(m.feather, &whole)
        }
        None => axis_kernels(m.feather, c),
    };
    let level = kernels.as_ref().map_or(0, |[x, _]| x.level);
    let domain = room.map(|r| {
        let step = 1u64 << level;
        let reach = [0, 1].map(|k| {
            let half = kernels.as_ref().map_or(0, |ks| ks[k].taps.len() as u64 - 1);
            let mip = if level > 0 { 2 * step } else { 0 };
            u64::from(choke[k]) + half * step + mip
        });
        domain(input, r, reach, step)
    });
    let mut alpha = StagePass::new(MATTE, Vec::new())
        .reading(PassInput::StageInput)
        .with(StageInput::Matte(matte.clone()))
        .single();
    let size = match domain {
        Some(d) => {
            // The domain's texel `i` is the input's `i − before`.
            let [a, b, c0, d0, e, f] = sampling.affine;
            let [bx, by] = d.before.map(f64::from);
            sampling.affine = [a, b, c0 - a * bx - b * by, d0, e, f - d0 * bx - e * by];
            alpha = alpha.at(PassSize::Texels(d.size));
            d.size
        }
        None => input,
    };
    alpha.uniforms = alpha_uniforms(&sampling, matte.range);
    let mut passes = vec![alpha];
    passes.extend(filters(m.choke, choke, size, kernels));
    let at = match domain {
        // `1 / 2^k`, exact in `f32`.
        Some(d) => {
            let s = 1.0 / (1u64 << level) as f32;
            [1.0, d.before[0] as f32, d.before[1] as f32, s, s]
        }
        None => [0.0; 5],
    };
    Coverage {
        passes,
        sampled: level > 0,
        at,
    }
}

/// The choke (`radius` texels per axis, at most the picture's `size` less 1) and feather
/// (`kernels`) passes on a single-value picture.
fn filters(
    choke: f64,
    radius: [u32; 2],
    size: Size,
    kernels: Option<[blur::GaussKernel; 2]>,
) -> Vec<StagePass> {
    let mut out = Vec::new();
    let r = |k: usize, len: u32| radius[k].min(len.saturating_sub(1));
    let grow = choke < 0.0;
    out.extend(choke_passes(r(0, size.width), CHOKE_H, grow));
    out.extend(choke_passes(r(1, size.height), CHOKE_V, grow));
    if let Some([x, y]) = kernels {
        out.extend((0..x.level).map(|_| StagePass::box_down().single()));
        for (k, shader) in [(x, blur::H_SHADER), (y, blur::V_SHADER)] {
            if k.taps.len() > 1 {
                out.push(StagePass::new(shader, blur::uniforms(&k)).single());
            }
        }
    }
    out
}

/// A picture's coverage passes from `first` (a single value at the input's size, built for
/// `c`), choked and feathered by `m` as a matte's are (no part domain: the coverage is the
/// picture's own).
pub(crate) fn filtered(first: StagePass, m: Edge, c: &StageContext) -> Coverage {
    let input = level_size(c.processed, c.input_level);
    let texel = f64::from(1u32 << c.input_level.min(31));
    let choke = [0, 1].map(|k| choke_radius(m.choke, c.axis_scale[k] * texel));
    let kernels = axis_kernels(m.feather, c);
    let level = kernels.as_ref().map_or(0, |[x, _]| x.level);
    let mut passes = vec![first];
    passes.extend(filters(m.choke, choke, input, kernels));
    Coverage {
        passes,
        sampled: level > 0,
        at: [0.0; 5],
    }
}

/// The apply pass (module docs, pass 4) reading the alpha `Previous` wrote as `cov` says.
pub(crate) fn apply(invert: bool, sampled: bool, at: [f32; 5], weight_only: bool) -> StagePass {
    let pass = StagePass::new(
        APPLY,
        // The module's one uniform block: three `vec4f`s, the last unused here.
        [flag(invert), flag(sampled), flag(weight_only)]
            .into_iter()
            .chain(at)
            .chain([0.0; 4])
            .collect(),
    )
    .reading(PassInput::StageInput)
    .with(StageInput::Picture(PassInput::Previous));
    // The weight is one value too (the adjustment mix reads `.r`).
    if weight_only { pass.single() } else { pass }
}

/// The stage's passes on an input built for `c` (module docs): alpha, choke, feather, apply;
/// a part picture's (`c.part`) alpha, choke and feather on its `domain::Domain`.
fn passes(
    m: &MaskPlan,
    matte: &Arc<MattePicture>,
    sampling: Sampling,
    c: &StageContext,
    weight_only: bool,
) -> Vec<StagePass> {
    let edge = Edge {
        choke: m.choke,
        feather: m.feather,
    };
    let cov = coverage(edge, matte, sampling, c);
    let mut out = cov.passes;
    out.push(apply(m.invert, cov.sampled, cov.at, weight_only));
    out
}

/// The matte stage of a layer's mask `m`, for a chain built for `c` (the matte sampled through
/// the picture's display rotation and its place in its display box, [`matte_mapping`]; a
/// part's filters on its `domain::Domain`); the provider's issue (`MATTE_MISSING`, …) when
/// it gave no matte.
pub(crate) fn build(
    _: &Layer,
    m: &MaskPlan,
    c: &StageContext,
    res: &Resources,
) -> Result<Stage, LayerIssue> {
    let matte = res.matte()?;
    let input = level_size(c.processed, c.input_level);
    let sampling = Sampling {
        affine: matte_mapping(c.rotation, input, matte.size, c.part),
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

    /// Whole texels of `|choke|`, halves away from 0 (a negative choke grows by as many as a
    /// positive one shrinks); nothing for a zero or non-finite choke.
    #[test]
    fn choke_radius_rounds_to_whole_texels() {
        for sign in [1.0, -1.0] {
            assert_eq!(choke_radius(sign * 1.0, 1.0), 1);
            assert_eq!(choke_radius(sign * 1.0, 0.5), 2);
            assert_eq!(choke_radius(sign * 3.0, 2.0), 2);
            assert_eq!(choke_radius(sign * 0.4, 1.0), 0);
            assert_eq!(choke_radius(sign * 1.0, 0.0), 0);
        }
        for bad in [0.0, -0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(choke_radius(bad, 1.0), 0, "{bad}");
        }
    }

    /// One axis's choke passes run on `v` as the shaders do: each texel the min (the max for
    /// a growing choke) over `n` taps either side `stride` apart (and itself), reads clamped to
    /// the edge.
    fn run(passes: &[StagePass], v: &[u8]) -> Vec<u8> {
        let last = v.len() as i64 - 1;
        let mut cur = v.to_vec();
        for p in passes {
            let t = choke_pass_taps(&p.uniforms);
            let pick = |a: u8, b: u8| if t.grow { a.max(b) } else { a.min(b) };
            cur = (0..=last)
                .map(|x| {
                    let mut m = cur[x as usize];
                    for i in 1..=i64::from(t.taps) {
                        let d = i * i64::from(t.stride);
                        m = pick(m, cur[(x - d).clamp(0, last) as usize]);
                        m = pick(m, cur[(x + d).clamp(0, last) as usize]);
                    }
                    m
                })
                .collect();
        }
        cur
    }

    /// The choke of radius `r` is exactly the min over `[x − r, x + r]` within the picture
    /// (the brute-force min), a growing one the max, whatever `r` and the length (up to 16383,
    /// the largest axis), in at most 4 passes for every `r < 40,000`, each of at most 64 taps
    /// a side; both directions have the same passes but for the direction.
    #[test]
    fn choke_passes_are_bounded_and_exact() {
        let mut seed = 0x9e37_79b9_u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % 251) as u8
        };
        // The min over `[x − r, x + r]` within `v`, by a sliding window (a monotone deque of
        // indices, values increasing), so long axes stay quick.
        let brute = |v: &[u8], r: u32| -> Vec<u8> {
            let (len, r) = (v.len(), r as usize);
            let mut q = std::collections::VecDeque::new();
            let mut out = Vec::with_capacity(len);
            let mut next = 0;
            for x in 0..len {
                while next < len && next <= x + r {
                    while q.back().is_some_and(|&b: &usize| v[b] >= v[next]) {
                        q.pop_back();
                    }
                    q.push_back(next);
                    next += 1;
                }
                while q.front().is_some_and(|&f| f + r < x) {
                    q.pop_front();
                }
                out.push(v[*q.front().unwrap()]);
            }
            out
        };
        let cases = [1usize, 2, 7, 130, 1000, 3001]
            .into_iter()
            .map(|len| (len, (0..=300).chain([511, 999, 1000, 2999, 3000]).collect()))
            .chain([(17_000, vec![3000, 8320, 8448, 8449, 12000, 16383])]);
        for (len, radii) in cases {
            let v: Vec<u8> = (0..len).map(|_| next()).collect();
            // The max is the min of the values turned over.
            let flip = |v: &[u8]| v.iter().map(|x| 255 - x).collect::<Vec<u8>>();
            for r in radii {
                let passes: Vec<StagePass> = choke_passes(r, CHOKE_H, false).collect();
                assert_eq!(run(&passes, &v), brute(&v, r), "len {len} r {r}");
                let grow: Vec<StagePass> = choke_passes(r, CHOKE_H, true).collect();
                assert_eq!(
                    run(&grow, &v),
                    flip(&brute(&flip(&v), r)),
                    "len {len} r −{r}"
                );
            }
        }
        for r in (1..40_000)
            .step_by(7)
            .chain([8385, 8448, 8449, 16383, 39_999])
        {
            let passes: Vec<StagePass> = choke_passes(r, CHOKE_H, false).collect();
            assert!(passes.len() <= 4, "r {r}: {} passes", passes.len());
            assert!(
                passes
                    .iter()
                    .all(|p| choke_pass_taps(&p.uniforms).taps <= 64)
            );
            let grow: Vec<StagePass> = choke_passes(r, CHOKE_H, true).collect();
            assert_eq!(grow.len(), passes.len(), "r {r}");
            for (g, p) in grow.iter().zip(&passes) {
                let (g, p) = (choke_pass_taps(&g.uniforms), choke_pass_taps(&p.uniforms));
                assert_eq!(
                    (g.taps, g.stride, g.grow, p.grow),
                    (p.taps, p.stride, true, false)
                );
            }
        }
        assert_eq!(choke_passes(8385, CHOKE_H, true).count(), 4);
        assert_eq!(choke_passes(0, CHOKE_H, false).count(), 0);
        assert_eq!(choke_passes(0, CHOKE_H, true).count(), 0);
    }
}
