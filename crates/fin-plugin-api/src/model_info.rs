//! The model manager's view of a model (plan 8C Decision 10, Task 13): its state, the events
//! `models.watch` streams and the rows `models.list` answers. Generated into TypeScript
//! (`@finisher/core-types`), never hand-written.

use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a model stands: being downloaded, being hashed, usable, or failed (its files deleted,
/// fetched again by the next trigger).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ModelState {
    Fetching,
    Verifying,
    Ready,
    Failed,
}

/// One `models.watch` event (and fin-node's `ModelStore` status): a model's state and progress.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelEvent {
    pub sha256: String,
    pub id: String,
    pub state: ModelState,
    /// Bytes downloaded so far (`bytes` once downloaded).
    pub received: u64,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CoreError>,
    /// `ready`, from fin-node only: the files' recorded identities as JSON text, kept unparsed
    /// (its integers can exceed 2^53). Never sent to clients.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<String>,
}

/// One `models.list` row: a model an enabled plugin's manifest names, with what people are
/// shown before and after it downloads (size, licence, attribution).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelInfo {
    pub id: String,
    pub sha256: String,
    pub bytes: u64,
    /// The model's SPDX licence id.
    pub licence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    /// The enabled plugins whose manifests name it.
    pub plugins: Vec<String>,
    /// The content languages it serves, as its manifest lists them (plan 8C Task 29); absent:
    /// every language its analyzers cover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// A person chose it on this server for one of its plugins (`models.choose`, Task 29): only
    /// chosen models are fetched and analyses run on them alone.
    #[serde(default)]
    pub chosen: bool,
    /// The plugins it is chosen for (a choice is per plugin and model), sorted.
    #[serde(default)]
    pub chosen_by: Vec<String>,
    /// The bytes a download stopped by an unchoice kept for resume (8C Task 29); absent when
    /// none. `models.rm` deletes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial_bytes: Option<u64>,
    /// Absent: never fetched on this server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ModelState>,
    pub received: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CoreError>,
    /// When a job last used it (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
}

/// A `models.watch` event for a choice made or taken back (`models.choose`, plan 8C Task 29),
/// from any client: the model, the plugin it was chosen for, and whether it is chosen now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelChoiceEvent {
    pub sha256: String,
    pub id: String,
    pub plugin: String,
    pub chosen: bool,
}
