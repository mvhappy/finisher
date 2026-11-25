//! `fin workspace ls` and `fin workspace gc` (plan 7G Task 11, Decisions 12 and 13; spec 7
//! §11.1): the agent workspace's files, and its garbage collection.
//!
//! - `ls [--session <id>|--all] [--registered|--unregistered]` answers `workspace.list`: a
//!   session's own folder and `shared/` by default (a person's whole workspace), each file with
//!   its size, modification time, session and `registered` (its content is placed and used on
//!   the project's main branch or the caller's); `unknown` marks a folder that is no session's
//!   of the project on this server (#731: `gc` never collects it).
//! - `gc [--session <id>] [--older <n>d|h|m]` lists first (`workspace.gc {dryRun}`). A person
//!   (or a credential with no session) only sees the list, with the fix `fin workspace gc --list
//!   <hash>`, which deletes exactly that list. An agent session asks the server to delete it at
//!   once (`{list}` alone: the list carries its scope); the server's built-in
//!   `builtin.workspace-gc` ask (#731, every principal that is no person) asks a person: the card shows the list (count, bytes, the first 50 paths and its hash) and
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
    /// Only files older than this (7d, 12h or 30m): raises each rule's age, never lowers it.
    #[arg(long, value_name = "dur")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older: Option<String>,
    /// Delete the list a person approved (the hash its card shows).
    #[arg(long, value_name = "hash")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
}

/// `--older` in ms: `<n>d`, `<n>h` or `<n>m` (the console's grammar too); anything else is `USAGE`.
pub fn older_ms(text: &str) -> Result<u64, CoreError> {
    let t = text.trim();
    let bad = || {
        usage(
            format!("--older {t:?} is not a duration with its unit"),
            json!({ "flag": "older", "value": t }),
            "use days, hours or minutes: --older 7d, --older 12h, --older 30m",
        )
    };
    let (n, unit) = [("d", 86_400_000.0), ("h", 3_600_000.0), ("m", 60_000.0)]
        .iter()
        .find_map(|(u, ms)| t.strip_suffix(u).map(|n| (n, *ms)))
        .ok_or_else(bad)?;
    // `<digits>[.<digits>]`, as the console reads it.
    let (int, frac) = n.split_once('.').unwrap_or((n, "1"));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !(digits(int) && digits(frac)) {
        return Err(bad());
    }
    let ms = n.parse::<f64>().map_err(|_| bad())? * unit;
    if !(ms.is_finite() && (0.0..=9.0e15).contains(&ms)) {
        return Err(bad());
    }
    Ok(ms.round() as u64)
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
    // The list: kept by its hash (`--list`), or made now with the scope asked for.
    let mut listing = Map::new();
    listing.insert("dryRun".into(), json!(true));
    if let Some(h) = &a.list {
        listing.insert("list".into(), json!({ "hash": h }));
    } else {
        if let Some(s) = &a.session {
            listing.insert("session".into(), json!(s));
        }
        if let Some(ms) = older {
            listing.insert("olderMs".into(), json!(ms));
        }
    }
    let mut listed = backend.project_call("workspace.gc", Value::Object(listing))?;
    // A removed session's folder left empty lists no file but is removed (#731 review).
    let nothing = listed["list"]["count"].as_u64() == Some(0)
        && listed["foldersTotal"].as_u64().unwrap_or(0) == 0;
    if g.dry_run || nothing {
        return Ok(listed);
    }
    let hash = listed["list"]["hash"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let again = format!("fin workspace gc --list {hash}");
    // A person (and a credential with no session, so no role rule to ask) sees the list before
    // anything is deleted: without `--list` it only lists (7G Task 11 review 10).
    if a.list.is_none() && crate::agent_session::session_state(backend)?.is_none() {
        listed["fix"] = json!(format!(
            "look at the list, then run {again} to delete exactly it"
        ));
        return Ok(listed);
    }
    // The deletion names only the list, which carries its scope (review 6): the repeat after
    // an approval is the same request as the card's.
    backend
        .project_call("workspace.gc", json!({ "list": listed["list"].clone() }))
        .map_err(|e| {
            if e.code != "APPROVAL_PENDING" {
                return e;
            }
            let fix = format!(
                "a person answers the card; once approved, run {again} to delete exactly that list"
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
    fn older_takes_days_hours_or_minutes_only() {
        assert_eq!(older_ms("7d").unwrap(), 7 * 86_400_000);
        assert_eq!(older_ms("12h").unwrap(), 12 * 3_600_000);
        assert_eq!(older_ms("30m").unwrap(), 30 * 60_000);
        assert_eq!(older_ms("1.5d").unwrap(), 36 * 3_600_000);
        // Re-review 4: a non-ASCII last character is USAGE, never a panic; one number grammar
        // with the console's (`<digits>[.<digits>]`).
        for bad in [
            "90s", "1:30", "7", "soon", "-1d", "d", "1e3d", "7é", "é", "1.d", ".5d", "1.2.3d", "",
        ] {
            assert_eq!(older_ms(bad).unwrap_err().code, "USAGE", "{bad}");
        }
    }
}
