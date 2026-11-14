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
//!   channel (alpha included), `w` = [`weight`] = `opacity × curve(progress)` for an incoming
//!   transition under either kind, `opacity × curve(1 − progress)` for an outgoing one
//!   (`1 − p` linear, `√(1 − p)` equal power).
//! - **Transform and crop** are the defaults (eval resets them), so the layer covers the frame.
//! - **Identity:** no effects, effects that are pass-throughs, or a weight of 0 give no
//!   [`Adjustment`]: the walk draws nothing, bit-exact.
//! - **The mask** (Task 16) weights the mix in frame space: the matte is contain-fitted to the
//!   frame and multiplies `w` per pixel. Until it lands the layer adjusts unmasked and its mask
//!   is reported on the drawn layer (`LAYER_UNAVAILABLE {reason: notYet}`).

use fin_core::Resolution;
use fin_core::eval::{Layer, Role};
use fin_media::Size;

use crate::accum::mix_encoded;
use crate::picture::not_yet;
use crate::placement::weight as curve_weight;
use crate::stages::{ChainIssue, Part, Resources, StageChain, StageContext};

#[cfg(not(target_os = "wasi"))]
pub(crate) mod gpu;

/// An adjustment layer as a compositor runs it: its effect chain on the accumulation and the
/// mix weight.
#[derive(Debug, Clone, PartialEq)]
pub struct Adjustment {
    pub chain: StageChain,
    pub weight: f32,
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
    }
}

/// The mix weight of `l`: its opacity (clamped to 0…1) times an incoming transition's
/// `curve(p)`, or an outgoing one's mirror `curve(1 − p)` (`1 − p` linear, `√(1 − p)` equal
/// power), so a transition out of an adjustment layer fades its look out instead of dropping
/// it when the window ends.
pub fn weight(l: &Layer) -> f32 {
    let opacity = l.opacity.clamp(0.0, 1.0) as f32;
    match &l.transition {
        None => opacity,
        Some(t) => {
            let p = match t.role {
                Role::In => t.progress,
                Role::Out => 1.0 - t.progress.clamp(0.0, 1.0),
            };
            opacity * curve_weight(t.curve, p)
        }
    }
}

/// The adjusted texel mixed with the one below by `w`, premultiplied and display-encoded
/// (`adjust.wgsl`'s `fs_adjust` is its GPU twin).
pub fn mix(below: [f32; 4], adjusted: [f32; 4], w: f32) -> [f32; 4] {
    mix_encoded(below, adjusted, w)
}

/// The adjustment of `l` on an accumulation of `frame` at `target` pixels (`None` when it
/// changes nothing), and the parts of it left out (effects whose stage has not landed or
/// failed; the mask until Task 16).
pub fn build(
    l: &Layer,
    frame: Resolution,
    target: Size,
    res: &Resources,
) -> (Option<Adjustment>, Vec<ChainIssue>) {
    let (chain, mut issues) = StageChain::effects(l, context(frame, target), res);
    if let Some(m) = &l.mask {
        issues.push(ChainIssue {
            part: Part::Mask {
                matte: m.matte.clone(),
            },
            issue: not_yet(),
        });
    }
    let weight = weight(l);
    let changes = chain.stages.iter().any(|s| !s.passes.is_empty());
    let adjustment = (changes && weight > 0.0).then_some(Adjustment { chain, weight });
    (adjustment, issues)
}
