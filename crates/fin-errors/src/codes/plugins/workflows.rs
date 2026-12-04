//! The details of workflows' error codes and status warnings (fc §3.9, §9; plan 8L Task 11):
//! rows of the plugins feature, raised by the workflow runner, enablement store, and triggers
//! (Tasks 13–16).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Details;

/// `WORKFLOW_UNKNOWN` (fc §3.9, §9; plan 8L Task 11, Task 14): no installed, enabled pack defines
/// the requested workflow.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkflowUnknown {
    /// Qualified workflow id (`@publisher/name:<workflow>`), when given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Workflow name as requested, when given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
}

impl Details for WorkflowUnknown {
    const CODE: &'static str = "WORKFLOW_UNKNOWN";
}

/// `WORKFLOW_STEP_FAILED` (fc §3.9, §9; plan 8L Task 11, Task 13): step `step` (0-based index)
/// of a workflow failed with underlying error `code` (e.g. `APPROVAL_REQUIRED`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkflowStepFailed {
    /// 0-based index of the step that failed.
    pub step: u32,
    /// Underlying error code returned by the step.
    pub code: String,
    /// Command name of the step that failed, when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

impl Details for WorkflowStepFailed {
    const CODE: &'static str = "WORKFLOW_STEP_FAILED";
}

/// `WORKFLOW_NOT_ENABLED` (fc §3.9, §9; plan 8L Task 11, Tasks 14–16): a workflow trigger is not
/// enabled in the project, or cannot run because the enabler lost rights (`reason: enabler`) or
/// read reach on the base (`reason: baseReach`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkflowNotEnabled {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for WorkflowNotEnabled {
    const CODE: &'static str = "WORKFLOW_NOT_ENABLED";
}

/// `WORKFLOW_CHANGED` (a status warning, fc §3.9, §9; plan 8L Task 11, Task 14): the enabled
/// workflow `id` no longer matches its pinned content hash, so its triggers stopped firing until
/// a person enables it again.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkflowChanged {
    /// Qualified workflow id whose content changed from its pin.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

impl Details for WorkflowChanged {
    const CODE: &'static str = "WORKFLOW_CHANGED";
}
