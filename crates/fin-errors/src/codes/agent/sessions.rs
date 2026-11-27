//! The details of the agent feature's session codes (#323 Task 4b): a session's state, its
//! children, the role, mode and model it starts with, its budgets and workspace.
//!
//! A provider's failed turn reaches the runtime engine as the adapter built it (`turnFailed`,
//! `runtime-engine.ts`) and is journalled unchanged (`errorShape`), so a code an adapter maps a
//! turn's end to declares the adapter's turn facts: Claude Code's (`claude/map.ts`
//! `resultError`: `harness`, `subtype`, `status`, `terminalReason`) and Codex's (`codex/map.ts`
//! `turnError`: `harness`, `codexErrorInfo`, `status`); the built-in agent's transport adds the
//! model server's `status` and `providerCode` (`builtin/transport.ts` `classify`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// `SESSION_NOT_FOUND`: no agent session `sessionId` the caller may see; a credential that is no
/// session's sends `{}`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SessionNotFound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

impl Details for SessionNotFound {
    const CODE: &'static str = "SESSION_NOT_FOUND";
}

/// `HARNESS_UNKNOWN`: no adapter for `harness` on this server.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HarnessUnknown {
    pub harness: String,
}

impl Details for HarnessUnknown {
    const CODE: &'static str = "HARNESS_UNKNOWN";
}

/// `BRANCH_IN_USE`: `branch` has the live writer session `sessionId`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BranchInUse {
    pub branch: String,
    pub session_id: String,
}

impl Details for BranchInUse {
    const CODE: &'static str = "BRANCH_IN_USE";
}

/// `SESSION_BUSY`: the session's `status` takes no run now; a provider `instance` with a turn
/// running (`reason: runEnded`, a steer that came too late); a rollback with live `children`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SessionBusy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<String>>,
}

impl Details for SessionBusy {
    const CODE: &'static str = "SESSION_BUSY";
}

/// `SESSION_ENDED`: the session (`sessionId`, or the parent's) ended or is ending (`status`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SessionEnded {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

impl Details for SessionEnded {
    const CODE: &'static str = "SESSION_ENDED";
}

/// `SESSION_INTERRUPTED`: the session (`status`) or its run (`runId`) is interrupted, a provider
/// `instance` is closed, a tool or model call was stopped (`{}`, or `reason: noRun`); a Claude Code
/// turn that ended while Finisher interrupted it carries the adapter's turn facts, the API's error
/// status as `httpStatus` (`status` is the session's here).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SessionInterrupted {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_reason: Option<String>,
}

impl Details for SessionInterrupted {
    const CODE: &'static str = "SESSION_INTERRUPTED";
}

/// `DEPTH_EXCEEDED`: a spawn past a limit (`kind`: `depth`, `live`, `children`), its `max`, and
/// the count that reached it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DepthExceeded {
    pub kind: String,
    pub max: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

impl Details for DepthExceeded {
    const CODE: &'static str = "DEPTH_EXCEEDED";
}

/// `ROLE_UNKNOWN`: no `role` of that name, or one the `parentRole` may not spawn; `roles`, the
/// ones that may be named.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RoleUnknown {
    pub role: String,
    pub roles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_role: Option<String>,
}

impl Details for RoleUnknown {
    const CODE: &'static str = "ROLE_UNKNOWN";
}

/// `ROLE_INVALID`: the role `file`'s `field` (`""` for the file) is wrong (`reason`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RoleInvalid {
    pub file: String,
    pub field: String,
    pub reason: String,
}

impl Details for RoleInvalid {
    const CODE: &'static str = "ROLE_INVALID";
}

/// `MODE_INVALID`: `mode` is above the `role`'s `ceiling`, or the parent's `parentMode`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModeInvalid {
    pub mode: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<String>,
}

impl Details for ModeInvalid {
    const CODE: &'static str = "MODE_INVALID";
}

/// `MODE_FORBIDS`: the session's `mode` forbids the `command` (a job of `kind`), or spawning.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModeForbids {
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl Details for ModeForbids {
    const CODE: &'static str = "MODE_FORBIDS";
}

/// `MODEL_UNKNOWN`: a `model` the session cannot use (`reason`: `noDefault`, `notOffered`,
/// `noTools`, …, with the CLI `harness`); an analysis model no plugin names; a model the provider
/// does not know, with its turn facts or the model server's.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelUnknown {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_error_info: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
    /// The model server's own error code (a string or a number).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<Value>,
}

impl Details for ModelUnknown {
    const CODE: &'static str = "MODEL_UNKNOWN";
}

/// `SAVED_PROMPT_UNKNOWN`: no saved prompt `name`; `prompts`, the ones there are.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SavedPromptUnknown {
    pub name: String,
    pub prompts: Vec<String>,
}

impl Details for SavedPromptUnknown {
    const CODE: &'static str = "SAVED_PROMPT_UNKNOWN";
}

/// `AGENT_ARGS`: the saved `prompt`'s parameter `field` refused (`reason`), with its `min`,
/// `max` or `values`; an unknown parameter names the prompt's `params`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AgentArgs {
    pub prompt: String,
    pub field: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Vec<String>>,
}

impl Details for AgentArgs {
    const CODE: &'static str = "AGENT_ARGS";
}

/// `CATALOGUE_INVALID`: the model catalogue or `agents.models` is broken (the message says
/// where); `id`, the model entry, when one.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogueInvalid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl Details for CatalogueInvalid {
    const CODE: &'static str = "CATALOGUE_INVALID";
}

/// `MODEL_CONTEXT_EXCEEDED`: the conversation's `tokens` fill the model's `window` (a skipped
/// `compaction`'s reason), or the model server refused the request as too long.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelContextExceeded {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<Value>,
}

impl Details for ModelContextExceeded {
    const CODE: &'static str = "MODEL_CONTEXT_EXCEEDED";
}

/// `PRICING_UNKNOWN`: no price for the `provider`'s `model`; for Codex on an API key, `reason:
/// "serviceTier"` and the unpriced `tier` (plan 7E Task 13, Decision 11).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PricingUnknown {
    pub provider: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
}

impl Details for PricingUnknown {
    const CODE: &'static str = "PRICING_UNKNOWN";
}

/// What a budget card needs added, per budget (`budget-card.ts`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BudgetNeeded {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub money_micros: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_ms: Option<f64>,
}

/// `BUDGET_EXCEEDED`: the `kind` of budget used up (`used` of `limit`); a budget card's
/// `approval`, what it `needed` and when the daily cap `clearsAt`; a child's carve over its
/// parent's (`session`, `scope`, `asked`, `remaining`); the money left to launch Claude Code with
/// (`sessionId`, `remaining`); a provider's own stop, with its turn facts.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BudgetExceeded {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed: Option<BudgetNeeded>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clears_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_error_info: Option<String>,
}

impl Details for BudgetExceeded {
    const CODE: &'static str = "BUDGET_EXCEEDED";
}

/// `TOOL_TIMEOUT`: the built-in agent's `fin` call ran past `timeoutMs`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ToolTimeout {
    pub timeout_ms: u64,
}

impl Details for ToolTimeout {
    const CODE: &'static str = "TOOL_TIMEOUT";
}

/// `FILE_TOO_LARGE`: the file at `path` passes its `limit` (bytes); `size`, its size when known.
/// `fin-probe`'s read is linked by the workers, so the job relays' `job`, `asset` and `fix` too.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FileTooLarge {
    pub path: String,
    pub limit: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FileTooLarge {
    const CODE: &'static str = "FILE_TOO_LARGE";
}

/// `WORKSPACE_FULL`: the session's workspace would hold `used` bytes, past its `limit`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkspaceFull {
    pub used: u64,
    pub limit: u64,
}

impl Details for WorkspaceFull {
    const CODE: &'static str = "WORKSPACE_FULL";
}

/// `APPLY_INVALID`: `fin apply`'s edit `index` is refused with `error`, the edit's own error
/// document (`{code, message, details, fix?}`, any code).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApplyInvalid {
    pub index: u64,
    pub error: Value,
}

impl Details for ApplyInvalid {
    const CODE: &'static str = "APPLY_INVALID";
}

/// `ASSET_TOO_LARGE`: the file (`path`, `size`; a library's catalogued size, `reason:
/// catalogued`) is past the `max` of its `kind`; the browser's copy of `asset`. A plugin caller
/// gets no path (`plugins/scrub.ts`); the job relays add `job`, `asset` and `fix`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AssetTooLarge {
    pub max: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AssetTooLarge {
    const CODE: &'static str = "ASSET_TOO_LARGE";
}

/// `ASSET_TYPE_UNSUPPORTED`: a file not of a type Finisher adds (`path`, the `detected` type); an
/// `asset` of the wrong `kind` (null when unknown) for the call, or whose file lacks what it needs
/// (`reason`: `noVideo`; `negativeStart`, with its `firstPts`); a source without audio sends `{}`.
/// The job relays add `job`, `asset` and `fix`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AssetTypeUnsupported {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_pts: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AssetTypeUnsupported {
    const CODE: &'static str = "ASSET_TYPE_UNSUPPORTED";
}
