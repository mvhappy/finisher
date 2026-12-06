//! The `project` group's answers (arch D54 outputs, #325 Task 4a), as [`super::project`]
//! builds them. The storage reports are the store's own, passed on as sent: `fin-store`'s
//! `ProjectStatusView`, `VerifyReport`, `RebuildReport` and `CompactReport` take unknown keys,
//! so they stay `Value`; a recover's `BranchView`, `RecoverGroup` and `SkippedFile` refuse
//! them, so they are those types.

use fin_core::Rational;
use fin_store::wire::{BranchView, RecoverGroup, SkippedFile};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `fin project create`: the project made, or (`--dry-run`) the one it would make; `kind`
/// says which (#571).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum CreateOutput {
    Created(Created),
    Planned(Box<Planned>),
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Created {
    pub project: ProjectRef,
    pub resolved: CreateResolved,
}

/// The new project's model (`fin_core::Project`, its id `$project`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Planned {
    pub dry_run: bool,
    #[schemars(extend("x-stored" = true))]
    pub project: fin_core::Project,
    pub resolved: CreateResolved,
}

/// The folder (absolute), name and rate created with.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateResolved {
    pub dir: String,
    pub name: String,
    pub rate: Rational,
}

/// A project the server holds, at its main branch's rev.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectRef {
    pub project_id: String,
    pub rev: u64,
}

/// `fin project open`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenOutput {
    pub project: ProjectRef,
    pub resolved: OpenResolved,
}

/// The folder opened, or (`--id`) the project id the server opened (#341): one object with
/// the one that applies (no union to tag, #571).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenResolved {
    #[serde(default)]
    pub dir: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
}

/// `fin project status` and `fin project takeover`: the project's storage status
/// (`ProjectStatusView`: the leases by branch and the beat, the project's read-only reason,
/// branches with their own, export, quarantine, warnings, …),
/// as `projectStatus` (#571: `status` is a state's name).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatusOutput {
    pub project_status: fin_store::wire::ProjectStatusView,
}

/// `fin project verify` (`VerifyReport`, every check passed) and `fin project compact`
/// (`CompactReport`): fin-store's report as the server sends it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportOutput<R> {
    pub report: R,
}

/// `fin project rebuild`: the `RebuildReport`; `offline` when it ran in-process (no server).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RebuildOutput {
    pub report: fin_store::RebuildReport,
    pub offline: bool,
}

/// `fin project recover`: fin-store's `RecoverReport` less its written records (`written`
/// counts them).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecoverOutput {
    /// The groups of set-aside records as found.
    pub groups: Vec<RecoverGroup>,
    pub created: Vec<BranchView>,
    pub written: usize,
    pub imported: usize,
    pub skipped_files: Vec<SkippedFile>,
    pub dismissed: usize,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub manual: Option<String>,
    pub dry_run: bool,
}

/// `fin project acknowledge`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AcknowledgeOutput {
    pub acknowledged: bool,
}
