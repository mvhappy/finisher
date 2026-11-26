//! The `eval` group's answers (arch D54 outputs, #325 Task 4c): the plan the server evaluated
//! on the timeline `fin` resolved (the plan names it, #571 item 25): `fin_core`'s `FramePlan`
//! and `AudioPlan` as the server sends them: fin-core's model types, behind the output
//! conventions' stored boundary (#740; their names are the renderer's and never change for an
//! output's sake).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `fin eval frame`: the frame plan at `--at`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvalFrameOutput {
    /// `fin_core`'s `FramePlan`, which names its timeline.
    #[schemars(extend("x-stored" = true))]
    pub plan: fin_core::eval::FramePlan,
}

/// `fin eval audio`: the audio plan over `--range`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvalAudioOutput {
    /// `fin_core`'s `AudioPlan`, which names its timeline.
    #[schemars(extend("x-stored" = true))]
    pub plan: fin_core::eval::AudioPlan,
}
