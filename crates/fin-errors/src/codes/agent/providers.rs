//! The details of the agent feature's provider codes (#323 Task 4b): a CLI or model server that
//! cannot be used, its sign-in and account, its answers that do not fit, and its exit.
//!
//! A failed turn carries the adapter's turn facts (`sessions.rs`): Claude Code's `harness`,
//! `subtype`, `status`, `terminalReason`; Codex's `harness`, `codexErrorInfo`, `status`; the
//! built-in agent's model server `status` (null for a connection) and `providerCode`. A
//! detector's `problem` (`claude/detect.ts`, `codex/detect.ts` `problemOf`) drops the details of
//! whatever it holds, so every field of a code a detector can report is optional.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// One Codex exec-policy rules file with allow rules (`codex/exec-rules.ts` `AllowRulesFile`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExecPolicyFile {
    pub path: String,
    /// Where `path` is relative to: `system`, `codexHome`, `workspace`.
    #[serde(rename = "in")]
    pub within: String,
    pub count: u64,
    /// Why the file counts as one allow without being read through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// `PROVIDER_UNAVAILABLE`: a provider that cannot be used now (`reason`: `disabled`,
/// `notBundled`, `previousProcessAlive`, `rollbackNotBuilt`, `turnError`, …), named by `harness`
/// (a CLI) or `provider` (`local`, `openrouter`); a model server's base URL (`preset`,
/// `protocol`) or answer (`status`); a process that would not run (`cause`, `syscall`, `name`,
/// `exitCode`); a CLI home that reaches a session's folders (`folder`, `at`, a home variable's
/// `name`); Codex's exec-policy allows (`count`, `files`); Codex's code-mode host (`at`, the path
/// checked; for a mismatch the `version` Codex reports and the one its install `reported`, #831);
/// Claude Code's auto mode (`reported`, `version`) or Git Bash (`gitBash`); a failed turn's facts.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderUnavailable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syscall: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<ExecPolicyFile>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_bash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_error_info: Option<String>,
}

impl Details for ProviderUnavailable {
    const CODE: &'static str = "PROVIDER_UNAVAILABLE";
}

/// `PROVIDER_VERSION`: the CLI (`harness`) below its `floor`, not the `pinned` one, or lacking
/// what Finisher needs (`missing`, the `item`, the `version` it reports): an isolation gap (a
/// layer's `kind`, `path`, `name`), a thread's sandbox plan (`reason`, `mode`, `sandbox`,
/// `approvalPolicy`, `approvalsReviewer`), a refused thread start (`rpcError`, its message), a
/// probe that did not answer in `timeoutMs`, an MCP server's `status`, a version it `got`, the
/// protocol types or paths a Codex schema `changed` against the pinned one (#874).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderVersion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_policy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals_reviewer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpc_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<Vec<String>>,
    /// The probe's exit (`code`, `signal`) before its answer, init or result; the probe turn's
    /// `cost` (USD).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}

impl Details for ProviderVersion {
    const CODE: &'static str = "PROVIDER_VERSION";
}

/// `PROVIDER_AUTH`: a CLI (`harness`) not signed in or refused (`reason`: `signedOut`,
/// `notLoggedIn`, `noAccount`, `unsupportedAccount` with its `authMethod`, `unsupportedProvider`
/// with the `provider`), a failed turn's facts; no OpenRouter key (`provider`), or one refused
/// (`status`, `providerCode`, `reason: credits`); a session not running gets no key (`sessionId`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderAuth {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_error_info: Option<String>,
}

impl Details for ProviderAuth {
    const CODE: &'static str = "PROVIDER_AUTH";
}

/// `PROVIDER_ACCOUNT_CHANGED`: the CLI (`harness`) is signed in to another account
/// (`accountHash`, when known); one that cannot be told apart (`reason: noAccountLabel`); a
/// recorded account that cannot be read (`reason: stateUnreadable`, its `cause`); a change that
/// already waits (`reason: changeWaiting`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderAccountChanged {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

impl Details for ProviderAccountChanged {
    const CODE: &'static str = "PROVIDER_ACCOUNT_CHANGED";
}

/// `ACCOUNT_CONFIRM_STALE`: the person confirmed the account `shown`, but another
/// (`accountHash`), or none, waits for the CLI `harness`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AccountConfirmStale {
    pub harness: String,
    pub shown: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_hash: Option<String>,
}

impl Details for AccountConfirmStale {
    const CODE: &'static str = "ACCOUNT_CONFIRM_STALE";
}

/// `PROVIDER_RATE_LIMITED`: a failed turn's facts; the model server's (`retryAfterMs`, null when
/// it named no wait).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderRateLimited {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_error_info: Option<String>,
}

impl Details for ProviderRateLimited {
    const CODE: &'static str = "PROVIDER_RATE_LIMITED";
}

/// `PROVIDER_OVERLOADED`: a failed turn's facts; a model stream that failed (`status`,
/// `providerCode`), was cut short (`cause`, the error's name), or stalled for `idleMs`; a stream
/// that ended with an error sends `{}`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderOverloaded {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_error_info: Option<String>,
}

impl Details for ProviderOverloaded {
    const CODE: &'static str = "PROVIDER_OVERLOADED";
}

/// `PROVIDER_PROTOCOL`: a CLI's or model server's message Finisher cannot map. A line that does
/// not fit (`what`, `issue`, `got`, `length`, `maxBytes`, `error`, `keys`), a JSON-RPC message
/// (`method`, `id`, `requestId`, `reason`, `rpcError`: Codex's error object), a tool run without
/// approval (`tool`, `why`), a step that did not answer (`step`, `timeoutMs`, `exitCode`), a turn
/// that ended in an unknown `turnStatus`, an event `type` the contract refuses; the model server's
/// refusal (`status`, `providerCode`) or a list too large (`max`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderProtocol {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// A request's id (a string or an integer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Codex's JSON-RPC error object, as it sent it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpc_error: Option<Value>,
    /// The id of the server request that could not be decoded (a string or an integer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<Value>,
}

impl Details for ProviderProtocol {
    const CODE: &'static str = "PROVIDER_PROTOCOL";
}

/// `PROVIDER_EXITED`: the provider process exited (`code`, `signal`, null when not known) or never
/// started; its input closed before a `method` was sent or answered (`reason`: `eof`, `closed`);
/// no transcript to resume (`reason: transcriptLost`, Codex's `threadId`, Claude Code's `detail`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderExited {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
}

impl Details for ProviderExited {
    const CODE: &'static str = "PROVIDER_EXITED";
}

/// `SECRET_STORE_UNAVAILABLE`: the keychain or secrets folder cannot be used (`reason`; the
/// folder's `what` and I/O error `kind`; the server's `platform`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretStoreUnavailable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl Details for SecretStoreUnavailable {
    const CODE: &'static str = "SECRET_STORE_UNAVAILABLE";
}

/// `LOCAL_ENDPOINT_UNENCRYPTED`: a warning; the local model server (`preset`) is reached over
/// plain `http` on the network.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LocalEndpointUnencrypted {
    pub preset: String,
}

impl Details for LocalEndpointUnencrypted {
    const CODE: &'static str = "LOCAL_ENDPOINT_UNENCRYPTED";
}

/// `TOOL_NAME_COLLISION`: two command `names` map to one `toolName`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ToolNameCollision {
    pub tool_name: String,
    pub names: Vec<String>,
}

impl Details for ToolNameCollision {
    const CODE: &'static str = "TOOL_NAME_COLLISION";
}
