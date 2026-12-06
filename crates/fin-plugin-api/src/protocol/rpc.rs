//! The client RPCs of plugin commands (spec §3.8, sp8b Task 9): `plugin.commands` lists the
//! commands a caller can run, `plugin.command.run` runs one. The host builds the job, commits a
//! returned transaction under the invoker with `Tx.via`, and answers [`PluginCommandRunResult`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schema_subset::SchemaSubset;

/// One command as `plugin.commands` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginCommandInfo {
    /// The registry name, `plugin:<id>/<command>` (the name 7B's command rules match).
    pub name: String,
    /// `<id>@<version>` of the enabled plugin that serves it.
    pub plugin: String,
    /// The command's name in its manifest.
    pub command: String,
    /// A message key in the plugin's `en` catalogue.
    pub title: String,
    pub args: SchemaSubset,
    /// Whether it returns a transaction (running it needs `project.write`).
    pub writes: bool,
    /// Its timeout in seconds (the manifest's, 10 when absent, at most 60).
    pub timeout_s: u16,
    /// The manifest's old names of the command (#550), bare: a live one runs it with a
    /// `deprecated` notice, a retired one answers `COMMAND_RETIRED` (#727). Omitted when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<crate::manifest::CommandAlias>,
}

/// `plugin.commands`: `digest` is the BLAKE3 of the canonical JSON of `commands`, so a client
/// caches the list per server and digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginCommandList {
    pub digest: String,
    pub commands: Vec<PluginCommandInfo>,
}

/// `plugin.command.run`'s request: the ordinary path of the console, agents and `fin`. It never
/// carries an action reference, gesture inputs or a confirmation token (`deny_unknown_fields`
/// refuses them): a surface write is `plugin.ui.act` (plan 8K Task 10).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginCommandRunRequest {
    pub project_id: String,
    /// A branch name, id or `name#id`; `main` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// `plugin:<id>/<command>`.
    pub name: String,
    #[serde(default)]
    pub args: Value,
    /// Validate the returned transaction against the snapshot the plugin saw; commit nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<bool>,
    /// The rev the invoker last read on the branch (arch D41): a person's `fin` sends its own;
    /// for an `agent` or `mcp` invoker the server uses the cursor it keeps and ignores this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_rev: Option<u64>,
    /// The generation `seenRev` was read at (#690), judged as a `tx.commit`'s: a person's `fin`
    /// sends its file cursor's own; without one the server takes the pinned snapshot's. Ignored
    /// with an `agent` or `mcp` invoker's `seenRev`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_generation: Option<SeenGeneration>,
    /// What the caller's editor shows (arch D50), handed to the plugin with the run
    /// ([`CommandRun::client_context`](super::CommandRun)). Context only: it names no target, and
    /// a surface write never sends one here (its record holds the viewer's, plan 8K Task 10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_context: Option<super::ClientContext>,
}

/// A branch generation as `plugin.command.run`'s `seenGeneration` carries it: the database's
/// incarnation and the branch's rewind count in it (fin-store's `Generation`, read alike: a
/// key it does not know is left out).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeenGeneration {
    pub incarnation: String,
    pub n: u64,
}

/// What became of a command run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CommandOutcome {
    /// The transaction was committed on the revision the plugin saw.
    Accepted,
    /// The branch had moved on: fin-core rebased the transaction and committed it.
    Rebased,
    /// fin-core refused it (`CONFLICT`): nothing was committed; `ops` are what was proposed.
    Conflict,
    /// The command returned data, a dry run validated its transaction, or the transaction had
    /// no ops (a no-op: nothing was committed).
    Data,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginCommandRunResult {
    pub outcome: CommandOutcome,
    /// The committed transaction's id (accepted, rebased).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    /// The committed revision; for a dry run, a conflict or a transaction with no ops, the
    /// revision the plugin saw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
    /// A data command's value: as the plugin returned it to a person; path-scrubbed for an agent
    /// caller (`agent`, `mcp`, or any caller from an agent's process; spec fc §6.3 M2), and absent
    /// when it was larger than the inline limit (16 KiB of scrubbed JSON), `spilled` or
    /// `truncated` then standing for it (M3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    /// An agent caller's scrubbed `data` over the inline limit, written to its session's
    /// workspace (M3): the file, relative to the workspace, and its size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spilled: Option<SpilledData>,
    /// An agent caller's scrubbed `data` over the inline limit with no session workspace to
    /// spill it to (an MCP client, a credential with no session) or a full one: always `true`,
    /// `bytes` its size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The size in bytes of the `truncated` data's scrubbed JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The proposed ops (dry run, conflict, a transaction with no ops: `[]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ops: Option<Vec<fin_core::Op>>,
    /// A dry run: nothing was committed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<bool>,
    /// A conflict's `CONFLICT` details as fin-store gave them (arch D41, #634): `seen` for a write
    /// judged from its `seenRev`, `conflicts` each naming the record that refused it (`since`),
    /// so `fin plugin run` names the other author as an edit's refusal does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
    /// The host's notice when the call named the command by a live alias (#727, arch D54, as
    /// `fin`'s own answers say it): the spelling used and the current name. Never the plugin's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<CommandDeprecated>,
}

/// `data` spilled to the caller's session workspace (spec fc §6.3 M3, 8J Task 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpilledData {
    /// The file, relative to the session's workspace (`plugin-data/<command>-<job>.json`).
    pub file: String,
    /// Its size in bytes.
    pub bytes: u64,
}

/// A live alias's notice (`deprecated: {command, use}`, `fin`'s shape): `command` the full
/// spelling the call used, `use` the command's current full name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommandDeprecated {
    /// The spelling the call used.
    pub command: String,
    /// The command's current name.
    #[serde(rename = "use")]
    pub use_name: String,
}
