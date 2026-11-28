//! `fin asset add|move|remove|reprobe`: for `add` the server probes the file (any asset kind:
//! media, image, SVG, dotLottie template, font or LUT; with `--matte` a video file as a `matte`,
//! schema 7), then the probe result is committed as `asset.add` of that kind; `move` files an asset in a bin (or at the top level), `remove`
//! takes an unused one off the project (`ASSET_IN_USE` lists its users); `reprobe` has the
//! server probe a media asset's unchanged file again and commit `asset.reprobe` (schema 5:
//! display size, rotation, pixel aspect), with `--deep` after a decode-level probe. `update`
//! (plan 7G Task 10, OD3) points an asset at another file, same id (`asset.update`, schema 8).
//! `add` and `update` pre-check the file's size against `limits.json` (`ASSET_TOO_LARGE` with no
//! round trip) and ask the server to place a workspace file into `assets/` (`asset.probe
//! {place}`: the asset records the placed copy); a file the user owns is linked where it lies.
//! Arch D40 (plan arch-schema9): `hash` has the server hash an asset's file whole now (Task 11:
//! its `media.hash` job commits `asset.hash`; `--wait` has the server wait for the hash to be
//! recorded, so no access to its job is needed), `relink` has it convert a `legacy` asset
//! (schema 8's path) to a root (Task 15: one `asset.update`). `refresh` (6E Task 28) is
//! `asset_refresh.rs`: a person confirms the refresh of a file that changed on disk.

use clap::{Args, Subcommand};
use fin_core::{AssetMove, CoreError, Op};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::history::{Req, send_flagged};
use super::{Builder, Globals, target_branch};
use crate::backend::Backend;
use crate::output::unavailable;
use crate::paths;

#[derive(Debug, Clone, Subcommand)]
pub enum AssetCmd {
    Add(AddArgs),
    Update(super::asset_update::UpdateArgs),
    Move(MoveArgs),
    Remove(RemoveArgs),
    Reprobe(ReprobeArgs),
    Hash(HashArgs),
    Relink(RelinkArgs),
    Refresh(super::asset_refresh::RefreshArgs),
    Ls(super::inspect::AssetLsArgs),
}

impl AssetCmd {
    /// The commands the server carries out ([`served`]); the others are `Write`s or reads.
    pub fn served(&self) -> bool {
        match self {
            AssetCmd::Reprobe(_)
            | AssetCmd::Hash(_)
            | AssetCmd::Relink(_)
            | AssetCmd::Refresh(_) => true,
            AssetCmd::Add(_) | AssetCmd::Update(_) | AssetCmd::Move(_) | AssetCmd::Remove(_) => {
                false
            }
            AssetCmd::Ls(_) => false,
        }
    }
}

/// `fin asset reprobe|hash|relink|refresh`: what the server carries out.
pub fn served(backend: &dyn Backend, g: &Globals, cmd: &AssetCmd) -> Result<Value, CoreError> {
    match cmd {
        AssetCmd::Reprobe(a) => reprobe(backend, g, a),
        AssetCmd::Hash(a) => hash(backend, g, a),
        AssetCmd::Relink(a) => relink(backend, g, a),
        AssetCmd::Refresh(a) => super::asset_refresh::run(backend, g, a),
        _ => Err(crate::output::internal(
            "not a served asset command",
            json!({}),
        )),
    }
}

/// The asset edits that are not probes (`fin asset move|remove`).
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum AssetEdit {
    Move(MoveArgs),
    Remove(RemoveArgs),
}

/// Put an asset in a bin, or at the top level without `bin`.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveArgs {
    #[arg(value_name = "aN")]
    pub asset: String,
    #[arg(long, value_name = "bN")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bin: Option<String>,
}

/// Take an asset no item, effect or font pin uses off the project.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveArgs {
    #[arg(value_name = "aN")]
    pub asset: String,
}

pub fn edit_name(cmd: &AssetEdit) -> &'static str {
    match cmd {
        AssetEdit::Move(_) => "asset.move",
        AssetEdit::Remove(_) => "asset.remove",
    }
}

pub fn plan_edit(b: &mut Builder<'_>, cmd: &AssetEdit) -> Result<Value, CoreError> {
    match cmd {
        AssetEdit::Move(a) => {
            b.push(Op::AssetMove(AssetMove {
                asset: a.asset.clone(),
                bin: a.bin.clone(),
            }))?;
            Ok(json!({ "asset": a.asset, "bin": a.bin }))
        }
        AssetEdit::Remove(a) => {
            b.push(Op::AssetRemove {
                id: a.asset.clone(),
            })?;
            Ok(json!({ "asset": a.asset }))
        }
    }
}

/// Probe a file (video, audio, image, SVG, dotLottie, font or .cube LUT) and add it to the
/// project as an asset of the kind its bytes show, or with `--matte` a video file as a matte.
#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddArgs {
    /// File path; `~` expands to the home directory and relative paths resolve against the
    /// working directory. The resolved absolute path is echoed and stored.
    #[arg(value_name = "path")]
    pub path: String,
    /// Add a video file as a `matte` asset (its luma masks an item; audio ignored). A file
    /// with no video stream is refused.
    #[arg(long)]
    #[serde(default)]
    pub matte: bool,
}

pub fn plan_add(b: &mut Builder<'_>, a: &AddArgs, placeholder: &str) -> Result<Value, CoreError> {
    let probed = probe_file(b, &a.path, a.matte)?;
    let resolved = resolved_of(&probed);
    b.push(probed.into_asset_add(placeholder.to_string())?.into())?;
    Ok(resolved)
}

/// The server's probe of the file `path` names, for an add or update on the builder's branch
/// (an SVG's text must use fonts that branch pins): confined like a typed path under an agent
/// credential (a `batch` line's too, 14c), its size pre-checked (`limits.rs`), a workspace file
/// placed into `assets/` by the server.
pub(super) fn probe_file(
    b: &Builder<'_>,
    path: &str,
    matte: bool,
) -> Result<crate::probed::Probed, CoreError> {
    crate::agent_paths::check(path, b.project.as_deref())?;
    let path = paths::resolve_checked_str(path)?;
    let project = crate::limits::project_of(
        b.project.as_deref(),
        crate::agent_paths::session_project_dir(),
    );
    crate::limits::precheck(&path, project.as_deref())?;
    b.backend.probe_on(&path, matte, b.branch())
}

/// The echo of a probe: the file's path (the placed copy's, relative to the project folder, for
/// a placed one), its kind, length and `location` (the root and path the record names, schema
/// 9), and `placed`.
pub(crate) fn resolved_of(probed: &crate::probed::Probed) -> Value {
    let mut resolved = json!({ "path": probed.path, "kind": probed.kind });
    if let Some(l) = &probed.location {
        resolved["location"] = json!(l);
    }
    if let Some(d) = probed.duration {
        resolved["duration"] = json!(d);
    }
    if let Some(p) = &probed.placed {
        resolved["placed"] = json!(p);
    }
    resolved
}

/// `asset.add`'s command input for `argsHash` (`commands::input`): the file the path names
/// (`paths::named_file`: canonical, the same once the file is gone; the same words from
/// another directory name another file).
/// It binds the path, not the file's bytes (sub-project 4 §3.11, #610).
pub(super) fn add_input(a: &AddArgs) -> Value {
    let path = paths::named_file(&a.path);
    let mut args = json!({ "path": path.display().to_string() });
    if a.matte {
        args["matte"] = json!(true);
    }
    args
}

/// Probe a media asset's file again (unchanged, else ASSET_CHANGED) and record its streams:
/// display size, rotation and pixel aspect included.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReprobeArgs {
    #[arg(value_name = "aN")]
    pub asset: String,
    /// Decode its first frame first (`media.probeDeep`); an asset this machine cannot decode
    /// is CODEC_UNAVAILABLE and nothing is committed.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deep: bool,
}

/// `fin asset reprobe`: the server probes and commits (`asset.reprobe`); `{asset, video?,
/// audio?, deep?, rev, txId}`, `unchanged: true` with the head's `rev` when the streams are
/// already recorded, or `dryRun: true`; neither of those commits.
pub fn reprobe(backend: &dyn Backend, g: &Globals, a: &ReprobeArgs) -> Result<Value, CoreError> {
    if backend.dry_run_only() {
        return Err(
            unavailable(json!({ "mode": "offline", "operation": "asset.reprobe" })).with_fix(
                "fin asset reprobe probes on the server: start finisherd and run it again",
            ),
        );
    }
    let branch = target_branch(backend, g)?;
    let mut fields = json!({ "branch": branch, "asset": a.asset });
    if a.deep {
        fields["deep"] = json!(true);
    }
    let (r, dry) = send_flagged(
        backend,
        g,
        Req {
            tag: "asset.reprobe",
            cmd: "asset.reprobe",
            args: fields.clone(),
            fields,
            hashed: true,
            group: false,
        },
    )?;
    let mut doc = r;
    // The outcome's tag (#571): the plan, the head left as it was, or the commit.
    let kind = if dry {
        doc["dryRun"] = json!(true);
        "planned"
    } else if doc["unchanged"] == json!(true) {
        "unchanged"
    } else {
        "committed"
    };
    if let Some(m) = doc.as_object_mut() {
        m.insert("kind".into(), json!(kind));
    }
    Ok(doc)
}

/// Hash an asset's file whole now (the server's `media.hash` job commits it as `asset.hash`):
/// what a bundle export or a cloud upload waits for (`ASSET_HASH_MISSING`).
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HashArgs {
    #[arg(value_name = "aN")]
    pub asset: String,
    /// Wait for the hash to be recorded (at most fin's wait; run it again to wait longer).
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wait: bool,
}

/// `fin asset hash`: `{asset, job}` (the job hashing it), or `{asset, contentHash, unchanged:
/// true}` when the record already holds the hash; with `--wait`, `{asset, contentHash, job?}` once
/// the server recorded it (the server waits: its job is its own, review B2), or why it did not.
pub fn hash(backend: &dyn Backend, g: &Globals, a: &HashArgs) -> Result<Value, CoreError> {
    if backend.dry_run_only() {
        return Err(
            unavailable(json!({ "mode": "offline", "operation": "asset.hash" }))
                .with_fix("the server hashes asset files: start finisherd and run it again"),
        );
    }
    let branch = target_branch(backend, g)?;
    let req = json!({ "branch": branch, "asset": a.asset });
    if !a.wait {
        return backend.project_call("asset.hash", req);
    }
    super::bounded::waiting(backend, "asset.hash", req).map_err(|mut e| {
        if e.code == "WAIT_TIMEOUT" {
            e.fix = Some(format!(
                "the hash keeps being read: fin asset hash {} --wait again waits for the same job",
                crate::follow::quote(&a.asset)
            ));
        }
        e
    })
}

/// Convert a `legacy` asset (a schema-8 project's path) to a root the server chooses, as the
/// server does at open: the file must be where it was, unchanged.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RelinkArgs {
    #[arg(value_name = "aN")]
    pub asset: String,
}

/// `fin asset relink`: `{asset, relinked: true, location, fingerprint, rev, txId}`, or `{asset,
/// unchanged: true}` for an asset that is not `legacy`.
pub fn relink(backend: &dyn Backend, g: &Globals, a: &RelinkArgs) -> Result<Value, CoreError> {
    if backend.dry_run_only() {
        return Err(
            unavailable(json!({ "mode": "offline", "operation": "asset.relink" }))
                .with_fix("the server relinks assets: start finisherd and run it again"),
        );
    }
    let branch = target_branch(backend, g)?;
    backend.project_call(
        "asset.relink",
        json!({ "branch": branch, "asset": a.asset }),
    )
}
