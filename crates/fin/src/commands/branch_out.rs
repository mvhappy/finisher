//! The `branch` and `try` groups' answers (arch D54 outputs, #325 Task 4a), as
//! [`super::branch`] and [`super::try_cmd`] build them. A branch is fin-store's
//! [`BranchView`], as `branch.list` sends it.

use fin_store::wire::BranchView;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::commands::log::out::MergeSummary;

/// `fin branch new` and `fin try`: the `branch` record on the parent, and the new branch
/// (`branchInfo`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchNewOutput {
    pub rev: u64,
    pub tx_id: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
    pub branch_info: BranchView,
}

/// `fin branch ls`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchLsOutput {
    pub branches: Vec<BranchView>,
}

/// `fin branch default`: the default branch (`null`: `main`); `branchInfo` when one was set
/// outside an agent session.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchDefaultOutput {
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub default: Option<String>,
    #[serde(default)]
    pub branch_info: Option<BranchView>,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

/// `fin try keep`: the merge into the branch the try came from, and the default now.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TryKeepOutput {
    pub merge: MergeSummary,
    pub switched_to: String,
    /// The default stayed elsewhere (it had moved off the try).
    #[serde(default)]
    pub default_kept: Option<bool>,
}

/// `fin try drop`: the archive record and the archived branch, or (`cleared`) a try branch
/// that no longer exists forgotten; `kind` says which (#571).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum TryDropOutput {
    Archived(TryArchived),
    Cleared(TryCleared),
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TryArchived {
    pub rev: u64,
    pub tx_id: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
    pub branch_info: BranchView,
    pub switched_to: String,
    #[serde(default)]
    pub default_kept: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TryCleared {
    pub cleared: String,
    pub switched_to: String,
    #[serde(default)]
    pub default_kept: Option<bool>,
}
