//! `lut` (6D Decision 7, Task 10): a `.cube` 3D table applied to straight display-encoded
//! colour, trilinear by explicit loads of the 8 corners, mixed with the input by `intensity`.
//! Not yet: the stage answers `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_core::eval::{EffectPlan, Layer, PlanValue};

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

/// The `lut` assets `l`'s effects name, in plan order (the provider is asked for each before
/// the layer's picture).
pub(crate) fn assets(l: &Layer) -> Vec<String> {
    l.effects
        .iter()
        .filter(|e| e.kind == "lut")
        .filter_map(|e| match e.params.get("asset") {
            Some(PlanValue::Asset { asset }) => Some(asset.clone()),
            _ => None,
        })
        .collect()
}

pub(crate) fn build(_: &EffectPlan, _: &StageContext, _: &Resources) -> Result<Stage, LayerIssue> {
    Err(not_yet())
}
