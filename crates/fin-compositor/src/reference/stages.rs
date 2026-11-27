//! A layer's stage chain on the reference's premultiplied `f32` picture (6D Decision 5): every
//! pass in order through the same walk the GPU takes ([`execute`]), from the same
//! [`StagePass`](crate::stages::StagePass) (its picture, inputs, size and uniforms). A box-down
//! pass is the mip chain's box; each kind's pass arithmetic lives in its own module.

use std::collections::BTreeMap;

use super::mipchain::Image;
use super::{blur, colour_adjust, lut, mask, matte};
use crate::matte_track::MatteKey;
use crate::stages::pass::{Step, execute};
use crate::stages::{PassOp, StageChain, StageKind};
use fin_media::Size;

/// The reference's view of one pass.
pub(crate) type Pass<'a> = Step<'a, Image>;

/// The frame's track matte composites (arch D47), premultiplied `f32` at their instance's
/// accumulation size.
pub(crate) type Composites = BTreeMap<MatteKey, Image>;

/// `img` (the processed level `ℓ`) through every pass of `chain` (a mask list reading the
/// frame's composites `mattes`); the processed picture and its level below `ℓ`.
pub(crate) fn apply(chain: &StageChain, img: Image, mattes: &Composites) -> (Image, u32) {
    let size_of = |i: &Image| Size::new(i.width as u32, i.height as u32);
    execute(
        &chain.stages,
        img,
        chain.context.processed,
        size_of,
        |step| {
            let out = match (step.pass.op, step.stage.kind) {
                (PassOp::BoxDown, _) => step.src.half(),
                #[cfg(feature = "testing")]
                (PassOp::Shader(_), StageKind::Testing) => super::testing::pass(&step),
                (PassOp::Shader(_), StageKind::ColourAdjust) => colour_adjust::pass(&step),
                (PassOp::Shader(_), StageKind::Lut) => lut::pass(&step),
                (PassOp::Shader(_), StageKind::Blur) => blur::pass(&step),
                (PassOp::Shader(_), StageKind::Matte) => matte::pass(&step),
                (PassOp::Shader(s), StageKind::MaskList) if s.module == "stage mask" => {
                    mask::pass(&step, mattes)
                }
                (PassOp::Shader(_), StageKind::MaskList) => matte::pass(&step),
            };
            debug_assert_eq!(
                (out.width, out.height),
                (step.size.width as usize, step.size.height as usize),
                "a pass writes the size it is given"
            );
            out
        },
    )
}
