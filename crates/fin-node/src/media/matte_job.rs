//! The inputs of a `media.matteEncode` (6D Task 17, Decision 22), following `asset_job.rs`:
//!
//! - `Engine::matte_source`: what a producer must make for a source asset (its frame count and
//!   display size), read from the branch head and the source's file.
//! - `Engine::prepare_matte_job`: `in/table.bin`, the source's sample table (so the matte
//!   worker never opens the source), and the staged chunks of a finished producer, each checked
//!   (`fin-shm`'s checked open: no link, one link, at most its size; then its header against the
//!   shape, `JOB_INPUT_INVALID {reason: header}`, and its size, `SHM_REFUSED {reason: truncated}`) and copied into `in/` with `fin_shm::write_input`, one at a time.
//!
//! The source must still be the file the model names (`ASSET_CHANGED {reason: fingerprint}`).
//! Nothing here is mapped, and the staged chunks are the host's own copies (the producer exited
//! before they were staged: spec §3.4).

use std::io::Read;
use std::path::{Path, PathBuf};

use fin_core::{AssetKind, CoreError, Project};
use fin_media::jobs::{AlphaChunkHeader, MatteEncodeParams, chunk_file, chunk_header};
use fin_media::{SampleTable, table_bin};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::Serialize;
use serde_json::json;

use super::inputs;
use crate::engine::{Engine, Shared, with_store};
use crate::{encode, reject};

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

/// The source asset at `branch`'s head: its revision, the model's asset and its file's table.
fn source_of(store: &Shared, branch: &str, asset: &str) -> Result<(u64, Project, SampleTable)> {
    let (rev, project, project_dir) = with_store(store, |s| {
        let (rev, project) = s.snapshot(branch).map_err(reject)?;
        Ok((rev, project, s.project_dir().to_path_buf()))
    })?;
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
    let path = inputs::resolve(&project_dir, &a.path);
    let (fingerprint, table) = fin_probe::video_table(&path).map_err(reject)?;
    if fingerprint != a.fingerprint {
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
    Ok((rev, project, table))
}

fn matte_source(store: &Shared, branch: &str, asset: &str) -> Result<String> {
    let (rev, project, table) = source_of(store, branch, asset)?;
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

fn invalid_chunk(name: &str, reason: &str, message: String) -> CoreError {
    CoreError::new("JOB_INPUT_INVALID", message)
        .with_details(json!({ "file": format!("in/{name}"), "reason": reason }))
}

/// Staged chunk `k`, checked against the shape (module docs).
fn read_chunk(
    staged: &Path,
    k: u32,
    want: &AlphaChunkHeader,
) -> std::result::Result<Vec<u8>, CoreError> {
    let name = chunk_file(k);
    let file = fin_shm::checked_open(&staged.join(&name), want.file_bytes())?;
    let mut bytes = Vec::with_capacity(want.file_bytes() as usize);
    file.take(want.file_bytes())
        .read_to_end(&mut bytes)
        .map_err(|e| invalid_chunk(&name, "io", format!("{name}: {e}")))?;
    if AlphaChunkHeader::decode(&bytes) != Some(*want) {
        return Err(invalid_chunk(
            &name,
            "header",
            format!("{name}: not the chunk of frames {}…", want.first),
        ));
    }
    if bytes.len() as u64 != want.file_bytes() {
        return Err(CoreError::new(
            fin_shm::SHM_REFUSED,
            format!("{name}: {} bytes of {}", bytes.len(), want.file_bytes()),
        )
        .with_details(json!({ "file": format!("in/{name}"), "reason": "truncated" })));
    }
    Ok(bytes)
}

fn prepare(
    store: &Shared,
    branch: &str,
    p: &MatteEncodeParams,
    staged: &Path,
    dir: &Path,
) -> Result<String> {
    p.check().map_err(reject)?;
    let (rev, project, table) = source_of(store, branch, &p.source)?;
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
    // The host's own links above the job directory are resolved once, as `write_json` does.
    let dir: PathBuf = match (dir.parent(), dir.file_name()) {
        (Some(job), Some(last)) => fin_shm::JobDir::resolve(job)
            .map_err(reject)?
            .root
            .join(last),
        _ => dir.to_path_buf(),
    };
    fin_shm::write_input(&dir, "table.bin", &table_bin::encode(&table)).map_err(reject)?;
    let names = p.chunk_names();
    for k in 0..names.len() as u32 {
        let bytes = read_chunk(staged, k, &chunk_header(k, p.frames, p.size())).map_err(reject)?;
        fin_shm::write_input(&dir, &chunk_file(k), &bytes).map_err(reject)?;
    }
    encode(&Prepared {
        rev,
        fingerprint: project.assets[&p.source].fingerprint.clone(),
        frames: p.frames,
        chunks: names.len() as u32,
    })
}

#[napi]
impl Engine {
    /// The frames and display size a matte of video asset `source` on `branch` must have:
    /// `{rev, fingerprint, frames, width, height}` JSON. Rejects `ASSET_NOT_FOUND`,
    /// `ASSET_TYPE_UNSUPPORTED` (not a video asset), `ASSET_CHANGED` and the probe's errors.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn matte_source<'e>(
        &self,
        env: &'e Env,
        branch: String,
        source: String,
    ) -> Result<Object<'e>> {
        let store = self.inner.clone();
        self.offload(env, move || matte_source(&store, &branch, &source))
    }

    /// Writes `table.bin` and the chunks staged in `stagedDir` into `inputDir` (the job's `in/`,
    /// which must exist) for a `media.matteEncode` with `paramsJson`, and resolves to `{rev,
    /// fingerprint, frames, chunks}` JSON. Rejects as `matteSource`, `JOB_PARAMS_INVALID` and
    /// `MEDIA_LIMIT` for the shape, `JOB_INPUT_INVALID {reason: framesOverSource | header}` and
    /// `SHM_REFUSED` (`truncated`, or the checked open's) for a staged chunk.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn prepare_matte_job<'e>(
        &self,
        env: &'e Env,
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
            prepare(
                &store,
                &branch,
                &p,
                Path::new(&staged_dir),
                Path::new(&input_dir),
            )
        })
    }
}
