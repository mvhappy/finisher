//! A plugin's crash loops in one project or one library (8J Task 1), as `plugin.list` and
//! `plugin.info` carry them on an installed row ([`super::InstalledRow`]`::problems`).

use crate::registry_output::UnixMs;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A crash loop in one project or one library (`CrashLoopProblemSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CrashLoopProblem {
    pub code: CrashLoopCode,
    pub project_id: Option<String>,
    pub library_id: Option<String>,
    pub started_at: UnixMs,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub enum CrashLoopCode {
    #[serde(rename = "PLUGIN_CRASH_LOOP")]
    PluginCrashLoop,
}
