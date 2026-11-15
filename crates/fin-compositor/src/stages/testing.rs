//! Stages tests use (feature `testing`) to check the stage machinery in both compositors: a
//! no-op, one that reads the stage inputs, and passes of other sizes and pictures. Their kinds
//! are qualified, so they can never name a built-in (pl §10.4 reserves bare kinds).

use fin_core::eval::{EffectPlan, PlanValue};

use super::pass::{PassInput, PassSize, StageInput, StagePass, level_size};
use super::{Resources, Stage, StageContext, StageKind, StageShader};
use crate::source::LayerIssue;

/// The no-op stage: each texel as it is.
pub const IDENTITY: &str = "@finisher/testing:identity";
/// `src × lut[x mod n, y mod n, (x + y) mod n] × m`: the LUT named by the effect's `asset`
/// param (binding 2) and the mask's matte (binding 3), `m` its texel at `(⌊x·mw/w⌋, ⌊y·mh/h⌋)`
/// as `luma / 255` (no range expansion).
pub const INPUTS: &str = "@finisher/testing:inputs";
/// A box-down pass, then the no-op reading it as `Pass(0)`: one level below `ℓ`.
pub const BOXED: &str = "@finisher/testing:boxed";
/// One pass at `Level(1)` taking texel `(⌊x·sw/w⌋, ⌊y·sh/h⌋)` of its input: one level below
/// `ℓ`.
pub const NEAREST: &str = "@finisher/testing:nearest";
/// The chain's original picture (binding 1, `Original`), with the stage's input bound at 2 and
/// not used: back at `ℓ`.
pub const ORIGINAL: &str = "@finisher/testing:original";

pub(super) const IDENTITY_SHADER: StageShader = StageShader {
    module: "stage testing",
    source: include_str!("../shaders/stage_testing.wgsl"),
    entry: "fs_identity",
};

const NEAREST_SHADER: StageShader = StageShader {
    entry: "fs_nearest",
    ..IDENTITY_SHADER
};

const INPUTS_SHADER: StageShader = StageShader {
    module: "stage testing inputs",
    source: include_str!("../shaders/stage_testing_inputs.wgsl"),
    entry: "fs_inputs",
};

const PICK_SHADER: StageShader = StageShader {
    module: "stage testing pick",
    source: include_str!("../shaders/stage_testing_pick.wgsl"),
    entry: "fs_pick",
};

fn stage(passes: Vec<StagePass>) -> Stage {
    Stage {
        kind: StageKind::Testing,
        passes,
    }
}

pub(super) fn identity(
    _: &EffectPlan,
    _: &StageContext,
    _: &Resources,
) -> Result<Stage, LayerIssue> {
    Ok(stage(vec![StagePass::new(IDENTITY_SHADER, Vec::new())]))
}

pub(super) fn inputs(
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
    let matte = res.matte()?;
    Ok(stage(vec![
        StagePass::new(INPUTS_SHADER, Vec::new())
            .with(StageInput::Lut3d(lut))
            .with(StageInput::Matte(matte)),
    ]))
}

pub(super) fn boxed(_: &EffectPlan, _: &StageContext, _: &Resources) -> Result<Stage, LayerIssue> {
    Ok(stage(vec![
        StagePass::box_down(),
        StagePass::new(IDENTITY_SHADER, Vec::new()).reading(PassInput::Pass(0)),
    ]))
}

pub(super) fn nearest(
    _: &EffectPlan,
    c: &StageContext,
    _: &Resources,
) -> Result<Stage, LayerIssue> {
    let t = level_size(c.processed, 1);
    let uniforms = vec![t.width as f32, t.height as f32, 0.0, 0.0];
    Ok(stage(vec![
        StagePass::new(NEAREST_SHADER, uniforms).at(PassSize::Level(1)),
    ]))
}

pub(super) fn original(
    _: &EffectPlan,
    _: &StageContext,
    _: &Resources,
) -> Result<Stage, LayerIssue> {
    Ok(stage(vec![
        StagePass::new(PICK_SHADER, Vec::new())
            .reading(PassInput::Original)
            .with(StageInput::Picture(PassInput::StageInput)),
    ]))
}
