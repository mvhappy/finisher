//! `fin plugin file ls [<id>]` and `fin plugin file run <name> …` (plan 8L Task 7, fc §3.11): the
//! file commands of enabled plugins. A file command is a registry command (`plugin:<id>/<name>`,
//! the namespace of the plugin's `commands`) served by `plugin.file.list` and `plugin.file.run`:
//! - an import reads a file on the server (`--from`, relative to the project folder or absolute)
//!   and commits what its plugin returns as a command's transaction is committed (`--dry-run`
//!   plans it only);
//! - an export writes files into the shared exports folder (`--out <dir>`: a folder of your own);
//! - the command's own arguments follow `--`, mapped as `fin @<id> <command>`'s are
//!   (`--offset-ms 500`, `--args-json '{…}'`).
//!
//! `fin` shapes the command line from the server's list (asked on each run); the server checks
//! every name, argument and path itself.

use std::time::Duration;

use clap::{Args, Subcommand};
use fin_core::CoreError;
use fin_plugin_api::manifest::FileDirection;
use fin_plugin_api::protocol::{PluginFileInfo, PluginFileList, PluginFileRunRequest};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::plugin_args::{map_args, usage_args};
use super::plugin_cmd::{RUN_SLACK_S, long_call_of, lost};
use super::{Globals, target_branch};
use crate::backend::Backend;
use crate::output::{internal, usage};

#[derive(Debug, Clone, Subcommand)]
pub enum FileCmd {
    Ls(LsArgs),
    Run(RunArgs),
}

/// The file commands this principal can run, of one plugin or all.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LsArgs {
    #[arg(value_name = "id")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// Runs a file command on the project and branch (`main` by default).
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunArgs {
    /// The registry name, `plugin:<id>/<command>`, as `plugin file ls` lists it.
    #[arg(value_name = "name")]
    pub name: String,
    /// An import's file: a path on the server, relative to the project folder or absolute
    /// (an agent's only under its workspace). Required for an import.
    #[arg(long, value_name = "path")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// An export's folder for its files (yours; an agent's go to the shared exports folder).
    #[arg(long, value_name = "dir")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// The command's own flags after `--` (`--offset-ms 500`, `--args-json '{…}'`).
    #[arg(last = true, value_name = "flags")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

/// What `plugin file ls` and `plugin file run` print.
pub mod out {
    use super::*;
    use crate::commands::plugin::out::ArgsSchema;

    /// `plugin file ls [<id>]`: the list as the server answers it, each with its usage line.
    #[derive(Debug, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct LsOutput {
        pub digest: String,
        pub commands: Vec<Entry>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub plugin: Option<String>,
    }

    /// One file command as `fin` shows it: fin-plugin-api's `PluginFileInfo` and its usage line.
    #[derive(Debug, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub struct Entry {
        /// The registry name, `plugin:<id>/<command>`.
        pub name: String,
        /// The id of the enabled plugin that serves it (`@<pub>/<name>`), and its `version`.
        pub plugin: String,
        pub version: String,
        pub command: String,
        pub synopsis: String,
        /// A message key in the plugin's `en` catalogue.
        pub title: String,
        pub direction: FileDirection,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub accepts: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub produces: Vec<String>,
        pub timeout_s: u16,
        pub args: ArgsSchema,
    }
}

/// The id part of `<id>@<version>`.
fn id_of(plugin: &str) -> &str {
    match plugin.get(1..).and_then(|r| r.rfind('@')) {
        Some(at) => &plugin[..at + 1],
        None => plugin,
    }
}

/// `plugin.file.list`.
fn fetch(backend: &dyn Backend) -> Result<PluginFileList, CoreError> {
    let value = backend.server_call("plugin.file.list", json!({}))?;
    serde_json::from_value(value.clone())
        .map_err(|e| crate::error_bounds::undecodable("plugin.file.list", e, &value))
}

fn synopsis(c: &PluginFileInfo) -> String {
    let words = format!("fin plugin file run {}", c.name);
    let io = match c.direction {
        FileDirection::Export => " [--out <dir>]",
        _ => " --from <path>",
    };
    let args = usage_args(c.args.as_value());
    if args.is_empty() {
        format!("{words}{io}")
    } else {
        format!("{words}{io} -- {args}")
    }
}

fn entry(c: &PluginFileInfo) -> Value {
    let id = id_of(&c.plugin);
    let version = c.plugin.get(id.len() + 1..).unwrap_or_default();
    let mut v = json!({
        "name": c.name, "plugin": id, "version": version, "command": c.command,
        "synopsis": synopsis(c), "title": c.title, "direction": c.direction,
        "timeoutS": c.timeout_s, "args": c.args,
    });
    if !c.accepts.is_empty() {
        v["accepts"] = json!(c.accepts);
    }
    if !c.produces.is_empty() {
        v["produces"] = json!(c.produces);
    }
    v
}

/// `fin plugin file ls [<id>]`.
pub fn ls(backend: &dyn Backend, a: &LsArgs) -> Result<Value, CoreError> {
    let list = fetch(backend)?;
    let chosen: Vec<Value> = list
        .commands
        .iter()
        .filter(|c| a.id.as_deref().is_none_or(|i| id_of(&c.plugin) == i))
        .map(entry)
        .collect();
    if let Some(i) = &a.id
        && chosen.is_empty()
    {
        return Err(CoreError::new(
            "PLUGIN_NOT_FOUND",
            format!("no enabled plugin {i} serves file commands"),
        )
        .with_details(json!({ "id": i }))
        .with_fix("run fin plugin file ls for every file command you can run"));
    }
    let mut doc = json!({ "digest": list.digest, "commands": chosen });
    if let Some(i) = &a.id {
        doc["plugin"] = json!(i);
    }
    Ok(doc)
}

fn misuse(message: String, flag: &str, fix: &str) -> CoreError {
    usage(message, json!({ "flag": flag }), fix)
}

/// `fin plugin file run <name> …`.
pub fn run(backend: &dyn Backend, g: &Globals, a: &RunArgs) -> Result<Value, CoreError> {
    let list = fetch(backend)?;
    let Some(info) = list.commands.iter().find(|c| c.name == a.name) else {
        let names: Vec<&str> = list.commands.iter().map(|c| c.name.as_str()).collect();
        return Err(CoreError::new(
            "PLUGIN_NOT_FOUND",
            format!("there is no file command {}", a.name),
        )
        .with_details(json!({ "name": a.name, "available": names }))
        .with_fix("run fin plugin file ls for every file command you can run"));
    };
    let import = info.direction == FileDirection::Import;
    match (import, &a.from, &a.out) {
        (true, None, _) => {
            return Err(misuse(
                format!(
                    "{} is an import: it needs --from <path>, the file it reads",
                    a.name
                ),
                "from",
                "name a file on the server, relative to the project folder or absolute",
            ));
        }
        (true, _, Some(_)) => {
            return Err(misuse(
                format!("{} is an import: --out is for an export", a.name),
                "out",
                "leave --out out",
            ));
        }
        (false, Some(_), _) => {
            return Err(misuse(
                format!("{} is not an import: --from is for an import", a.name),
                "from",
                "leave --from out",
            ));
        }
        _ => {}
    }
    if g.dry_run && !import {
        return Err(misuse(
            format!("{} is not an import: only an import has a dry run", a.name),
            "dry-run",
            "an export writes files and a dry run would write none; leave --dry-run out",
        ));
    }
    let args = map_args(&info.name, info.args.as_value(), &a.args)?;
    let project_id = backend.project_id()?;
    let branch = target_branch(backend, g)?;
    let req = PluginFileRunRequest {
        project_id,
        branch: Some(branch),
        name: info.name.clone(),
        args,
        from: a.from.clone(),
        out: a.out.clone(),
        dry_run: (g.dry_run && import).then_some(true),
    };
    let payload = serde_json::to_value(&req)
        .map_err(|e| internal(format!("cannot encode the run: {e}"), json!({})))?;
    // The command may take its whole timeout: a connection of its own, waiting that long.
    let wait = Duration::from_secs(u64::from(info.timeout_s) + RUN_SLACK_S);
    match long_call_of(backend, "plugin.file.run", payload, wait) {
        Ok(v) => Ok(v),
        Err(f) => Err(lost(f, &info.name, import, g.dry_run)),
    }
}
