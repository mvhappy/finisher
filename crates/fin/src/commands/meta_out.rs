//! The `meta` group's answers (arch D54 outputs, #325 Task 4a): `fin help` and `fin whoami`,
//! as [`crate::map`], [`super::schema`], [`super::plugin_cmd`] and [`super::whoami`] build
//! them.
//!
//! `fin schema` and `fin schema param` stay untyped (`tests/data/untyped-outputs.txt`):
//! `fin schema <alias>` answers JSON Schema's own `deprecated: true` at the top level, which
//! the output envelope reads as arch D54's `deprecated` notice (`{command, use}`) and refuses.
//! `fin schema param` runs under its own row, `schema.param`, so a declaration there will be
//! checked (#571).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::commands::plugin::out::{CommandEntry, CommandsSource};

/// `fin help`: the map (no topic), a group's or one command's entries, or (`fin help
/// @<pub>/<name>`) a plugin's commands; `kind` says which (#571 items 5 and 31).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HelpOutput {
    Map(Box<MapOutput>),
    Group(HelpGroup),
    Plugin(PluginHelp),
}

/// The one-screen map: what `fin` is, its groups, each group's commands as typed after `fin`,
/// and the conventions an agent needs, each a line of text (`writeHelp`: a write's answer,
/// `errorHelp`: an error's, `pluginsHelp`: how to call a plugin, `moreHelp`: where to read on).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapOutput {
    pub fin: String,
    pub groups: Vec<String>,
    /// `<group>: <invocation>, <invocation>…`.
    pub commands: Vec<String>,
    /// How a command is called (`usage` is an agent's token use elsewhere, #571).
    pub synopsis: String,
    pub globals: Vec<String>,
    pub time: String,
    pub modes: String,
    pub write_help: String,
    pub error_help: String,
    pub exit: String,
    pub plugins_help: String,
    pub more_help: String,
}

/// `fin help <group>` (each command of the group) or `fin help <command>` (that one).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HelpGroup {
    pub group: String,
    pub commands: Vec<HelpEntry>,
}

/// A command's usage line, summary, whether it writes and mutates, its input schema and the
/// arguments that name a client-side file (`argKinds`, `path`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HelpEntry {
    pub name: String,
    /// Its usage line (`synopsis`, #571: `usage` is an agent's token use elsewhere).
    pub synopsis: String,
    pub summary: String,
    pub write: bool,
    pub mutates: bool,
    /// The input JSON Schema (`fin schema <cmd>`; `inputSchema`, #571: `input` is a token count).
    pub input_schema: Value,
    #[serde(default)]
    pub arg_kinds: Option<BTreeMap<String, String>>,
}

/// `fin help @<pub>/<name>`: the plugin's commands as `fin plugin commands <id>` lists them
/// (the same answer, with `plugin` always named).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginHelp {
    pub digest: String,
    pub source: CommandsSource,
    pub commands: Vec<CommandEntry>,
    pub plugin: String,
}

/// `fin whoami`: the principal this fin proves as (the server's, or `anonymous` without a
/// credential); `retried` when the handshake needed its one retry (`keyStale`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WhoamiOutput {
    pub principal: Principal,
    #[serde(default)]
    pub retried: Option<String>,
}

/// A principal (`@finisher/contracts`' `PrincipalSchema`): `kind` (`human`, `agent`, `mcp`,
/// `local`, `console`, `anonymous`, …), its scopes and the projects and branches it may reach.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Principal {
    pub kind: String,
    pub id: String,
    pub scopes: Vec<String>,
    /// Project ids; `["*"]` is every one.
    pub projects: Vec<String>,
    /// Branch ids; `["*"]` is every one.
    pub branches: Vec<String>,
    pub human: bool,
    /// The person this principal is (arch D53): `owner` on `local`, `console` and a device;
    /// absent on every other kind. `subjectId` (#571: `subject` is what a review is about).
    #[serde(default, rename = "subjectId", skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
}
