//! The `eval` group's answers (arch D54 outputs, #325 Task 4c): the plan the server evaluated
//! on the timeline `fin` resolved (the plan names it, #571 item 25). The plans are `fin_core`'s `FramePlan` and
//! `AudioPlan` as the server sends them; those types take unknown keys, so they are `Value`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `fin eval frame`: the frame plan at `--at`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvalFrameOutput {
    /// `fin_core`'s `FramePlan`, which names its timeline.
    pub plan: crate::registry_output::Object,
}

/// `fin eval audio`: the audio plan over `--range`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvalAudioOutput {
    /// `fin_core`'s `AudioPlan`, which names its timeline.
    pub plan: crate::registry_output::Object,
}
