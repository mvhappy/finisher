//! `workspaceScan` and `workspaceRemove` (plan 7G Task 11, Decision 13): a project folder's
//! server-owned trees listed with each file's identity, and files removed relative to an open
//! folder handle only while they keep it (`fin_probe::tree`), on the libuv pool. `finisherd`'s
//! `fin workspace ls|gc` stand on them.

use std::path::PathBuf;

use fin_core::CoreError;
use fin_probe::tree::{
    Hash, Identity, MAX_DEPTH, remove_beneath, remove_folders_beneath, scan_beneath_with,
};
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Result, Task};
use napi_derive::napi;

use super::create_beneath::{Expect, RootIdentity, checked, folder_id};
use super::{encode, guarded, reject};

/// `workspaceScan`'s options.
#[napi(object)]
pub struct ScanOptions {
    pub depth: Option<u32>,
    pub hash_paths: Option<Vec<String>>,
}

pub enum TreeCall {
    Scan {
        dir: PathBuf,
        hash: Hash,
        max: usize,
        depth: usize,
    },
    Remove {
        files: String,
    },
    RemoveFolders {
        folders: String,
    },
}

pub struct WorkspaceTreeTask {
    root: PathBuf,
    expect: Expect,
    call: TreeCall,
}

impl Task for WorkspaceTreeTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        let expect = checked(self.expect)?;
        let root = &self.root;
        guarded(
            || match &self.call {
                TreeCall::Scan {
                    dir,
                    hash,
                    max,
                    depth,
                } => {
                    let s =
                        scan_beneath_with(root, expect, dir, hash, *max, *depth).map_err(reject)?;
                    encode(&s)
                }
                TreeCall::Remove { files } => {
                    let files: Vec<Identity> = serde_json::from_str(files).map_err(|e| {
                        reject(CoreError::new(
                            "INVALID_REQUEST",
                            format!("the files to remove: {e}"),
                        ))
                    })?;
                    encode(&remove_beneath(root, expect, &files).map_err(reject)?)
                }
                TreeCall::RemoveFolders { folders } => {
                    let folders: Vec<String> = serde_json::from_str(folders).map_err(|e| {
                        reject(CoreError::new(
                            "INVALID_REQUEST",
                            format!("the folders to remove: {e}"),
                        ))
                    })?;
                    encode(&remove_folders_beneath(root, expect, &folders).map_err(reject)?)
                }
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, output: String) -> Result<String> {
        Ok(output)
    }
}

/// The regular files under `dir` (relative to the canonical `root`; `""` the root), no link
/// followed or listed: `{files: [{path, dev, ino, size, mtimeNs, blake3?}], truncated}` JSON,
/// `blake3` for the sizes in `hashSizes`, at most `max` files. With `expect`, `root` must still
/// be that folder (`PATH_NOT_ALLOWED {reason: projectReplaced}`). `options`: `depth` (folder
/// levels entered, 1: `dir`'s own files; default 32) and `hashPaths` (hash the files at these
/// paths instead of by size).
#[napi(catch_unwind)]
pub fn workspace_scan(
    root: String,
    dir: String,
    hash_sizes: Vec<f64>,
    max: u32,
    expect: Option<RootIdentity>,
    options: Option<ScanOptions>,
) -> AsyncTask<WorkspaceTreeTask> {
    let options = options.unwrap_or(ScanOptions {
        depth: None,
        hash_paths: None,
    });
    AsyncTask::new(WorkspaceTreeTask {
        root: root.into(),
        expect: folder_id(expect),
        call: TreeCall::Scan {
            dir: dir.into(),
            hash: match options.hash_paths {
                Some(paths) => Hash::Paths(paths.into_iter().collect()),
                // Sizes are whole byte counts well under 2^53.
                None => Hash::Sizes(
                    hash_sizes
                        .into_iter()
                        .filter(|s| s.is_finite() && *s >= 0.0)
                        .map(|s| s as u64)
                        .collect(),
                ),
            },
            max: max as usize,
            depth: options.depth.map_or(MAX_DEPTH, |d| d as usize),
        },
    })
}

/// Removes each file of `filesJson` (`[{path, dev, ino, size, mtimeNs}]` as `workspaceScan`
/// listed them) relative to its parent folder's handle, reached from `root`'s without a link,
/// only while it is still that regular file: `["removed" | "changed" | "busy", …]` JSON in order.
#[napi(catch_unwind)]
pub fn workspace_remove(
    root: String,
    files_json: String,
    expect: Option<RootIdentity>,
) -> AsyncTask<WorkspaceTreeTask> {
    AsyncTask::new(WorkspaceTreeTask {
        root: root.into(),
        expect: folder_id(expect),
        call: TreeCall::Remove { files: files_json },
    })
}

/// Removes each folder of `foldersJson` (`["rel/path", …]`, deepest first) while it is empty,
/// relative to its parent folder's handle reached from `root`'s without a link (#668):
/// `["removed" | "changed" | "busy" | "failed", …]` JSON in order.
#[napi(catch_unwind)]
pub fn workspace_remove_folders(
    root: String,
    folders_json: String,
    expect: Option<RootIdentity>,
) -> AsyncTask<WorkspaceTreeTask> {
    AsyncTask::new(WorkspaceTreeTask {
        root: root.into(),
        expect: folder_id(expect),
        call: TreeCall::RemoveFolders {
            folders: folders_json,
        },
    })
}
