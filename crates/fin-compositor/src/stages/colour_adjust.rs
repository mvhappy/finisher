//! `colorAdjust` (6D Decision 6, Task 9): exposure, temperature and tint, saturation in linear
//! light, contrast in encoded space, on straight colour; uniforms from its `ParamSpec`s (pl
//! §10.4's ABI). Not yet: the stage answers `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_core::eval::EffectPlan;

use super::{Resources, Stage, StageContext};
use crate::picture::not_yet;
use crate::source::LayerIssue;

/// The resolved `colorAdjust` values (4C's ranges: exposure −4…4 EV, contrast −1…1, saturation
/// 0…2, temperature −1…1, tint −1…1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColourAdjust {
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub tint: f32,
}

pub(crate) fn build(_: &EffectPlan, _: &StageContext, _: &Resources) -> Result<Stage, LayerIssue> {
    Err(not_yet())
}
