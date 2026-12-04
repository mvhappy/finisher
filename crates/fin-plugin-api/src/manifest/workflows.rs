//! The `workflows` contribution (fc §3.9, §4.7, §6.4; plan 8L Decisions 9, 10, 13): a named,
//! declarative sequence of server-side commands with typed parameters, closed JSON expressions,
//! and optional human-enabled triggers. Behaviour-changing content (never auto-updated);
//! consumable once the host announces `kind:workflows` (plan 8L Task 14).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol::HookEvent;
use crate::schema_subset::SchemaSubset;
use crate::workflow::OutputIdKind;
use crate::workflow::expr::WorkflowExpr;

/// The most steps one workflow may declare (fc §6.4).
pub const MAX_WORKFLOW_STEPS: usize = 32;
/// The most declared typed-id outputs one plugin command may list (plan 8L Decision 10).
pub const MAX_COMMAND_OUTPUTS: usize = 32;

/// One declared typed-id output of a plugin command (`commands[].outputs[]`, fc §3.9, plan 8L
/// Decision 10): read from the command's returned `data` at RFC 6901 JSON pointer `pointer`,
/// then resolved and reach-checked by the server before flowing into later workflow steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandOutput {
    /// `[a-z][a-zA-Z0-9_-]{0,63}`, unique within the command.
    pub name: String,
    /// Typed id kind (`branch | item | asset | job`) that the value at `pointer` must resolve to.
    pub id: OutputIdKind,
    /// RFC 6901 JSON pointer into the command's `data` (e.g. `"/clipId"`, or `""` for the root when `data` is a bare id).
    pub pointer: String,
}

/// What happens when a workflow step fails (`on.fail`, default `stop`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowFailPolicy {
    /// Stop the workflow run immediately and report `WORKFLOW_STEP_FAILED` (default).
    #[default]
    Stop,
    /// Record the step failure and continue to the next step.
    Continue,
}

/// Step error-handling options (`steps[].on`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowStepOn {
    #[serde(default)]
    pub fail: WorkflowFailPolicy,
}

/// One step of a workflow: a server-side kernel command or one of the same plugin's `commands`,
/// with arguments in the closed JSON expression form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowStep {
    /// Server-side kernel command id or `plugin:<same id>/<command>`.
    pub run: String,
    /// Arguments keyed by name; each value is a closed [`WorkflowExpr`].
    #[serde(default)]
    pub args: BTreeMap<String, WorkflowExpr>,
    /// Failure handling (`on.fail: stop | continue`); absent means `stop`.
    #[serde(
        default,
        deserialize_with = "super::ui::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "WorkflowStepOn")]
    pub on: Option<WorkflowStepOn>,
}

impl WorkflowStep {
    /// The effective failure policy (`stop` when `on` is absent).
    pub fn fail_policy(&self) -> WorkflowFailPolicy {
        self.on.map_or(WorkflowFailPolicy::Stop, |o| o.fail)
    }
}

/// Which branch a triggered workflow run branches from (plan 8L Decision 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowTriggerBase {
    /// The event's branch when it carries one, else `main` (default).
    #[default]
    Event,
    /// Always `main`'s head at trigger time, ignoring the event's branch.
    Main,
}

/// One trigger on a workflow (`triggers[]`, fc §3.9, Decision 13): human-enabled per project,
/// pinned with `{id, sha256}`, running on a new branch under `local:automation`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowTrigger {
    /// Event that fires the workflow (`JobDone`, `BranchReady`, or `PostRender`).
    pub event: HookEvent,
    /// Optional equality filter on server-resolved event fields (e.g. `{"kind": "media.proxy"}`).
    #[serde(
        rename = "match",
        default,
        deserialize_with = "super::ui::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "BTreeMap<String, Value>")]
    pub r#match: Option<BTreeMap<String, Value>>,
    /// Base branch policy (`event` default, or `main`; Decision 13).
    #[serde(
        default,
        deserialize_with = "super::ui::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "WorkflowTriggerBase")]
    pub base: Option<WorkflowTriggerBase>,
}

impl WorkflowTrigger {
    /// The effective base policy (`event` when `base` is absent).
    pub fn effective_base(&self) -> WorkflowTriggerBase {
        self.base.unwrap_or(WorkflowTriggerBase::Event)
    }
}

/// One declarative workflow contribution (`contributes.workflows[]`, fc §3.9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowContribution {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
    pub name: String,
    /// A message key in the `en` catalogue.
    pub title: String,
    // Parameter schema in the argument schema subset (plain comment for schemars).
    pub params: SchemaSubset,
    /// Ordered sequence of 1 to 32 steps.
    pub steps: Vec<WorkflowStep>,
    /// Optional automation triggers (human-enabled per project).
    #[serde(
        default,
        deserialize_with = "super::ui::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<WorkflowTrigger>")]
    pub triggers: Option<Vec<WorkflowTrigger>>,
}
