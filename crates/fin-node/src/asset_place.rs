//! An asset file's limits and the placing of a workspace file into `assets/` (plan 7G
//! Decisions 9 and 10), on the libuv pool:
//!
//! - `assetCheck(root?, path)`: `fin_probe::place::check`, a linked file's limits before any probe.
//! - `assetStage(root, path, dest)`: `fin_probe::place::stage`, the confined, bounded (a placed
//!   copy's limits), hashed and synced copy of a workspace file into a private staging file.
//! - `assetPlace(stage, dir, stem, ext)`: the staged copy made read-only and placed write-once
//!   as `<stem>-<blake3:16>[.<ext>]` (fin-store's `place_content_named`); the staging file is
//!   gone afterwards either way. Resolves `{name, created, fingerprint}`, the fingerprint the
//!   placed file's (an existing copy of the same bytes keeps its own modification time).

use std::path::{Path, PathBuf};

use fin_core::CoreError;
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Result, Task};
use napi_derive::napi;
use serde_json::json;

use super::{encode, guarded, reject};

/// One of the three calls, run off the JS thread.
pub enum AssetPlaceCall {
    Check {
        root: Option<PathBuf>,
        path: PathBuf,
    },
    Stage {
        root: PathBuf,
        path: PathBuf,
        dest: PathBuf,
    },
    Place {
        stage: PathBuf,
        dir: PathBuf,
        stem: String,
        ext: String,
    },
}

pub struct AssetPlaceTask(AssetPlaceCall);

/// How many hex digits of the BLAKE3 a placed name carries.
const NAME_HEX: usize = 16;

fn io(path: &Path, e: &std::io::Error) -> CoreError {
    let at = json!({ "path": path.to_string_lossy() });
    match e.kind() {
        std::io::ErrorKind::InvalidData => CoreError::new("CONFLICT", e.to_string())
            .with_details(json!({ "path": path.to_string_lossy(), "reason": "contentMismatch" })),
        std::io::ErrorKind::InvalidInput => {
            CoreError::new("INVALID_REQUEST", e.to_string()).with_details(at)
        }
        _ => CoreError::new("IO_ERROR", format!("{}: {e}", path.display())).with_details(at),
    }
}

/// The read-only bit on `path` set (`true`) or cleared.
#[allow(clippy::disallowed_methods)] // the server's own staging or placed file, never a library path
fn read_only(path: &Path, on: bool) -> std::io::Result<()> {
    let mut perms = std::fs::metadata(path)?.permissions();
    #[cfg(unix)]
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, if on { 0o444 } else { 0o600 });
    #[cfg(not(unix))]
    perms.set_readonly(on);
    std::fs::set_permissions(path, perms)
}

#[allow(clippy::disallowed_methods)] // the server's own staging file, never a library path
fn place(
    stage: &Path,
    dir: &Path,
    stem: &str,
    ext: &str,
) -> std::result::Result<String, CoreError> {
    read_only(stage, true).map_err(|e| io(stage, &e))?;
    let named = |hash: &str| {
        let short = &hash[..NAME_HEX];
        if ext.is_empty() {
            format!("{stem}-{short}")
        } else {
            format!("{stem}-{short}.{ext}")
        }
    };
    let placed = fin_store::fsio::place_content_named(stage, dir, named);
    if !matches!(&placed, Ok(p) if p.created) && stage.exists() {
        // Not moved (the same bytes were there, or a refusal): the staging file goes.
        let _ = read_only(stage, false);
        let _ = std::fs::remove_file(stage);
    }
    let placed = placed.map_err(|e| io(dir, &e))?;
    let at = dir.join(&placed.name);
    let fingerprint = fin_probe::fingerprint(&at).map_err(|e| io(&at, &e))?;
    serde_json::to_string(
        &json!({ "name": placed.name, "created": placed.created, "fingerprint": fingerprint }),
    )
    .map_err(|e| CoreError::new("INTERNAL", e.to_string()))
}

impl Task for AssetPlaceTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        guarded(
            || match &self.0 {
                AssetPlaceCall::Check { root, path } => {
                    let c = fin_probe::place::check(root.as_deref(), path).map_err(reject)?;
                    encode(&json!({ "kind": c.kind, "size": c.size }))
                }
                AssetPlaceCall::Stage { root, path, dest } => {
                    let s = fin_probe::place::stage(root, path, dest).map_err(reject)?;
                    encode(&json!({ "kind": s.kind, "size": s.size, "blake3": s.blake3 }))
                }
                AssetPlaceCall::Place {
                    stage,
                    dir,
                    stem,
                    ext,
                } => place(stage, dir, stem, ext).map_err(reject),
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, output: String) -> Result<String> {
        Ok(output)
    }
}

/// The limits of the file at `path` (beneath the canonical `root` when given, with no link on
/// the way), from its size and first bytes: `{kind, size}` JSON, or rejects with
/// `ASSET_TOO_LARGE {path, size, max, kind}`, `ASSET_TYPE_UNSUPPORTED {path, detected?}` or the
/// open's error (`PATH_NOT_ALLOWED` beneath a root).
#[napi(catch_unwind)]
pub fn asset_check(root: Option<String>, path: String) -> AsyncTask<AssetPlaceTask> {
    AsyncTask::new(AssetPlaceTask(AssetPlaceCall::Check {
        root: root.map(PathBuf::from),
        path: path.into(),
    }))
}

/// Copies `path` (beneath the canonical `root`, no link on the way) to the new file `dest`,
/// hashed, bounded by its kind's limit and synced: `{kind, size, blake3}` JSON. A refusal leaves
/// no `dest`.
#[napi(catch_unwind)]
pub fn asset_stage(root: String, path: String, dest: String) -> AsyncTask<AssetPlaceTask> {
    AsyncTask::new(AssetPlaceTask(AssetPlaceCall::Stage {
        root: root.into(),
        path: path.into(),
        dest: dest.into(),
    }))
}

/// Places the synced staging file `stage` (on `dir`'s volume) into `dir` as
/// `<stem>-<blake3:16>[.<ext>]`, read-only and write-once: `{name, created, fingerprint}` JSON.
/// `stem` and `ext` are plain (`[A-Za-z0-9._-]`). Rejects `CONFLICT {reason: contentMismatch}`,
/// `INVALID_REQUEST`, `IO_ERROR {path}`.
#[napi(catch_unwind)]
pub fn asset_place(
    stage: String,
    dir: String,
    stem: String,
    ext: String,
) -> AsyncTask<AssetPlaceTask> {
    AsyncTask::new(AssetPlaceTask(AssetPlaceCall::Place {
        stage: stage.into(),
        dir: dir.into(),
        stem,
        ext,
    }))
}

/// Test hook: the next `assetStage` of `source` rewrites it in place with `bytes` after the
/// first piece is copied (a workspace file the agent changes while it is placed).
#[cfg(feature = "test-hooks")]
#[napi(catch_unwind)]
pub fn asset_stage_rewrite_for_test(source: String, bytes: napi::bindgen_prelude::Buffer) {
    let bytes = bytes.to_vec();
    let path = PathBuf::from(&source);
    fin_probe::place::after_first_piece_for_test(&path.clone(), move || {
        let _ = std::fs::write(&path, &bytes);
    });
}
