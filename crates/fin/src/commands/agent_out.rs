//! The `agent` and `approval` groups' answers, `fin guide`'s and `fin note`'s (arch D54
//! outputs, #325 Task 4d): the server's `agent.*` answers (`@finisher/contracts`, `agent.ts`,
//! `agent-guide.ts`, `agent-note.ts`) as [`super::run`], [`crate::commands::approval`],
//! [`crate::commands::guide`] and [`crate::commands::note`] pass them on, and `fin agent`'s own view
//! of a session ([`SessionBrief`]: what a parent needs, no budgets or usage).
//!
//! `Value` is left only for an approval's `subject` (`Approval.subject` is `Schema.Unknown`:
//! a command and its arguments, or a budget kind and amount).

use crate::registry_output::UnixMs;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `fin agent spawn`: the child at once, and its root branch (the caller's own with
/// `--co-writer`; absent in `plan`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpawnOutput {
    pub session: String,
    #[serde(default)]
    pub branch: Option<String>,
}

/// `fin agent wait`: what became of each child waited on (`AgentSessionWaitSuccess`'s
/// `children`, each id under `session`, #571 item 27).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaitOutput {
    pub sessions: Vec<ChildResult>,
}

/// A child's status, root branch and summary (`ChildResult`, its `child` as `session`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChildResult {
    pub session: String,
    pub status: SessionStatus,
    /// Why it ended or was interrupted (`briefDone`, …).
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    /// The final assistant message of its last run.
    #[serde(default)]
    pub summary: Option<String>,
}

/// `fin agent ls`: the caller's children (a person's: every session of the project), under
/// `sessions` (#571 item 30).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LsOutput {
    pub sessions: Vec<SessionBrief>,
}

/// `fin agent stop|interrupt`, and each entry of `fin agent ls`: a session as `fin agent`
/// shows it (`Session`'s `id`, `role`, `mode`, `status`, and `statusReason`, `rootBranch`,
/// `parent` and `title` as `reason`, `branch`, `parent` and `title` when present).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionBrief {
    pub session: String,
    pub role: String,
    pub mode: Mode,
    pub status: SessionStatus,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

/// `fin agent resume`: the session after the resume ([`SessionBrief`]'s fields) and the run it
/// started, with text or the returned steers.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResumeOutput {
    pub session: String,
    pub role: String,
    pub mode: Mode,
    pub status: SessionStatus,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// The started run's id.
    #[serde(default)]
    pub run: Option<String>,
}

/// `fin agent rollback`: the child after the rollback ([`SessionBrief`]'s fields) and
/// `AgentSessionRollbackSuccess`'s report.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RollbackOutput {
    pub session: String,
    pub role: String,
    pub mode: Mode,
    pub status: SessionStatus,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// The units taken back, newest first per branch.
    pub undone: Vec<String>,
    /// The branches written.
    pub branches: Vec<String>,
    pub conversation: Conversation,
    /// The session's later undo records redone.
    #[serde(default)]
    pub restored: Option<Vec<String>>,
    /// Branches with later-run transactions left as they were.
    #[serde(default)]
    pub archived_branches: Option<Vec<String>>,
    /// What failed after the undos landed (`ROLLBACK_INCOMPLETE`).
    #[serde(default)]
    pub warnings: Option<Vec<crate::registry_output::Warning>>,
}

/// What a rollback did to the conversation: `rolledBack`, or `kept` by a provider without the
/// capability.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Conversation {
    RolledBack,
    Kept,
}

/// `fin agent send`: whether the text was queued for the running turn
/// (`AgentSessionSteerSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendOutput {
    pub queued: bool,
}

/// A session's status (`SessionStatus` of `agent-events.ts`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SessionStatus {
    Starting,
    Idle,
    Running,
    WaitingApproval,
    Interrupted,
    Ended,
}

/// A session's mode (`Mode` of `agent-events.ts`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Plan,
    Draft,
    Auto,
}

/// `fin approval ls`: newest first (`AgentApprovalListSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalLsOutput {
    pub approvals: Vec<Approval>,
}

/// `fin approval wait`: the allowed approval (`AgentApprovalWaitSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalWaitOutput {
    pub approval: Approval,
}

/// An `ask` waiting for a person, or answered (`Approval`). Times are ms since the Unix epoch.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Approval {
    pub id: String,
    /// The card's session (`Approval`'s `session` on the wire).
    pub session: String,
    pub kind: ApprovalKind,
    pub status: ApprovalStatus,
    /// What the card shows (`Approval.subject` is `Schema.Unknown`): the command and its
    /// resolved arguments, or the budget kind and amount.
    pub subject: crate::registry_output::Object,
    pub args_hash: String,
    pub requested_at: UnixMs,
    pub expires_at: UnixMs,
    #[serde(default)]
    pub decision: Option<ApprovalDecision>,
    /// The principal that answered (`kind:id`), or `policy`.
    #[serde(default)]
    pub by: Option<String>,
    #[serde(default)]
    pub answered_at: Option<UnixMs>,
    #[serde(default)]
    pub consumed_at: Option<UnixMs>,
}

/// What an approval is about (`ApprovalKind`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalKind {
    Rule,
    Budget,
    Provider,
    Plugin,
}

/// `open` until answered; `expired` when its time ran out (`ApprovalStatus`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalStatus {
    Open,
    Answered,
    Expired,
}

/// A person's answer (`ApprovalDecision`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalDecision {
    Allow,
    Deny,
}

/// `fin guide [<topic>]`: the caller's topics, or one topic's text; both carry `serverVersion`,
/// and `kind` says which (`AgentGuideSuccess`, #571).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum GuideOutput {
    List(GuideList),
    Topic(GuideTopicOutput),
}

/// The topics, each `{slug, title, summary}`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GuideList {
    pub server_version: String,
    pub topics: Vec<GuideTopicEntry>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuideTopicEntry {
    pub slug: String,
    pub title: String,
    pub summary: String,
}

/// One topic.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GuideTopicOutput {
    pub server_version: String,
    pub topic: GuideTopic,
}

/// A topic's text and its revision (the topic file's `version`, a positive integer).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuideTopic {
    pub slug: String,
    pub title: String,
    pub revision: u32,
    pub text: String,
}

/// `fin note`: the note node's id and its file's path, relative to the project folder
/// (`AgentNoteSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteOutput {
    pub node: String,
    pub path: String,
}
