//! The agent runtime's error codes (sub-project 7 §15), by exit: split from `output_codes.rs`
//! (7G Task 1), which holds every other code, as `output_codes_media.rs` holds the media
//! engine's. `output::exit_code` reads all three.

/// Denied (exit 7): a budget, an approval, a rule, a mode, a hook or the depth of subagents.
pub(super) const AGENT_DENIED_CODES: &[&str] = &[
    // Agent sessions (7A-2 Task 6b): a session's token, money or wall-clock budget is used up
    // (`details.kind`, `used`, `limit`); a person raises it (`finisherd agent approve`).
    "BUDGET_EXCEEDED",
    // Agent sessions (sub-project 7 §15; 7A-2 Task 12): a person refused the approval; a
    // command rule (`details.rule`, `layer`) or the session's mode (`details.mode`, `command`)
    // forbids it; a hook blocked it (`details.hook`, `reason`); a subagent too deep (7B).
    "APPROVAL_DENIED",
    "RULE_DENIED",
    "MODE_FORBIDS",
    "HOOK_BLOCKED",
    "DEPTH_EXCEEDED",
];

/// Validation (exit 3): what an agent request names or sends that the server refuses.
pub(super) const AGENT_VALIDATION_CODES: &[&str] = &[
    // Agent sessions (7A-2 Task 3b): a session id the server does not know.
    "SESSION_NOT_FOUND",
    // Agent sessions (7A-2 Task 6b): no adapter for the harness on this server; an approval
    // id the server does not know.
    "HARNESS_UNKNOWN",
    "APPROVAL_NOT_FOUND",
    // Agent sessions (sub-project 7 §15; 7A-2 Task 12): a role, model or saved prompt the
    // server does not know (`MODEL_UNKNOWN {reason: noTools}` for a model without tools); a mode
    // above the role's ceiling; a bad `apply` list entry; an attachment too large or of a type
    // the model cannot take; the model catalogue or `agents.models` broken (`details`).
    "ROLE_UNKNOWN",
    "ROLE_INVALID",
    "MODE_INVALID",
    "MODEL_UNKNOWN",
    "SAVED_PROMPT_UNKNOWN",
    "APPLY_INVALID",
    "ASSET_TOO_LARGE",
    "ASSET_TYPE_UNSUPPORTED",
    "CATALOGUE_INVALID",
    // The built-in agent's workspace tools (7A-2 Task 8b): a file that would pass the per-file
    // cap; a file `workspace_write {mode: create}` finds already there.
    "FILE_TOO_LARGE",
    // 7G (reserved by Task 1): `asset.update` refused (`details.reason`: `kindChanged`,
    // `fontPinned`, `tooShort`, `slotsMissing`, `sameContent`); a `fin guide` topic the server
    // does not have (`details.topic`, `topics`).
    "ASSET_UPDATE_INVALID",
    "GUIDE_TOPIC_UNKNOWN",
];

/// Conflict (exit 4): the session or the branch is not in a state that takes this now.
pub(super) const AGENT_CONFLICT_CODES: &[&str] = &[
    // Another live agent session works on this root branch (7A Task 7): end it, or start from
    // another branch.
    "BRANCH_IN_USE",
    // Agent sessions (7A-2 Task 6b): a run is active (steer it, or wait); the session ended.
    "SESSION_BUSY",
    "SESSION_ENDED",
    // An approval answered after its `expiresAt` (7A-2 review): it was expired instead; ask
    // for it again.
    "APPROVAL_EXPIRED",
    // Sub-project 7 §6.5: the `auto` merge policy needs sub-project 10's QA gate and critic;
    // the session's workspace holds its 256 MiB (7A-2 Task 8b): remove files first.
    "AUTO_MERGE_UNAVAILABLE",
    "WORKSPACE_FULL",
    // 7B Task 4: 16 approvals wait in a session, or 256 in the server; wait, then ask again.
    "APPROVAL_LIMIT",
    // 7D Decision 19: another Claude Code account waits than the one the person confirmed.
    "ACCOUNT_CONFIRM_STALE",
];

/// Usage (exit 2): a request that can never succeed as sent.
pub(super) const AGENT_USAGE_CODES: &[&str] = &[
    // Bad `fin agent` usage (sub-project 7 §15).
    "AGENT_ARGS",
];

/// Unavailable (exit 5): a session, a provider or a tool could not do it now.
pub(super) const AGENT_UNAVAILABLE_CODES: &[&str] = &[
    // Agent sessions (7A-2 Task 6b): the session is interrupted (resume it); its provider
    // exited or could not start (`details.code`, `signal`). Both are resumable.
    "SESSION_INTERRUPTED",
    "PROVIDER_EXITED",
    // Agent sessions (7A-2 review): a non-local model without a price cannot keep its money
    // budget (refresh the catalogue or pick another model); an `agent.watch` that fell
    // behind (watch again from `details.lastSeq`).
    "PRICING_UNKNOWN",
    "WATCH_LAGGING",
    // Providers (sub-project 7 §15; 7A-2 Task 12): not installed, or the local model server
    // does not answer; a CLI below the version floor or missing a capability; not signed in,
    // or the OpenRouter key missing or refused; the CLI reports another account; rate limited
    // (`details.retryAfterMs`) or overloaded; a message the adapter cannot map (drift); the
    // prompt would pass the model's window; a sandbox present but not applied; a tool or a
    // blocking hook that ran past its time; the secret store busy or unusable on this host.
    "PROVIDER_UNAVAILABLE",
    "PROVIDER_VERSION",
    "PROVIDER_AUTH",
    "PROVIDER_ACCOUNT_CHANGED",
    "PROVIDER_RATE_LIMITED",
    "PROVIDER_OVERLOADED",
    "PROVIDER_PROTOCOL",
    "MODEL_CONTEXT_EXCEEDED",
    "SANDBOX_UNAVAILABLE",
    // A sandbox profile that runs unconfined on this host (F2, plan 7C Task 3): a warning in
    // replies (`server.status`, a session's start), never the error a command exits with.
    "SANDBOX_DISABLED",
    "PLUGINS_UNCONFINED",
    // The launcher cannot hide Unix sockets on this host (plan 7C Decision 26): a warning too.
    "SANDBOX_SOCKETS_EXPOSED",
    "TOOL_TIMEOUT",
    "HOOK_TIMEOUT",
    // A project's `finisher.hooks.json` not trusted, or changed since (7F): a warning in a
    // session's start and the hook listing, never the error a command exits with.
    "PROJECT_HOOKS_UNTRUSTED",
    "SECRET_STORE_BUSY",
    "SECRET_STORE_UNAVAILABLE",
];
