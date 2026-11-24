//! `fin workspace ls` and `fin workspace gc` (plan 7G Task 11, Decisions 12 and 13; spec 7
//! §11.1): the agent workspace's files, and its garbage collection.
//!
//! - `ls [--session <id>|--all] [--registered|--unregistered]` answers `workspace.list`: a
//!   session's own folder and `shared/` by default (a person's whole workspace), each file with
//!   its size, modification time, session and `registered` (its content is placed and used on
//!   the project's main branch or the caller's).
//! - `gc [--session <id>] [--older <dur>]` lists first (`workspace.gc {dryRun}`), then asks the
//!   server to delete exactly that list. From an agent the role's `default.workspace-gc` rule
//!   asks a person: the card shows the list (count, bytes, the first 50 paths and its hash) and
//!   the answer is `APPROVAL_PENDING` (exit 8). Once a person approves, `fin workspace gc --list
//!   <hash>` deletes that very list (a file added since stays; one changed since is
//!   `skipped {reason: changed}`). `--dry-run` only lists. Not a project write: no `--idem-key`.
//!
//! Offline both are `SERVER_UNAVAILABLE`: the workspace and its records are the server's.

use clap::{Args, Subcommand};
use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::backend::Backend;
use crate::commands::Globals;
use crate::output::{unavailable, usage};

#[derive(Debug, Clone, Subcommand)]
pub enum WorkspaceCmd {
    /// The workspace's files: yours and shared/ by default.
    Ls(LsArgs),
    /// Delete what no edit needs (a person approves the list).
    Gc(GcArgs),
}

/// `fin workspace ls`.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LsArgs {
    /// One session's folder (its id).
    #[arg(long, value_name = "id")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The project's whole workspace.
    #[arg(long)]
    #[serde(default)]
    pub all: bool,
    /// Only files whose content is placed and used by the edit.
    #[arg(long)]
    #[serde(default)]
    pub registered: bool,
    /// Only files that are not.
    #[arg(long)]
    #[serde(default)]
    pub unregistered: bool,
}

/// `fin workspace gc`.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GcArgs {
    /// Only this ended session's files and its never-committed placements.
    #[arg(long, value_name = "id")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Only files older than this (7d, 12h, 30m, 90s, 1:30): raises each rule's age, never lowers it.
    #[arg(long, value_name = "dur")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older: Option<String>,
    /// Delete the list a person approved (the hash its card shows).
    #[arg(long, value_name = "hash")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
}

/// `--older` in ms: `<n>d`, `<n>h` or `<n>m`, else the time grammar (`90s`, `1:30`).
pub fn older_ms(text: &str) -> Result<u64, CoreError> {
    let t = text.trim();
    let unit = match t.chars().last() {
        Some('d') => Some(86_400_000.0),
        Some('h') => Some(3_600_000.0),
        Some('m') => Some(60_000.0),
        _ => None,
    };
    if let Some(unit) = unit
        && let Ok(n) = t[..t.len() - 1].parse::<f64>()
        && n.is_finite()
        && n >= 0.0
        && n * unit <= 9.0e15
    {
        return Ok((n * unit).round() as u64);
    }
    crate::durations::duration_ms("--older", t)
}

fn offline(op: &str) -> CoreError {
    unavailable(json!({ "mode": "offline", "operation": op }))
        .with_fix("the workspace is the server's: start finisherd and run it again")
}

pub fn run(backend: &dyn Backend, g: &Globals, cmd: &WorkspaceCmd) -> Result<Value, CoreError> {
    match cmd {
        WorkspaceCmd::Ls(a) => ls(backend, a),
        WorkspaceCmd::Gc(a) => gc(backend, g, a),
    }
}

fn ls(backend: &dyn Backend, a: &LsArgs) -> Result<Value, CoreError> {
    if a.session.is_some() && a.all {
        return Err(usage(
            "--session and --all name different folders",
            json!({ "command": "workspace.ls", "flags": ["session", "all"] }),
            "pass one of them: fin workspace ls --all",
        ));
    }
    if a.registered && a.unregistered {
        return Err(usage(
            "--registered and --unregistered leave nothing",
            json!({ "command": "workspace.ls", "flags": ["registered", "unregistered"] }),
            "pass one of them: fin workspace ls --unregistered",
        ));
    }
    if backend.dry_run_only() {
        return Err(offline("workspace.list"));
    }
    let mut p = Map::new();
    if let Some(s) = &a.session {
        p.insert("session".into(), json!(s));
    }
    if a.all {
        p.insert("all".into(), json!(true));
    }
    if a.registered || a.unregistered {
        p.insert("registered".into(), json!(a.registered));
    }
    backend.project_call("workspace.list", Value::Object(p))
}

fn gc(backend: &dyn Backend, g: &Globals, a: &GcArgs) -> Result<Value, CoreError> {
    let older = a.older.as_deref().map(older_ms).transpose()?;
    if backend.dry_run_only() {
        return Err(offline("workspace.gc"));
    }
    let mut p = Map::new();
    if let Some(s) = &a.session {
        p.insert("session".into(), json!(s));
    }
    if let Some(ms) = older {
        p.insert("olderMs".into(), json!(ms));
    }
    // The list: kept by its hash (`--list`), or made now.
    let mut listing = p.clone();
    listing.insert("dryRun".into(), json!(true));
    if let Some(h) = &a.list {
        listing.insert("list".into(), json!({ "hash": h }));
    }
    let listed = backend.project_call("workspace.gc", Value::Object(listing))?;
    if g.dry_run || listed["list"]["count"].as_u64() == Some(0) {
        return Ok(listed);
    }
    let hash = listed["list"]["hash"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    p.insert("list".into(), listed["list"].clone());
    backend
        .project_call("workspace.gc", Value::Object(p))
        .map_err(|e| {
            if e.code != "APPROVAL_PENDING" {
                return e;
            }
            let fix = format!(
                "a person answers the card; once approved, run fin workspace gc --list {hash} to delete exactly that list"
            );
            e.with_fix(fix)
        })
}

/// The declared outputs (arch D54).
#[path = "workspace_out.rs"]
pub mod out;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_takes_days_hours_minutes_and_the_time_grammar() {
        assert_eq!(older_ms("7d").unwrap(), 7 * 86_400_000);
        assert_eq!(older_ms("12h").unwrap(), 12 * 3_600_000);
        assert_eq!(older_ms("30m").unwrap(), 30 * 60_000);
        assert_eq!(older_ms("90s").unwrap(), 90_000);
        assert_eq!(older_ms("1:30").unwrap(), 90_000);
        assert_eq!(older_ms("1.5d").unwrap(), 36 * 3_600_000);
        assert_eq!(older_ms("soon").unwrap_err().code, "USAGE");
        assert_eq!(older_ms("-1d").unwrap_err().code, "USAGE");
    }
}
