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
