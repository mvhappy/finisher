//! `blur` (6D Decision 8, Task 11): a separable Gaussian, `σ = radius / 3` timeline pixels
//! converted per axis to processed pixels, two passes on premultiplied values. Not yet: the
//! stage answers `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_core::eval::EffectPlan;

use super::{Resources, Stage, StageContext};
use crate::picture::not_yet;
use crate::source::LayerIssue;

/// A Gaussian's taps (centre first, normalised to sum 1) and the downsampled level it runs at.
#[derive(Debug, Clone, PartialEq)]
pub struct GaussKernel {
    pub taps: Vec<f32>,
    pub level: u32,
}

pub(crate) fn build(_: &EffectPlan, _: &StageContext, _: &Resources) -> Result<Stage, LayerIssue> {
    Err(not_yet())
}
