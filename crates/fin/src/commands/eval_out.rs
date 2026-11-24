//! The `eval` group's answers (arch D54 outputs, #325 Task 4c): the timeline `fin` resolved
//! and the plan the server evaluated on it. The plans are `fin_core`'s `FramePlan` and
//! `AudioPlan` as the server sends them; those types take unknown keys, so they are `Value`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `fin eval frame`: the frame plan at `--at`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvalFrameOutput {
    pub timeline: String,
    /// `fin_core`'s `FramePlan`.
    pub plan: Value,
}

/// `fin eval audio`: the audio plan over `--range`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvalAudioOutput {
    pub timeline: String,
    /// `fin_core`'s `AudioPlan`.
    pub plan: Value,
}
