//! The details of the agent feature's approval, rule and hook codes (#323 Task 4b): a durable
//! card a request waits on (`chain/fixes.ts` `approvalPending`), its answer, the command rules and
//! the hooks that refuse a call (`hooks/engine.ts`, `hooks/plugin-closed.ts`).
//!
//! A tool result carries the error as `{code, message, details, fix?}` (`builtin/approval-wait.ts`
//! `shape`), unchanged.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Details;

/// `APPROVAL_PENDING`: a person was asked on the durable card `approval` (`reused`: an identical
/// open card answered), for `command` through the RPC `tag`, until `expiresAt` (ms).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApprovalPending {
    pub tag: String,
    pub approval: String,
    pub command: String,
    pub expires_at: u64,
    pub reused: bool,
}

impl Details for ApprovalPending {
    const CODE: &'static str = "APPROVAL_PENDING";
}

/// `APPROVAL_DENIED`: a person denied the card `approval`, or it expired (`decision`); `by`, the
/// person who answered, when the card names one.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApprovalDenied {
    pub approval: String,
    pub decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

impl Details for ApprovalDenied {
    const CODE: &'static str = "APPROVAL_DENIED";
}

/// `RULE_DENIED`: a command rule refuses `command` (`rule`, its `layer` and `source`; `matchedAs`,
/// the old or sibling name it matched through); a workspace tool's call in the provider requests'
/// words (`builtin/workspace-rules.ts`: `reason`, and `rule` and `layer` when a rule decided).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RuleDenied {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_as: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for RuleDenied {
    const CODE: &'static str = "RULE_DENIED";
}

/// `HOOK_BLOCKED`: the `event` hook `hook` (its `layer`) blocked the call, with its `reason`
/// (`late`: a trusted project's hooks were not read in time); a blocking hook that failed closed
/// names its `failure` (and `timeoutS`); a plugin's handler names the `plugin`, its `handler`, or
/// the plugin's `pluginState` when the plugin cannot run, and `projectId` when that is one
/// project's crash loop; `disabledBy` when a host-made disable holds the guard (`advisory`: a
/// signed advisory revoked it, 8I Task 9).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HookBlocked {
    pub hook: String,
    pub reason: String,
    pub event: String,
    pub layer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<f64>,
    /// The project whose crash loop blocks the plugin's handler (8J Task 1); absent for a
    /// server-wide one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_by: Option<String>,
}

impl Details for HookBlocked {
    const CODE: &'static str = "HOOK_BLOCKED";
}

/// `HOOK_TIMEOUT`: a session's notice (`hooks/engine.ts` `HookNotice`), never an error: the
/// `event` hook `hook` (its `layer`) ran past its `timeoutS`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HookTimeout {
    pub hook: String,
    pub event: String,
    pub layer: String,
    pub timeout_s: f64,
}

impl Details for HookTimeout {
    const CODE: &'static str = "HOOK_TIMEOUT";
}

/// `PROJECT_HOOKS_UNTRUSTED`: a warning; the project's hooks file does not apply (`status`:
/// `untrusted`, `changed`, or `trusted` with a `reason` such as `late`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectHooksUntrusted {
    pub project_id: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for ProjectHooksUntrusted {
    const CODE: &'static str = "PROJECT_HOOKS_UNTRUSTED";
}

/// `APPROVAL_NOT_FOUND`: no approval `id` the caller may see.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApprovalNotFound {
    pub id: String,
}

impl Details for ApprovalNotFound {
    const CODE: &'static str = "APPROVAL_NOT_FOUND";
}

/// `APPROVAL_EXPIRED`: the approval `id` was answered after its `expiresAt`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApprovalExpired {
    pub id: String,
}

impl Details for ApprovalExpired {
    const CODE: &'static str = "APPROVAL_EXPIRED";
}

/// `APPROVAL_LIMIT`: `open` approvals wait in the `scope` (`session` or `server`), its `limit`;
/// or the session runs `waits` approval waits already.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApprovalLimit {
    pub limit: u64,
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits: Option<u64>,
}

impl Details for ApprovalLimit {
    const CODE: &'static str = "APPROVAL_LIMIT";
}
