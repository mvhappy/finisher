//! The inputs of a `media.matteEncode` (6D Task 17, Decision 22), following `asset_job.rs`:
//!
//! - `Engine::matte_source`: what a producer must make for a source asset (its frame count and
//!   display size), read from the branch head and the source's file.
//! - `Engine::prepare_matte_job`: `in/table.bin`, the source's sample table (so the matte
//!   worker never opens the source), and the staged chunks of a finished producer, each checked
//!   and copied into `in/` one at a time (`matte_stage.rs`).
//! - `place_content_once`: the finished matte into the project's `assets/`, write-once, named
//!   by its BLAKE3.
//!
//! The source is looked up as every job's original is (`locate.rs`: `ORIGINALS_MISSING
//! {reason}` when it is refused or not there), must still be the file the model names
//! (`ASSET_CHANGED {reason: fingerprint}`, or `changed` for one reached through a link) and
//! start at 0 or later (`ASSET_TYPE_UNSUPPORTED {reason: negativeStart}`). Nothing here is
//! mapped, and the staged chunks are the host's own copies (the producer exited before they
//! were staged: spec §3.4).

use std::path::{Path, PathBuf};

use fin_core::{AssetKind, CoreError, Project};
use fin_media::SampleTable;
use fin_media::jobs::MatteEncodeParams;
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::Serialize;
use serde_json::json;

use super::matte_stage::{check_start, stage_inputs};
use super::roots::{self, Roots};
use crate::engine::{Engine, Shared, with_store};
use crate::{encode, guarded, reject};

/// What `matteSource` resolves to.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    rev: u64,
    fingerprint: String,
    /// The source's presented frames: one alpha frame each.
    frames: u32,
    /// The display size the alpha frames follow (pl §10.3: display-oriented frames).
    width: u32,
    height: u32,
}

/// What `prepareMatteJob` resolves to.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Prepared {
    rev: u64,
    fingerprint: String,
    frames: u32,
    chunks: u32,
}

/// The source asset at `branch`'s head: its revision, the model's asset and its file's table,
/// the file found under `roots` (the project folder the store's, [`Roots::in_store`]).
fn source_of(
    store: &Shared,
    roots: &Roots,
    branch: &str,
    asset: &str,
) -> Result<(u64, Project, SampleTable)> {
    let (rev, project, roots) = with_store(store, |s| {
        let (rev, project) = s.snapshot(branch).map_err(reject)?;
        Ok((rev, project, roots.clone().in_store(s.project_dir())))
    })?;
    let roots = &roots;
    let a = project.assets.get(asset).ok_or_else(|| {
        reject(
            CoreError::new("ASSET_NOT_FOUND", format!("no asset {asset} on {branch}"))
                .with_details(json!({ "asset": asset, "branch": branch })),
        )
    })?;
    if a.kind != AssetKind::Media || a.video.is_none() {
        return Err(reject(
            CoreError::new(
                "ASSET_TYPE_UNSUPPORTED",
                format!("asset {asset} is not a video asset"),
            )
            .with_details(json!({ "asset": asset, "kind": a.kind }))
            .with_fix("make a matte for a video asset"),
        ));
    }
    // The one lookup of an original (`locate.rs`, 6E Task 7b): a stored path that escapes the
    // project folder, a link on a relative path, a folder whose listing is not local or (for a
    // path reached through links) a file whose fingerprint is not the model's is refused here,
    // as a look's or a render's manifest refuses it.
    let path = match super::materialise::original_here(roots, &a.location, &a.fingerprint) {
        Ok(o) => PathBuf::from(o.path),
        Err(Some(reason)) if reason == super::locate::CHANGED => {
            return Err(reject(
                CoreError::new(
                    "ASSET_CHANGED",
                    format!("the file of asset {asset} changed since it was added"),
                )
                .with_details(json!({ "asset": asset, "reason": reason }))
                .with_fix("relink the asset to its file, then make the matte again"),
            ));
        }
        Err(reason) => {
            let reason = reason.unwrap_or("missing");
            return Err(reject(
                CoreError::new(
                    "ORIGINALS_MISSING",
                    format!("the file of asset {asset} cannot be read ({reason})"),
                )
                .with_details(json!({ "asset": asset, "reason": reason }))
                .with_fix(if reason == super::locate::UNMAPPED {
                    "map the asset's library or linked folder on this server, then make the matte again"
                } else {
                    "put the asset's file back where the project expects it, then make the matte again"
                }),
            ));
        }
    };
    let (fingerprint, same, table) =
        fin_probe::video_table(&path, &a.fingerprint).map_err(reject)?;
    if !same {
        return Err(reject(
            CoreError::new(
                "ASSET_CHANGED",
                format!("the file of asset {asset} changed since it was added"),
            )
            .with_details(json!({
                "asset": asset, "reason": "fingerprint",
                "expected": a.fingerprint, "actual": fingerprint,
            }))
            .with_fix("relink the asset to its file, then make the matte again"),
        ));
    }
    check_start(asset, &table).map_err(reject)?;
    Ok((rev, project, table))
}

fn matte_source(store: &Shared, roots: &Roots, branch: &str, asset: &str) -> Result<String> {
    let (rev, project, table) = source_of(store, roots, branch, asset)?;
    let a = &project.assets[asset];
    let v = a.video.as_ref().expect("checked by source_of");
    let display = v
        .display
        .map_or((v.width, v.height), |d| (d.width, d.height));
    encode(&Source {
        rev,
        fingerprint: a.fingerprint.clone(),
        frames: u32::try_from(table.len()).unwrap_or(u32::MAX),
        width: display.0,
        height: display.1,
    })
}

fn prepare(
    store: &Shared,
    roots: &Roots,
    branch: &str,
    p: &MatteEncodeParams,
    staged: &Path,
    dir: &Path,
) -> Result<String> {
    p.check().map_err(reject)?;
    let (rev, project, table) = source_of(store, roots, branch, &p.source)?;
    if p.frames as usize > table.len() {
        return Err(reject(
            CoreError::new(
                "JOB_INPUT_INVALID",
                format!(
                    "{} alpha frames for a source of {} frames",
                    p.frames,
                    table.len()
                ),
            )
            .with_details(json!({
                "reason": "framesOverSource", "frames": p.frames, "sourceFrames": table.len(),
            })),
        ));
    }
    let chunks = stage_inputs(&table, p, staged, dir).map_err(reject)?;
    encode(&Prepared {
        rev,
        fingerprint: project.assets[&p.source].fingerprint.clone(),
        frames: p.frames,
        chunks,
    })
}

#[napi]
impl Engine {
    /// The frames and display size a matte of video asset `source` on `branch` must have:
    /// `{rev, fingerprint, frames, width, height}` JSON, its file found under `roots` (the
    /// `Roots` JSON, `media/roots.ts` `rootsOf`). Rejects `INVALID_REQUEST {field: roots}`,
    /// `ASSET_NOT_FOUND`, `ASSET_TYPE_UNSUPPORTED` (not a video asset, or `reason:
    /// negativeStart`), `ASSET_CHANGED`, `ORIGINALS_MISSING {reason}` (`unmapped` included) and
    /// the probe's errors.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn matte_source<'e>(
        &self,
        env: &'e Env,
        roots: String,
        branch: String,
        source: String,
    ) -> Result<Object<'e>> {
        let store = self.inner.clone();
        self.offload(env, move || {
            let roots = roots::parse(&roots).map_err(reject)?;
            matte_source(&store, &roots, &branch, &source)
        })
    }

    /// Writes `table.bin` and the chunks staged in `stagedDir` into `inputDir` (the job's `in/`,
    /// which must exist) for a `media.matteEncode` with `paramsJson`, and resolves to `{rev,
    /// fingerprint, frames, chunks}` JSON, the source found under `roots` as `matteSource` finds
    /// it. Rejects as `matteSource`, `JOB_PARAMS_INVALID` and
    /// `MEDIA_LIMIT` for the shape, `JOB_INPUT_INVALID {reason: framesOverSource | header}` and
    /// `SHM_REFUSED` (`truncated`, or the checked open's) for a staged chunk (named
    /// `staged/<name>` with its `producer`).
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn prepare_matte_job<'e>(
        &self,
        env: &'e Env,
        roots: String,
        branch: String,
        params_json: String,
        staged_dir: String,
        input_dir: String,
    ) -> Result<Object<'e>> {
        let store = self.inner.clone();
        self.offload(env, move || {
            let p: MatteEncodeParams = serde_json::from_str(&params_json).map_err(|e| {
                reject(CoreError::new("JOB_PARAMS_INVALID", format!("params: {e}")))
            })?;
            let roots = roots::parse(&roots).map_err(reject)?;
            prepare(
                &store,
                &roots,
                &branch,
                &p,
                Path::new(&staged_dir),
                Path::new(&input_dir),
            )
        })
    }
}

/// [`fin_store::fsio::place_content_once`] on the libuv pool.
pub struct PlaceTask {
    from: PathBuf,
    dir: PathBuf,
    prefix: String,
    ext: String,
}

impl Task for PlaceTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        let (from, dir) = (&self.from, &self.dir);
        guarded(
            || {
                let placed =
                    fin_store::fsio::place_content_once(from, dir, &self.prefix, &self.ext)
                        .map_err(|e| {
                            let at = json!({ "path": dir.to_string_lossy() });
                            reject(match e.kind() {
                        std::io::ErrorKind::InvalidData => CoreError::new(
                            "CONFLICT",
                            e.to_string(),
                        )
                        .with_details(
                            json!({ "path": dir.to_string_lossy(), "reason": "contentMismatch" }),
                        ),
                        std::io::ErrorKind::InvalidInput => {
                            CoreError::new("INVALID_REQUEST", e.to_string()).with_details(at)
                        }
                        _ => CoreError::new("IO_ERROR", format!("{}: {e}", dir.display()))
                            .with_details(at),
                    })
                        })?;
                encode(&json!({ "name": placed.name, "created": placed.created }))
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, placed: String) -> Result<String> {
        Ok(placed)
    }
}

/// Moves the host's own finished, synced file `from` into `dir` (one volume) as
/// `<prefix><BLAKE3 of its bytes><ext>`, never replacing a file (6D Task 17: a matte into
/// `assets/`): fin-store's write-once chain (SMB, exFAT and sync folders included; its last
/// fallback is write-once because the name is the content's), then `dir` fsynced. Resolves
/// `{name, created}` JSON: `created` false when the same bytes were already there (`from` left
/// in place). Rejects `CONFLICT {reason: contentMismatch}` (a file under the name holds other
/// bytes), `INVALID_REQUEST` (a prefix or extension that is not plain), `IO_ERROR {path}`.
#[napi(catch_unwind)]
pub fn place_content_once(
    from: String,
    dir: String,
    prefix: String,
    ext: String,
) -> AsyncTask<PlaceTask> {
    AsyncTask::new(PlaceTask {
        from: from.into(),
        dir: dir.into(),
        prefix,
        ext,
    })
}
