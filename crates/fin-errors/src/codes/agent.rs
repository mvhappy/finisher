//! The agent feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "agent";

pub const CODES: &[Entry] = &[
    Entry::open(F, "APPROVAL_PENDING", Pending),
    // Agent sessions (7A-2 Task 6b): a session's token, money or wall-clock budget is used up
    // (`details.kind`, `used`, `limit`); a person raises it (`finisherd agent approve`).
    Entry::open(F, "BUDGET_EXCEEDED", Denied),
    // Agent sessions (sub-project 7 §15; 7A-2 Task 12): a person refused the approval; a
    // command rule (`details.rule`, `layer`) or the session's mode (`details.mode`, `command`)
    // forbids it; a hook blocked it (`details.hook`, `reason`); a subagent too deep (7B).
    Entry::open(F, "APPROVAL_DENIED", Denied),
    Entry::open(F, "RULE_DENIED", Denied),
    Entry::open(F, "MODE_FORBIDS", Denied),
    Entry::open(F, "HOOK_BLOCKED", Denied),
    Entry::open(F, "DEPTH_EXCEEDED", Denied),
    // Agent sessions (7A-2 Task 3b): a session id the server does not know.
    Entry::open(F, "SESSION_NOT_FOUND", Validation),
    // Agent sessions (7A-2 Task 6b): no adapter for the harness on this server; an approval
    // id the server does not know.
    Entry::open(F, "HARNESS_UNKNOWN", Validation),
    Entry::open(F, "APPROVAL_NOT_FOUND", Validation),
    // Agent sessions (sub-project 7 §15; 7A-2 Task 12): a role, model or saved prompt the
    // server does not know (`MODEL_UNKNOWN {reason: noTools}` for a model without tools); a mode
    // above the role's ceiling; a bad `apply` list entry; an attachment too large or of a type
    // the model cannot take; the model catalogue or `agents.models` broken (`details`).
    Entry::open(F, "ROLE_UNKNOWN", Validation),
    Entry::open(F, "ROLE_INVALID", Validation),
    Entry::open(F, "MODE_INVALID", Validation),
    Entry::open(F, "MODEL_UNKNOWN", Validation),
    Entry::open(F, "SAVED_PROMPT_UNKNOWN", Validation),
    Entry::open(F, "APPLY_INVALID", Validation),
    Entry::open(F, "ASSET_TOO_LARGE", Validation),
    Entry::open(F, "ASSET_TYPE_UNSUPPORTED", Validation),
    Entry::open(F, "CATALOGUE_INVALID", Validation),
    // The built-in agent's workspace tools (7A-2 Task 8b): a file that would pass the per-file
    // cap; a file `workspace_write {mode: create}` finds already there.
    Entry::open(F, "FILE_TOO_LARGE", Validation),
    // Another live agent session works on this root branch (7A Task 7): end it, or start from
    // another branch.
    Entry::open(F, "BRANCH_IN_USE", Conflict),
    // Agent sessions (7A-2 Task 6b): a run is active (steer it, or wait); the session ended.
    Entry::open(F, "SESSION_BUSY", Conflict),
    Entry::open(F, "SESSION_ENDED", Conflict),
    // An approval answered after its `expiresAt` (7A-2 review): it was expired instead; ask
    // for it again.
    Entry::open(F, "APPROVAL_EXPIRED", Conflict),
    // Sub-project 7 §6.5: the `auto` merge policy needs sub-project 10's QA gate and critic;
    // the session's workspace holds its 256 MiB (7A-2 Task 8b): remove files first.
    Entry::open(F, "AUTO_MERGE_UNAVAILABLE", Conflict),
    Entry::open(F, "WORKSPACE_FULL", Conflict),
    // 7B Task 4: 16 approvals wait in a session, or 256 in the server; wait, then ask again.
    Entry::open(F, "APPROVAL_LIMIT", Conflict),
    // 7D Decision 19: another Claude Code account waits than the one the person confirmed.
    Entry::open(F, "ACCOUNT_CONFIRM_STALE", Conflict),
    // Bad `fin agent` usage (sub-project 7 §15).
    Entry::open(F, "AGENT_ARGS", Usage),
    // Agent sessions (7A-2 Task 6b): the session is interrupted (resume it); its provider
    // exited or could not start (`details.code`, `signal`). Both are resumable.
    Entry::open(F, "SESSION_INTERRUPTED", Unavailable),
    Entry::open(F, "PROVIDER_EXITED", Unavailable),
    // Agent sessions (7A-2 review): a non-local model without a price cannot keep its money
    // budget (refresh the catalogue or pick another model); an `agent.watch` that fell
    // behind (watch again from `details.lastSeq`).
    Entry::open(F, "PRICING_UNKNOWN", Unavailable),
    // Providers (sub-project 7 §15; 7A-2 Task 12): not installed, or the local model server
    // does not answer; a CLI below the version floor or missing a capability; not signed in,
    // or the OpenRouter key missing or refused; the CLI reports another account; rate limited
    // (`details.retryAfterMs`) or overloaded; a message the adapter cannot map (drift); the
    // prompt would pass the model's window; a sandbox present but not applied; a tool or a
    // blocking hook that ran past its time; the secret store busy or unusable on this host.
    Entry::open(F, "PROVIDER_UNAVAILABLE", Unavailable),
    Entry::open(F, "PROVIDER_VERSION", Unavailable),
    Entry::open(F, "PROVIDER_AUTH", Unavailable),
    Entry::open(F, "PROVIDER_ACCOUNT_CHANGED", Unavailable),
    Entry::open(F, "PROVIDER_RATE_LIMITED", Unavailable),
    Entry::open(F, "PROVIDER_OVERLOADED", Unavailable),
    Entry::open(F, "PROVIDER_PROTOCOL", Unavailable),
    Entry::open(F, "MODEL_CONTEXT_EXCEEDED", Unavailable),
    Entry::open(F, "SANDBOX_UNAVAILABLE", Unavailable),
    // A sandbox profile that runs unconfined on this host (F2, plan 7C Task 3): a warning in
    // replies (`server.status`, a session's start), never the error a command exits with.
    Entry::open(F, "SANDBOX_DISABLED", Unavailable),
    Entry::open(F, "PLUGINS_UNCONFINED", Unavailable),
    // Windows: the no-network firewall filter is not installed (#441): a warning too.
    Entry::typed::<SandboxNetworkUnfiltered>(F, Unavailable),
    // The user's login shell did not answer its `PATH` (owner answer O11, #551): sessions run
    // with the server's own `PATH` until a later read answers. A warning too.
    Entry::typed::<LoginPathUnread>(F, Unavailable),
    // Retired (plan 7C Task 4): the launcher could not hide Unix sockets on this host. The
    // seccomp filter now refuses them wherever the profile is enforced, so nothing sends it;
    // kept so a reply from an older server still names a known code.
    Entry::open(F, "SANDBOX_SOCKETS_EXPOSED", Unavailable),
    Entry::open(F, "TOOL_TIMEOUT", Unavailable),
    Entry::open(F, "HOOK_TIMEOUT", Unavailable),
    // A project's `finisher.hooks.json` not trusted, or changed since (7F): a warning in a
    // session's start and the hook listing, never the error a command exits with.
    Entry::open(F, "PROJECT_HOOKS_UNTRUSTED", Unavailable),
    Entry::open(F, "SECRET_STORE_BUSY", Unavailable),
    Entry::open(F, "SECRET_STORE_UNAVAILABLE", Unavailable),
    Entry::typed::<SandboxEnv>(F, Internal),
    // A rollback's transactions are undone but a write after them failed twice (the
    // conversation's, the notice's): a warning in the answer, never the error it exits with.
    Entry::typed::<RollbackIncomplete>(F, Unavailable),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::open(F, "LOCAL_ENDPOINT_UNENCRYPTED", Internal),
    Entry::open(F, "TOOL_NAME_COLLISION", Internal),
];

/// `ROLLBACK_INCOMPLETE` (#571): an `agent rollback` undid the session's transactions, but
/// what follows them failed after a retry; a warning in the rollback's answer.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RollbackIncomplete {
    /// The session rolled back.
    pub session: String,
    /// Each write that failed, with its error.
    pub failed: Vec<String>,
}

impl Details for RollbackIncomplete {
    const CODE: &'static str = "ROLLBACK_INCOMPLETE";
}

/// `LOGIN_PATH_UNREAD` (owner answer O11, #551; spec 7 §8.6.5): the user's login shell did not
/// print its `PATH` within its limits, so CLI sessions run with `finisherd`'s own `PATH` and the
/// toolchains it names; the server asks again after a backoff. A warning (`server.status`,
/// `agent.providers`, a session's start), never the error a command exits with.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LoginPathUnread {
    /// The shell asked.
    pub shell: String,
    /// The reads that failed in a row.
    pub attempts: u32,
    /// How long until the next read may start.
    pub retry_in_ms: u64,
}

impl Details for LoginPathUnread {
    const CODE: &'static str = "LOGIN_PATH_UNREAD";
}

/// `SANDBOX_ENV` (7C): the environment a session's process or a probe would run with is wrong
/// (a variable that never passes, a wrong value, a missing `HOME` or `TMPDIR`): a bug, refused
/// before the process starts.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SandboxEnv {
    /// The variable.
    pub name: String,
    /// The session, when one is starting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// What is wrong with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for SandboxEnv {
    const CODE: &'static str = "SANDBOX_ENV";
}

/// `SANDBOX_NETWORK_UNFILTERED` (#441): on Windows the no-network firewall filter is missing (or
/// its state cannot be read), so a sandboxed container without network can tell an open port of
/// the host from a closed one. A warning; the fix is `finisherd sandbox network install`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SandboxNetworkUnfiltered {
    /// The host's OS (`windows`).
    pub os: String,
    pub reason: NetworkUnfilteredReason,
    /// The engine's error, for `statusUnreadable`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Why `SANDBOX_NETWORK_UNFILTERED` was raised.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum NetworkUnfilteredReason {
    FilterMissing,
    StatusUnreadable,
}

impl Details for SandboxNetworkUnfiltered {
    const CODE: &'static str = "SANDBOX_NETWORK_UNFILTERED";
}
