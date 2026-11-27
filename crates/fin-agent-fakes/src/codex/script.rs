//! The script file: what the fake plays for each `turn/start`, and its few behaviour knobs.

use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Script {
    pub version: Option<String>,
    pub observed: Option<String>,
    /// The account `account/read` reports when `auth.json` exists and no sidecar says otherwise.
    pub account: Option<Value>,
    /// Replaces the bundled `model/list` catalogue.
    pub models: Option<Vec<Value>>,
    /// `account/read` reports the account without an `auth.json` (a sign-in Finisher did not
    /// link: a managed `CODEX_API_KEY`, a keyring), for the probe's deferral.
    pub signed_in_elsewhere: bool,
    /// The `requirements` of `configRequirements/read` (default `null`).
    pub requirements: Option<Value>,
    /// What `plugin/installed` lists as `marketplaces`, `app/installed` as `apps` and
    /// `mcpServerStatus/list` as `data` (each default `[]`): planted, as a managed or leaked
    /// configuration would make them, for the probe's isolation tests.
    pub plugins: Option<Value>,
    pub apps: Option<Value>,
    pub mcp_servers: Option<Value>,
    /// A pin without dynamic tools: `thread/start` with `dynamicTools` answers `-32600
    /// "Invalid request: unknown field `dynamicTools`"`.
    pub refuse_dynamic_tools: bool,
    pub steer: Steer,
    pub on_interrupt: OnInterrupt,
    /// Whether `thread/resume` brings back the thread's dynamic tools (Task 0 Step 3 decides it
    /// per pin; default `true`).
    pub resume_restores_dynamic_tools: Option<bool>,
    /// `thread/revert` answers `threadRollbackFailed` and changes nothing: `true` always, a
    /// number `n` only the first `n` reverts of the process (a retry that then succeeds).
    pub revert_fails: RevertFails,
    /// FAKE-ONLY (no real binary was seen doing either; for detection's failure paths):
    /// `account/read` is never answered, the process exiting 1 (`crash`) or carrying on (`hang`).
    pub account_read: Option<AccountRead>,
    /// What Codex's own sandbox does with the probe's `command/exec` (Task 9S item 4; default
    /// `ok`): see `runner/exec.rs`.
    pub sandbox: Option<SandboxProof>,
    /// FAKE-ONLY: `thread/start` and `thread/resume` answer this reviewer whatever was asked
    /// (AM-11's refusal is tested against it; the real binary was not seen doing so).
    pub force_reviewer: Option<String>,
    pub turns: Vec<Turn>,
}

/// The script's `revertFails`: `true`/`false`, or how many reverts fail first.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum RevertFails {
    Always(bool),
    First(u32),
}

impl Default for RevertFails {
    fn default() -> Self {
        Self::Always(false)
    }
}

impl RevertFails {
    /// Whether the revert after `failed` failed ones fails too.
    pub fn fails(self, failed: u32) -> bool {
        match self {
            Self::Always(b) => b,
            Self::First(n) => failed < n,
        }
    }
}

/// The script's `sandbox` (Task 9S, §3.5 item 8).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SandboxProof {
    Ok,
    Unavailable,
    /// The sandbox starts but a Unix socket is reached only with its folder writable.
    BlocksSocket,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Steer {
    /// `turn/steer` joins the active turn (the real answer for a normal turn).
    #[default]
    Join,
    /// `activeTurnNotSteerable`.
    /// UNOBSERVED(7E Task 0 Step 3): the refusal's shape (`-32600` with
    /// `data.codexErrorInfo.activeTurnNotSteerable {turnKind}`).
    Refuse,
}

/// What `account/read` does instead of answering (`Script::account_read`, fake-only).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AccountRead {
    Crash,
    Hang,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnInterrupt {
    /// `turn/interrupt` ends the open turn with `turn/completed {status: "interrupted"}`.
    #[default]
    Completed,
    /// The request is answered and nothing else happens.
    Ignore,
    /// The turn ends interrupted, then the process exits 0.
    Exit,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Turn {
    pub steer: Option<Steer>,
    pub on_interrupt: Option<OnInterrupt>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Expect {
    Steer,
    Interrupt,
}

/// One step; its fields run in the order they are declared here (all optional).
///
/// UNOBSERVED(7E Task 0 Step 3): everything a signed-in turn does, as only the unsigned half of
/// Task 0 ran: the item shapes and order of `say` (agentMessage deltas), `usage`
/// (`thread/tokenUsage/updated` cadence), `dynamicTool`, `patch`, `fail` (a failure other than
/// the unsigned 401) and the closing order of a `completed` turn (seen for `failed` and
/// `interrupted` ones).
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Step {
    pub expect: Option<Expect>,
    pub sleep: Option<u64>,
    /// `{method, params}` notifications, written as they are (`"$threadId"` and `"$turnId"`
    /// are replaced; `emittedAtMs` is added when missing).
    pub emit: Vec<Value>,
    /// An agent message: one `item/agentMessage/delta`, then `item/completed`.
    pub say: Option<String>,
    pub usage: Option<Usage>,
    /// A notification no client knows: `true` (named `fake/unknownNotification`) or a method.
    pub unknown_notification: Option<Value>,
    /// UNOBSERVED(7E Task 0 Step 3): the `account/updated` shape (`{authMode, planType}`).
    pub account_change: Option<Map<String, Value>>,
    pub dynamic_tool: Option<DynamicTool>,
    /// One of Codex's own commands (Task 9S, §3.5 item 1): `runner/commands.rs`.
    pub command: Option<CommandStep>,
    pub patch: Option<Patch>,
    /// The unsigned turn of the real binary (the Task 0 capture): four WebSocket and five HTTPS
    /// 401 retries, then a 401 failure.
    pub not_logged_in: bool,
    pub fail: Option<Fail>,
    pub crash: Option<Crash>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Usage {
    pub last: Map<String, Value>,
    /// Default: the running total plus `last`.
    pub total: Option<Map<String, Value>>,
    pub model_context_window: Option<i64>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct DynamicTool {
    pub tool: String,
    pub arguments: Value,
    pub call_id: Option<String>,
    /// Notifications written after a `success: true` / any other answer.
    pub on_success: Vec<Value>,
    pub on_failure: Vec<Value>,
}

/// What a command needs beyond reading the workspace (decides whether the policy asks).
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Needs {
    #[default]
    Read,
    Write,
    OutsideWrite,
    Network,
}

/// The guardian's verdict on a reviewed action (`GuardianApprovalReviewStatus`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GuardianVerdict {
    #[default]
    Approved,
    Denied,
    TimedOut,
    Aborted,
}

impl GuardianVerdict {
    pub fn status(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::Denied => "denied",
            Self::TimedOut => "timedOut",
            Self::Aborted => "aborted",
        }
    }
}

/// A `command` step (Task 9S, §3.5 items 1, 11).
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct CommandStep {
    pub command: String,
    /// Default: the thread's cwd.
    pub cwd: Option<String>,
    pub needs: Needs,
    /// The exit code and output when not `run` (played).
    pub exit: i32,
    pub output: Vec<String>,
    /// Runs `sh -c <command>` for real in its own process group, with the thread's command
    /// environment (`shell_environment_policy.set`, over the `shell_snapshot` exports).
    pub run: bool,
    pub item_id: Option<String>,
    /// What the guardian decides when it reviews this command (default approved).
    pub guardian: Option<GuardianVerdict>,
    /// The client request's `reason` (default null).
    pub reason: Option<String>,
    /// Writes to the command's stdin once it ran (`runner/commands.rs`).
    pub writes: Vec<StdinWrite>,
}

/// One write to a command's stdin: with `write_stdin_approval` on, the client is asked first
/// (`kind: writeStdin`); the write is `item/commandExecution/terminalInteraction`.
/// UNOBSERVED(7E Task 0): the request's fields for a write and the guardian's route for one.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct StdinWrite {
    pub stdin: String,
    pub approval_id: Option<String>,
    /// Writes even when the client declined (a misbehaving Codex, for the backstop's tests).
    pub write_anyway: bool,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Patch {
    pub changes: Vec<Value>,
    pub item_id: Option<String>,
    /// What the guardian decides when it reviews this patch (default approved).
    pub guardian: Option<GuardianVerdict>,
    pub on_accept: Vec<Value>,
    pub on_decline: Vec<Value>,
    /// The client request's `reason` (default null).
    pub reason: Option<String>,
    /// Each a full `changes` list sent as `item/fileChange/patchUpdated` after `item/started`,
    /// before the patch is routed (the request then names an item whose changes grew).
    pub updates: Vec<Vec<Value>>,
    /// The same, sent after an accepting answer and before the patch is applied.
    pub updates_after_answer: Vec<Vec<Value>>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Fail {
    pub codex_error_info: Value,
    pub message: Option<String>,
    pub additional_details: Option<String>,
    /// `error {willRetry: true}` notifications before the failure.
    pub retries: u32,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Crash {
    /// `KILL`, `TERM`, `SEGV`, `INT` or `HUP`.
    pub signal: Option<String>,
    pub code: Option<i32>,
}
