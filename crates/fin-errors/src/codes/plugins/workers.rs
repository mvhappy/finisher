//! The details of a plugin job's worker codes (#323 Task 4c): `PLUGIN_CRASHED` and
//! `PLUGIN_TIMEOUT` relay the jobs feature's worker details (`jobs/workers.rs`) as the engine
//! made them, with the jobs code they stand for as `cause` (`plugins/host/family.ts`
//! `mapPluginError`, whose `stderrTail` is scrubbed like the plugin's log). They reach plugin
//! callers, who may not see server locations (`plugins/scrub.ts` drops path-like strings), so
//! every free-text field is optional.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Details;

/// `PLUGIN_CRASHED`: a plugin job's `WORKER_CRASHED` (`cause`) without a broken envelope (that
/// one is `PLUGIN_PROTOCOL`), so with none of its `protocol`, `item`, `scope`, `limit` or
/// `bytes`: the exit's facts, `stderrTail`, `resourceFault`, `abandoned`, `killed`, a warm
/// worker's `heldFiles`/`checkFailed`, a test-hooks worker's `foreign`, batch isolation's
/// `isolation`, `crashRuns`, `poisoned` (with an OOM's `used` and `sampled`), and `resourceHealthy`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginCrashed {
    pub cause: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_fault: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abandoned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub killed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreign: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_failed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crash_runs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poisoned: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_healthy: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampled: Option<bool>,
    /// A cold plugin job's item that crashed on every attempt (`plugins/host/cold.ts`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The relays of a job's error (`jobs/workers.rs`): the job's id, a probe's asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for PluginCrashed {
    const CODE: &'static str = "PLUGIN_CRASHED";
}

/// `PLUGIN_TIMEOUT`: a plugin job's `WORKER_HUNG` or `JOB_TIMEOUT` (`cause`: the exit's facts,
/// or a kind hook's `hook` and `timeoutS`); or a command `name` that did not finish within its
/// manifest's `timeoutS` (`plugins/host/command-run.ts` `commandTimeout`, no `cause`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginTimeout {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<String>,
    /// A surface's render (`plugin.ui`, 8K Task 8): the surface's id, with `name` `<plugin>:<surface>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    /// `fin plugin test`'s cancel check (`profiles/judge.rs`): `reason: cancel`, `limitMs`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_ms: Option<u64>,
    /// The relays of a job's error (`jobs/workers.rs`): the job's id, a probe's asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

impl Details for PluginTimeout {
    const CODE: &'static str = "PLUGIN_TIMEOUT";
}
