//! `fin project create|open|list|status|takeover|verify|rebuild|compact|recover|acknowledge`
//! (`fin project set`, an edit, is `project_set.rs`).
//! All need the server, except `create --dry-run` (validated locally) and `rebuild` while no
//! server runs (done in-process). `open` only registers the folder (or, `--id`, the folder the
//! server recorded for a listed project, arch D50) with the server: it is not a write, so
//! `--dry-run` does not apply to it; nor does it to the storage commands, which never change
//! the edit history. `list` reads the server's project index (`project.list`, #341).

use clap::{Args, Subcommand};
use fin_core::{CoreError, Rational, frame_duration, new_project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Globals;
use crate::backend::Backend;
use crate::paths;

#[derive(Debug, Clone, Subcommand)]
pub enum ProjectCmd {
    Create(CreateArgs),
    Open(OpenArgs),
    List(NoArgs),
    Status(NoArgs),
    Takeover(TakeoverArgs),
    Verify(NoArgs),
    Rebuild(NoArgs),
    Compact(NoArgs),
    Recover(RecoverArgs),
    Acknowledge(AcknowledgeArgs),
    /// An edit, taken as a write (`project_set.rs`).
    Set(super::project_set::SetArgs),
}

/// No input besides the global flags.
#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

/// List the groups of set-aside records; make recovered branches of them (`--create`) and read
/// segment files moved out of the folder into the quarantine first (`--import`).
#[derive(Debug, Clone, Default, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecoverArgs {
    /// Make a `recovered-*` branch of one group (its 12-hex id) or of every recoverable one
    /// (`all`). Without it the groups are only listed.
    #[arg(long, value_name = "group|all")]
    #[serde(default)]
    pub create: Option<String>,
    /// A folder of `.fseg` files moved out of the project folder (a forked or conflicted
    /// chain), read into the quarantine before listing.
    #[arg(long, value_name = "dir")]
    #[serde(default)]
    pub import: Option<String>,
    /// Stop listing and counting one group that cannot be recovered (its `problems` say so)
    /// on this server; its records stay in the quarantine.
    #[arg(long, value_name = "group")]
    #[serde(default)]
    pub dismiss: Option<String>,
}

/// Take a branch's lease over from a server that stopped: the global `--branch` (an id, a name
/// or `<name>#<id>`), default `main` (not `fin try`'s default branch).
#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TakeoverArgs {
    /// Say the other server really is stopped: needed on sync folders, which never take over
    /// on their own.
    #[arg(long)]
    #[serde(default)]
    pub confirm: bool,
}

/// Stop `fin project status` warning about a rewind or an incomplete salvage you have dealt
/// with. Exactly one of --rewind and --salvage.
#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AcknowledgeArgs {
    /// The generation a rewind started (the REWOUND / SPLIT_BRAIN_SUSPECTED warning's
    /// `details.generation`).
    #[arg(
        long,
        value_name = "n",
        conflicts_with = "salvage",
        required_unless_present = "salvage"
    )]
    #[serde(default)]
    pub rewind: Option<u64>,
    /// The kept database copy of a SALVAGE_INCOMPLETE warning (`details.copy`).
    #[arg(long, value_name = "copy")]
    #[serde(default)]
    pub salvage: Option<String>,
}

/// Create a project folder with a video track t1 and an audio track t2.
#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateArgs {
    /// Folder to create the project in.
    #[arg(value_name = "dir")]
    pub dir: String,
    /// Project name.
    #[arg(long, value_name = "s")]
    pub name: String,
    /// Timeline frame rate in frames per second, as an integer or rational ("30", "30000/1001").
    #[arg(long, value_name = "fps", default_value = "30")]
    #[serde(default)]
    pub rate: Option<String>,
}

/// Open an existing project folder, or a listed project by its id: registers it with the
/// server. Exactly one of <dir> and --id. Not a write, so --dry-run does not apply (it is
/// accepted and ignored).
#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenArgs {
    /// Project folder.
    #[arg(
        value_name = "dir",
        required_unless_present = "id",
        conflicts_with = "id"
    )]
    #[serde(default)]
    pub dir: Option<String>,
    /// A project's id (`fin project list`): opens the folder this server recorded for it.
    #[arg(long, value_name = "projectId", conflicts_with = "relocate")]
    #[serde(default)]
    pub id: Option<String>,
    /// The project now lives here, although the folder it was recorded at cannot be reached
    /// (PROJECT_ORIGINAL_UNREACHABLE). Only when you know it moved: a copy opened this way
    /// takes the original's place on this server.
    #[arg(long)]
    #[serde(default)]
    pub relocate: bool,
}

pub fn create(
    backend: &dyn Backend,
    globals: &Globals,
    a: &CreateArgs,
) -> Result<Value, CoreError> {
    let rate_input = a.rate.as_deref().unwrap_or("30");
    let rate: Rational = rate_input.parse().map_err(|mut e: CoreError| {
        // A rational in another form than its canonical one keeps the fix naming that form.
        let canonical = e.details.get("canonical").cloned();
        e.details = json!({ "input": rate_input, "field": "rate" });
        match canonical {
            Some(c) => e.details["canonical"] = c,
            None => {
                e.fix = Some("give the rate as frames per second: 30, 25, 24000/1001".to_string())
            }
        }
        e
    })?;
    frame_duration(rate)?;
    fin_store::validate_name(&a.name)?;
    let idem = match globals.idem_key.as_deref() {
        Some(key) if key.trim().is_empty() => {
            return Err(crate::output::usage(
                "--idem-key must not be empty",
                json!({ "field": "idem-key" }),
                "pass a non-empty key",
            ));
        }
        key => key,
    };
    let dir = paths::resolve_checked_str(&a.dir)?;
    let resolved = json!({ "dir": dir.display().to_string(), "name": a.name, "rate": rate });
    if globals.dry_run || backend.dry_run_only() {
        let project = new_project("$project".to_string(), a.name.clone(), rate)?;
        return Ok(
            json!({ "kind": "planned", "dryRun": true, "project": project, "resolved": resolved }),
        );
    }
    // With a key, a create whose answer was lost (timeout, dropped connection) is sent once
    // more: the server answers a retry with the project the first one made.
    let project = match backend.create_project(&dir, &a.name, rate, idem) {
        Err(e) if idem.is_some() && crate::client::IN_FLIGHT_CODES.contains(&e.code.as_str()) => {
            backend.create_project(&dir, &a.name, rate, idem)?
        }
        other => other?,
    };
    Ok(json!({ "kind": "created", "project": project, "resolved": resolved }))
}

pub fn open(backend: &dyn Backend, a: &OpenArgs) -> Result<Value, CoreError> {
    let dir = match (&a.dir, &a.id) {
        (Some(dir), None) => dir,
        (None, Some(id)) if !a.relocate => {
            let project = backend.server_call("project.open", json!({ "projectId": id }))?;
            return Ok(json!({ "project": project, "resolved": { "projectId": id } }));
        }
        _ => {
            return Err(crate::output::usage(
                "give exactly one of <dir> and --id (--relocate only with <dir>)",
                json!({ "field": "dir" }),
                "fin project open <dir> [--relocate] | fin project open --id <projectId>",
            ));
        }
    };
    let dir = paths::resolve_checked_str(dir)?;
    let project = backend.open_project(&dir, a.relocate)?;
    Ok(json!({ "project": project, "resolved": { "dir": dir.display().to_string() } }))
}

/// `fin project list`'s answer: the server's `project.list` (arch D50, #341).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListOutput {
    /// Newest first; only the projects the caller reaches.
    pub projects: Vec<ListEntry>,
}

/// One project the server knows.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ListEntry {
    pub project_id: String,
    /// From its `finisher.project.json`, else the last one recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Open on this server now.
    pub open: bool,
    /// Its folder still holds it (an open one always does).
    pub available: bool,
    /// When it was last opened, in ms since the epoch.
    pub last_opened_at: crate::registry_output::UnixMs,
    /// The server's folder for it (a local-server convenience; a server may leave it out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
}

/// `fin project list`: the projects the server knows (`project.list`), from any folder.
pub fn list(backend: &dyn Backend) -> Result<Value, CoreError> {
    backend.server_call("project.list", json!({}))
}

/// `VERIFY_FAILED` (exit 3): `details.failed` names the failed checks.
fn verify_failed(report: Value) -> CoreError {
    let failed: Vec<Value> = report["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["ok"] == json!(false))
        .map(|c| c["name"].clone())
        .collect();
    let names: Vec<&str> = failed.iter().filter_map(Value::as_str).collect();
    CoreError::new(
        "VERIFY_FAILED",
        format!("the project failed verification: {}", names.join(", ")),
    )
    .with_details(json!({ "report": report, "failed": failed }))
    .with_fix("fin project rebuild rebuilds the database from the folder; if segment files are damaged, restore them from a backup first (the report names them)")
}

/// `fin project recover`: the report, less the written records (`written` counts them) so a
/// recovery of many records stays one screen; every other field is passed through as is.
fn recover(backend: &dyn Backend, g: &Globals, a: &RecoverArgs) -> Result<Value, CoreError> {
    let mut fields = json!({});
    if let Some(create) = &a.create {
        fields["create"] = json!(create);
    }
    if let Some(dir) = &a.import {
        fields["importDir"] = json!(paths::resolve_checked_str(dir)?.display().to_string());
    }
    if let Some(group) = &a.dismiss {
        fields["dismiss"] = json!(group);
    }
    let args = json!({ "create": a.create, "import": a.import, "dismiss": a.dismiss });
    let req = super::history::Req {
        tag: "project.recover",
        cmd: "project.recover",
        args,
        fields,
        hashed: false,
        group: true,
    };
    let mut report = super::history::send(backend, g, req)?;
    if let Some(map) = report.as_object_mut() {
        let written = map.remove("committed");
        map.insert(
            "written".into(),
            json!(
                written
                    .as_ref()
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len)
            ),
        );
    }
    Ok(report)
}

/// The branch `fin project takeover` takes the lease of (spec 4 §4.9.3 "Takeover"): the global
/// `--branch` resolved to its id (`BRANCH_AMBIGUOUS`, `BRANCH_NOT_FOUND` as elsewhere, before
/// anything is taken over), else `main`. A lease is the server's, not the person's: the
/// `fin try` default branch (`fin-config.json`) does not apply.
fn takeover_branch(backend: &dyn Backend, g: &Globals) -> Result<String, CoreError> {
    let Some(r) = g.branch.as_deref() else {
        return Ok(fin_core::branch::MAIN.to_string());
    };
    let view = super::branch::find(&super::branch::list(backend, true)?, r)?;
    Ok(view["id"].as_str().unwrap_or(r).to_string())
}

/// The storage commands (`status` … `acknowledge`). `create` and `open` are handled above.
pub fn storage(backend: &dyn Backend, g: &Globals, cmd: &ProjectCmd) -> Result<Value, CoreError> {
    let call = |tag: &str, payload: Value| backend.project_call(tag, payload);
    Ok(match cmd {
        ProjectCmd::Status(_) => json!({ "projectStatus": call("project.status", json!({}))? }),
        ProjectCmd::Takeover(a) => {
            let branch = takeover_branch(backend, g)?;
            let payload = json!({ "confirm": a.confirm, "branch": branch });
            json!({ "projectStatus": call("project.takeover", payload)? })
        }
        ProjectCmd::Verify(_) => {
            let report = call("project.verify", json!({}))?;
            if report["ok"] == json!(false) {
                return Err(verify_failed(report));
            }
            json!({ "report": report })
        }
        ProjectCmd::Rebuild(_) => {
            let (report, offline) = backend.rebuild()?;
            json!({ "report": report, "offline": offline })
        }
        ProjectCmd::Compact(_) => json!({ "report": call("project.compact", json!({}))? }),
        ProjectCmd::Recover(a) => recover(backend, g, a)?,
        ProjectCmd::Acknowledge(a) => match (&a.rewind, &a.salvage) {
            (Some(n), None) => {
                let branch = super::target_branch(backend, g)?;
                call(
                    "project.acknowledgeRewind",
                    json!({ "branch": branch, "generation": n }),
                )?
            }
            (None, Some(copy)) => call("project.acknowledgeSalvage", json!({ "copy": copy }))?,
            _ => {
                return Err(crate::output::usage(
                    "give exactly one of --rewind <n> and --salvage <copy>",
                    json!({ "field": "rewind" }),
                    "fin project acknowledge --rewind <n> [--branch <b>] | --salvage <copy>",
                ));
            }
        },
        ProjectCmd::Create(_) | ProjectCmd::Open(_) | ProjectCmd::List(_) => {
            unreachable!("handled by create/open/list")
        }
        ProjectCmd::Set(_) => unreachable!("a write: taken by Write::from_cmd"),
    })
}

/// The declared outputs (arch D54, #325).
#[path = "project_out.rs"]
pub mod out;

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
