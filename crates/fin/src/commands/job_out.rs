//! The `job` group's and `fin wait`'s answers (arch D54 outputs, #325 Task 4c): the server's
//! `jobs.*` answers as [`super::run`] and [`super::wait`] pass them on unchanged
//! (`@finisher/contracts`, `job-rpcs.ts` and `jobs.ts`). A job is [`JobView`], `JobViewSchema`;
//! its rights are [`JobRightsView`], fin-plugin-api's `JobRights` as the wire shows them. Its
//! params and result stay `Value` (each kind's own, see [`JobView`]).

use crate::registry_output::UnixMs;
use fin_plugin_api::permission::Permission;
use fin_plugin_api::protocol::{PluginScope, RightsPrincipal};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `fin job ls`: newest first; `next` when there is a further page.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LsOutput {
    pub jobs: Vec<JobView>,
    #[serde(default)]
    pub next: Option<String>,
}

/// `fin job pause|resume`: the jobs it touched (the one job's view after, none for `--all`)
/// and whether `--all` holds dispatch now (`JobsTargetSuccess`, #571 item 23).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TargetOutput {
    pub jobs: Vec<JobView>,
    pub dispatch: Dispatch,
}

/// A plugin job's rights as the wire shows them (`JobRightsSchema`): fin-plugin-api's
/// `JobRights`, whose stored shape never changes, renamed at the RPC edge (#571): the branch
/// subtree is `branchReach` (`branch` names a branch by reference), a reach is always a list of
/// ids, `["*"]` for every one (stored `"all"`), and the generation `policyGeneration`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JobRightsView {
    pub principal: RightsPrincipal,
    pub class: String,
    pub scopes: Vec<PluginScope>,
    pub projects: Vec<String>,
    /// Set for an agent session: its branch subtree.
    #[serde(default)]
    pub branch_reach: Option<BranchReach>,
    pub libraries: Vec<String>,
    pub grants: Vec<Permission>,
    pub rights_hash: String,
    /// The class's policy generation (`generation` is a branch's read point, #571).
    pub policy_generation: u64,
}

/// An agent session's branch reach as the wire shows it: its root branch (`rootBranch`, #571:
/// `root` is an asset location's root object) and, with `subtree`, the branches beneath it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchReach {
    pub root_branch: String,
    pub subtree: bool,
}

/// Whether `pause --all` holds dispatch.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Dispatch {
    Paused,
    Running,
}

/// `fin wait`: the jobs' views, in the order asked. Every one `succeeded`; with `--any`, every
/// finished one did and the others are still `queued`, `running` or `paused`
/// (`JobsListOfViews`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaitOutput {
    pub jobs: Vec<JobView>,
}

/// `fin job show` and `fin job cancel` (once the run ended): one job as the server shows it
/// (`JobViewSchema`); the element of the other answers' `jobs` and `job`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JobView {
    pub id: String,
    pub kind: String,
    pub kind_version: u32,
    pub family: String,
    /// The kind's own params (`JobViewSchema.params` is `Schema.Unknown`: each kind, a
    /// plugin's among them, has its own).
    pub params: crate::registry_output::Object,
    pub owner: JobOwner,
    /// The plugin the job was submitted through.
    #[serde(default)]
    pub via: Option<JobVia>,
    /// A plugin job's rights (only the plugin host sets them).
    #[serde(default)]
    pub rights: Option<JobRightsView>,
    /// The project's id.
    #[serde(default)]
    pub project_id: Option<String>,
    /// The library's id.
    #[serde(default)]
    pub library_id: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    pub priority: Priority,
    pub state: JobState,
    pub attempts: u32,
    pub max_attempts: u32,
    #[serde(default)]
    pub idem_key: Option<String>,
    #[serde(default)]
    pub dedupe_key: Option<String>,
    /// The latest progress of an unfinished job (in memory only).
    #[serde(default)]
    pub progress: Option<JobProgress>,
    /// What the job answered (`JobViewSchema.result` is `Schema.Unknown`: the kind's own
    /// result, e.g. `media.look`'s frames).
    #[serde(default)]
    pub result: Option<crate::registry_output::Object>,
    /// Why a job did not succeed (a `cancelled` one: `JOB_CANCELLED`).
    #[serde(default)]
    pub error: Option<JobError>,
    /// A batch kind's failed items.
    #[serde(default)]
    pub item_errors: Option<Vec<JobItemError>>,
    pub warm: bool,
    /// Milliseconds since the Unix epoch, as `startedAt`, `finishedAt` and `nextRunAt`.
    pub created_at: UnixMs,
    #[serde(default)]
    pub started_at: Option<UnixMs>,
    /// Set once the job ended (`succeeded`, `failed`, `cancelled`, `interrupted`).
    #[serde(default)]
    pub finished_at: Option<UnixMs>,
    /// When a retry is due.
    #[serde(default)]
    pub next_run_at: Option<UnixMs>,
}

/// A job's owner: the submitting principal's `{kind, id}`, or `system`'s (`JobOwnerSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JobOwner {
    pub kind: String,
    pub id: String,
}

/// The plugin a job was submitted through (`JobViaSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JobVia {
    pub plugin: String,
}

/// A job's priority (`PRIORITIES`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Priority {
    Interactive,
    Normal,
    Background,
}

/// A job's state (`JOB_STATES`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum JobState {
    Queued,
    Running,
    Paused,
    Succeeded,
    Failed,
    Cancelled,
    Interrupted,
}

/// A job's latest progress (`ProgressSchema`): `done` (of `total`) `unit`s, reported at
/// `updatedAt` (ms since the Unix epoch).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JobProgress {
    pub done: f64,
    #[serde(default)]
    pub total: Option<f64>,
    pub unit: ProgressUnit,
    #[serde(default)]
    pub phase: Option<String>,
    pub updated_at: UnixMs,
}

/// What a job's progress counts (`ProgressUnitSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum ProgressUnit {
    Bytes,
    Items,
    Frames,
    Seconds,
}

/// A job's (or an item's) error as answered: `{code, message, details, fix?, class?}`
/// (`FinErrorDataSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JobError {
    pub code: String,
    pub message: String,
    /// `FinErrorDataSchema.details`, an object (`{}` for a stored error without details): the
    /// code's own details, of any code a kind, a worker or a plugin fails with.
    pub details: crate::registry_output::Object,
    #[serde(default)]
    pub fix: Option<String>,
    /// The class the server stamps on the wire from its catalogue (`FinError.class`, #323 Task 3b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
}

/// One failed item of a batch job (`JobItemErrorSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JobItemError {
    pub item: String,
    pub error: JobError,
}
