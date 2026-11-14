//! A layer's stage chain on the reference's premultiplied `f32` picture (6D Decision 5): each
//! stage in order, from the same [`Stage`] (kind and uniforms) the GPU runs. Each kind's
//! arithmetic lives in its own module.

use super::mipchain::Image;
use super::{blur, colour_adjust, lut, matte};
use crate::stages::{StageChain, StageKind};

/// `img` (the processed level) through every stage of `chain`.
pub(crate) fn apply(chain: &StageChain, mut img: Image) -> Image {
    for s in &chain.stages {
        img = match s.kind {
            #[cfg(feature = "testing")]
            StageKind::Identity => img,
            StageKind::ColourAdjust => colour_adjust::apply(s, img),
            StageKind::Lut => lut::apply(s, img),
            StageKind::Blur => blur::apply(s, img),
            StageKind::Matte => matte::apply(s, img),
        };
    }
    img
}
