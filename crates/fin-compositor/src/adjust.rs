//! Adjustment layers (spec §5.1 step 7, 6D Decision 10): the one definition both compositors
//! take an adjustment layer from.
//!
//! - **What is adjusted:** a copy of the accumulation below the layer, in its own pixels (the
//!   frame's output pixels; inside a nested group, the group target's, so an adjustment layer
//!   adjusts only the group's layers below it). Layers above it are drawn afterwards, untouched.
//! - **The chain:** the layer's effects in plan order ([`StageChain::effects`]), built for
//!   [`context`]: level 0 at the target's size, `axis_scale` = timeline pixels per target pixel
//!   on each axis, so lengths (`blur.radius`) are timeline pixels scaled by `out / timeline`.
//!   A chain that ends below the target's size (a large blur's box mip) is sampled back
//!   bilinearly at each pixel centre; otherwise each pixel reads its own texel.
//! - **The mix:** [`mix`]: `below + w·(adjusted − below)` per premultiplied, display-encoded
//!   channel (alpha included), `w` = [`weight`], the layer's opacity.
//! - **In a transition** it is a side like a clip (owner decision 2026-11-15,
//!   [`crate::transition`]): its composite `B′ = below + opacity·(E(below) − below)` is mixed
//!   with the other side's composite over the same `below` by the transition's weights, in the
//!   transition's space. The effect runs on `below` only, never on the other side, so a clip
//!   going out under an incoming adjustment layer fades over the whole window.
//! - **Transform and crop** are the defaults (eval resets them), so the layer covers the frame.
//! - **Identity:** no effects, effects that are pass-throughs, or a weight of 0 give no
//!   [`Adjustment`]: the walk draws nothing, bit-exact.
//! - **The mask** (Task 16) weights the mix in frame space: the matte is contain-fitted to the
//!   frame (0 outside its box), choked, feathered and inverted as a layer's is
//!   ([`crate::stages::matte`], in the target's pixels with lengths × `out / timeline`), and
//!   multiplies `w` per pixel: `below + w·m·(adjusted − below)`. A matte the provider cannot
//!   give leaves the layer unmasked, reported on the drawn layer (`MATTE_MISSING`). A mask
//!   list (arch D47) weights it by its fold instead ([`mask_combine`]), in frame space: a
//!   shape's box is the frame, a track matte's composite is read at the pixel itself.

use fin_core::Resolution;
use fin_core::eval::Layer;
use fin_media::{Rotation, Size};

use crate::accum::mix_encoded;
use crate::stages::{ChainIssue, Part, Resources, StageChain, StageContext, mask_combine, matte};

#[cfg(not(target_os = "wasi"))]
pub(crate) mod gpu;

/// An adjustment layer as a compositor runs it: its effect chain on the accumulation and the
/// mix weight.
#[derive(Debug, Clone, PartialEq)]
pub struct Adjustment {
    pub chain: StageChain,
    pub weight: f32,
    /// The mask's weight chain: one matte stage over the accumulation writing `m` per pixel
    /// at the target's size (`None` without a mask, or when its matte is missing).
    pub mask: Option<StageChain>,
}

/// Timeline pixels per target pixel on each axis, for a frame of `frame` accumulated at
/// `target` pixels.
pub fn axis_scale(frame: Resolution, target: Size) -> [f64; 2] {
    [
        f64::from(frame.width.max(1)) / f64::from(target.width.max(1)),
        f64::from(frame.height.max(1)) / f64::from(target.height.max(1)),
    ]
}

/// What an adjustment layer's effects are built for: the accumulation at level 0, its size,
/// [`axis_scale`].
pub fn context(frame: Resolution, target: Size) -> StageContext {
    StageContext {
        level: 0,
        processed: target,
        axis_scale: axis_scale(frame, target),
        input_level: 0,
        rotation: Rotation::R0,
        part: None,
        frame: None,
    }
}

/// The mix weight of `l`: its opacity, clamped to 0…1. A transition does not change it: the
/// walk mixes the layer's whole composite with the other side's ([`crate::transition`]).
pub fn weight(l: &Layer) -> f32 {
    l.opacity.clamp(0.0, 1.0) as f32
}

/// The adjusted texel mixed with the one below by `w`, premultiplied and display-encoded
/// (`adjust.wgsl`'s `fs_adjust` is its GPU twin; masked, `w` is the weight times the mask's
/// `m`, `fs_adjust_masked`).
pub fn mix(below: [f32; 4], adjusted: [f32; 4], w: f32) -> [f32; 4] {
    mix_encoded(below, adjusted, w)
}

/// The adjustment of `l` on an accumulation of `frame` at `target` pixels (`None` when it
/// changes nothing), and the parts of it left out (effects whose stage has not landed or
/// failed; a mask whose matte the provider could not give).
pub fn build(
    l: &Layer,
    frame: Resolution,
    target: Size,
    res: &Resources,
) -> (Option<Adjustment>, Vec<ChainIssue>) {
    let (chain, mut issues) = StageChain::effects(l, context(frame, target), res);
    let list = mask_combine::list(l, &mut issues);
    let folded = list.map(|list| mask_combine::frame_weight(l, list, frame, target, res));
    let mask = if let Some((m, more)) = folded {
        issues.extend(more);
        m
    } else {
        l.mask.as_ref().and_then(|m| {
            matte::frame_weight(m, frame, target, res)
                .map_err(|issue| {
                    issues.push(ChainIssue {
                        part: Part::Mask {
                            matte: m.matte.clone(),
                        },
                        issue,
                    });
                })
                .ok()
        })
    };
    let weight = weight(l);
    let changes = chain.stages.iter().any(|s| !s.passes.is_empty());
    let adjustment = (changes && weight > 0.0).then_some(Adjustment {
        chain,
        weight,
        mask,
    });
    (adjustment, issues)
}
