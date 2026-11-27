//! The details of the agent feature's sandbox codes (#323 Task 4b): a profile that cannot be
//! applied, or runs unconfined.
//!
//! Each profile's status warning is `{profile, os, …}` (`sandbox/status.ts` `profileWarning`);
//! `server.status` adds the job host's spawner to the worker profile's (`sandbox`,
//! `server-admin.ts` `sandboxWarning`) and the count of enabled code plugins to the plugin
//! profile's (`enabled`, `pluginWarnings`). A job's start the sandbox refused ends the job, so
//! `SANDBOX_UNAVAILABLE` declares the job relays' `job`, `asset` and `fix`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Details;

/// `SANDBOX_UNAVAILABLE`: the `profile`'s sandbox cannot be applied on this `os`, which lacks
/// `need` (a CLI session's, with its `harness` and `sessionId`; a process that could not start,
/// the `program`; a warm worker's grant, the `step`); the job host's spawner refused a helper
/// (fin-node's `host_error`, relayed unchanged by `jobs/helpers.ts`: `reason`, `error`); the Windows no-network filter could not be changed (the console's `exit`, `status` or
/// `installed`, and `stderr`); a warning's relays (`enabled`, `sandbox`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SandboxUnavailable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for SandboxUnavailable {
    const CODE: &'static str = "SANDBOX_UNAVAILABLE";
}

/// `SANDBOX_DISABLED`: a warning; the `profile` runs unconfined on this `os` (`reason`:
/// `landlockDisabled`, `profileNotReady`, `spawnerUnconfined`); the worker profile's names the
/// job host's spawner (`sandbox`); a CLI session whose home cannot be granted (`reason:
/// cliHomeNotGranted`, `cliHome: notGranted`, the owner `question` it waits on;
/// `agent/sandbox.ts` `cliHomeWarning`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SandboxDisabled {
    pub profile: String,
    pub os: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_home: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
}

impl Details for SandboxDisabled {
    const CODE: &'static str = "SANDBOX_DISABLED";
}

/// `PLUGINS_UNCONFINED`: a warning; the `plugin` profile runs unconfined on this `os` (`reason`,
/// as `SANDBOX_DISABLED`'s), with the count of `enabled` code plugins in `server.status`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginsUnconfined {
    pub profile: String,
    pub os: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<u64>,
}

impl Details for PluginsUnconfined {
    const CODE: &'static str = "PLUGINS_UNCONFINED";
}
