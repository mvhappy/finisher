//! `lut` (6D Decision 7, Task 10): a `.cube` 3D table applied to straight display-encoded
//! colour, trilinear by explicit loads of the 8 corners, mixed with the input by `intensity`.
//! Not yet: the stage answers `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_core::eval::EffectPlan;

use super::{Resources, Stage, StageContext};
use crate::picture::not_yet;
use crate::source::LayerIssue;

/// A parsed 3D LUT: `size`³ entries, red fastest (`.cube` order), the input domain
/// `[min, max]`, each value rounded through `f16` (the GPU's `rgba16float` table reads the
/// same values).
#[derive(Debug, Clone, PartialEq)]
pub struct Lut3d {
    pub size: u32,
    pub domain: [[f32; 3]; 2],
    pub table: Vec<[f32; 3]>,
}

pub(crate) fn build(_: &EffectPlan, _: &StageContext, _: &Resources) -> Result<Stage, LayerIssue> {
    Err(not_yet())
}
