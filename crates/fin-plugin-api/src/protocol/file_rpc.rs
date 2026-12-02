//! The client RPCs of file commands (plan 8L Task 7, Decision 1): `plugin.file.list` lists the
//! file commands a caller can run and `plugin.file.run` runs one. A file command is a registry
//! command (`plugin:<id>/<name>`, the namespace of the plugin's `commands`) served by its own RPC:
//! an import commits what its plugin returns as a command's transaction is committed, an export
//! places its files under the exports folder, and a publish (Task 10) sends a finished export.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::file::FilePlaced;
use super::rpc::CommandOutcome;
use crate::manifest::FileDirection;
use crate::schema_subset::SchemaSubset;

/// One file command as `plugin.file.list` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginFileInfo {
    /// The registry name, `plugin:<id>/<command>`.
    pub name: String,
    /// `<id>@<version>` of the enabled plugin that serves it.
    pub plugin: String,
    /// The command's name in its manifest.
    pub command: String,
    /// A message key in the plugin's `en` catalogue.
    pub title: String,
    pub direction: FileDirection,
    /// The media types an import (or publish) takes; omitted for an export.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepts: Vec<String>,
    /// The media types an export makes; omitted for an import (or publish).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub produces: Vec<String>,
    pub args: SchemaSubset,
    /// Its timeout in seconds (the manifest's, 600 when absent, at most 3,600).
    pub timeout_s: u16,
}

/// `plugin.file.list`: `digest` is the BLAKE3 of the canonical JSON of `commands`, so a client
/// caches the list per server and digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginFileList {
    pub digest: String,
    pub commands: Vec<PluginFileInfo>,
}

/// `plugin.file.run`'s request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginFileRunRequest {
    pub project_id: String,
    /// A branch name, id or `name#id`; `main` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// `plugin:<id>/<command>`.
    pub name: String,
    #[serde(default)]
    pub args: Value,
    /// An import's file: a location on the server (relative to the project folder or absolute;
    /// an agent's only under its workspace). Required for an import, refused for an export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// An export's folder for its files (a person's; absolute or relative to the project
    /// folder); the shared exports folder when absent. Refused for an import. Naming one
    /// takes `project.write`, as `media.render`'s `out` does; an export without `out` needs
    /// `project.read` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// An import: validate the returned transaction against the snapshot the plugin saw and
    /// commit nothing. `true` is refused for an export, which has no dry run; `false` is the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<bool>,
}

/// An import's commit as `plugin.file.run` answers it: a command run's answer less what only a
/// command's data and a conflict carry (a conflict is the error `CONFLICT`, with the store's
/// details).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginFileImported {
    /// `accepted` (committed on the revision the plugin saw), `rebased` (the branch had moved
    /// on and fin-core rebased it), or `data` (a dry run validated its transaction, or the
    /// transaction had no ops: nothing was committed).
    pub outcome: CommandOutcome,
    /// The committed transaction's id: the job's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    /// The committed revision; for a dry run or an empty transaction, the revision the plugin saw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
    /// The proposed ops (a dry run, an empty transaction: `[]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("x-stored" = true))]
    pub ops: Option<Vec<fin_core::Op>>,
    /// A dry run: nothing was committed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<bool>,
}

/// What a file command's run answered, by direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "direction",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PluginFileRunResult {
    /// An import's commit.
    Import { result: PluginFileImported },
    /// An export's files as placed, in the plugin's order.
    Export { files: Vec<FilePlaced> },
}
