//! The `server` group's answers (arch D54 outputs).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `fin server reset-id`: whether an id was marked for renewal at the next start, and which
/// (absent when the server data has no id yet: nothing to reset).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResetIdOutput {
    pub reset: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
}
