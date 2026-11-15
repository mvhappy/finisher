//! `lut` (6D Decision 7, spec §10.1): a `.cube` 3D table applied to straight display-encoded
//! colour, mixed with the input by `intensity`, alpha kept.
//!
//! **One definition, two compositors.** Per channel `k`, with `n` the table's size:
//! `c = a > 0 ? p / a : 0` (straight colour, explicit branch), `t = clamp((c − min_k) ·
//! scale_k, 0, n − 1)` with `scale_k = (n − 1) / (max_k − min_k)` (in `f32`, here), the cell
//! `i = min(⌊t⌋, n − 2)` and the fraction `f = t − i`. The value is trilinear over the cell's 8
//! corners, read by explicit `textureLoad` on the GPU (no hardware filtering, whose weight
//! precision varies between GPUs), in a fixed order: along red, then green, then blue, each
//! step `a + (b − a)·f`. Then `o = c + (v − c)·intensity` and the texel is `(o·a, a)`.
//! `lut.wgsl` and `reference/lut.rs` do exactly that from this stage's uniforms.
//!
//! **Uniforms** (two `vec4f`): `[min_r, min_g, min_b, intensity]`, `[scale_r, scale_g,
//! scale_b, n − 1]`. **Inputs:** binding 2, the table ([`StageInput::Lut3d`], `rgba16float`,
//! `f16`-rounded so both read the same values).
//!
//! A `lut` with no `asset` param, or whose table the provider could not give, is left out
//! (`LUT_INVALID {reason: missing|…}`); the layer is drawn without it.

use fin_core::eval::{EffectPlan, PlanValue};

use super::pass::{StageInput, StagePass};
use super::{Resources, Stage, StageContext, StageKind, StageShader};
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

pub(crate) const SHADER: StageShader = StageShader {
    module: "stage lut",
    source: include_str!("../shaders/lut.wgsl"),
    entry: "fs_lut",
};

/// The stage's uniforms for `lut` at `intensity` (clamped to 0…1).
fn uniforms(lut: &Lut3d, intensity: f32) -> Vec<f32> {
    let top = (lut.size - 1) as f32;
    let [lo, hi] = lut.domain;
    let scale = |c: usize| top / (hi[c] - lo[c]);
    vec![
        lo[0],
        lo[1],
        lo[2],
        intensity.clamp(0.0, 1.0),
        scale(0),
        scale(1),
        scale(2),
        top,
    ]
}

pub(crate) fn build(
    e: &EffectPlan,
    _: &StageContext,
    res: &Resources,
) -> Result<Stage, LayerIssue> {
    let Some(PlanValue::Asset { asset }) = e.params.get("asset") else {
        return Err(LayerIssue {
            code: "LUT_INVALID".into(),
            details: serde_json::json!({ "reason": "missing" }),
        });
    };
    let lut = res.lut(asset)?;
    let intensity = match e.params.get("intensity") {
        Some(PlanValue::Number(v)) if v.is_finite() => *v as f32,
        _ => 1.0,
    };
    let u = uniforms(&lut, intensity);
    Ok(Stage {
        kind: StageKind::Lut,
        passes: vec![StagePass::new(SHADER, u).with(StageInput::Lut3d(lut))],
    })
}
