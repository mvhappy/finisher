//! Installed trees: listing, reading and removing the version directories under
//! `store/@<publisher>/<name>/`, and the file-mode and removal helpers the store shares.

use std::fs;
use std::path::{Path, PathBuf};

use fin_plugin_api::{MANIFEST_FILE, Manifest, PluginId};
use serde_json::json;

use super::{Store, rand_suffix};
use crate::error::RegistryError;
use crate::package::tree_hash;

impl Store {
    /// Deletes every installed copy of `id` `version`; its data too with `purge_data`.
    /// `PLUGIN_NOT_INSTALLED` when the store has none.
    pub fn remove(
        &self,
        id: &PluginId,
        version: &semver::Version,
        purge_data: bool,
    ) -> Result<(), RegistryError> {
        let _busy = self.lock();
        let root = self.plugin_root(id);
        let prefix = format!("{version}-");
        let found: Vec<PathBuf> = fs::read_dir(&root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with(&prefix) && n.len() == prefix.len() + 12)
            })
            .map(|e| e.path())
            .collect();
        // A store folder that is already gone (an interrupted removal) still lets the data go
        // when asked: a person who wants a plugin's data deleted gets it deleted.
        if found.is_empty() && !purge_data {
            return Err(RegistryError::new(
                "PLUGIN_NOT_INSTALLED",
                format!("{id} {version} is not in the store"),
                json!({}),
            ));
        }
        for dir in &found {
            // Hidden first, so a deletion that fails half way leaves nothing that looks
            // installed; the sweep finishes it.
            let hidden = root.join(format!(".tmp-rm-{}", rand_suffix()));
            fs::rename(dir, &hidden).map_err(|e| RegistryError::io("rename", dir, e))?;
            remove_tree(&hidden);
        }
        if purge_data {
            for data in [self.data_dir(id), self.legacy_data_dir(id)] {
                if data.exists() {
                    fs::remove_dir_all(&data).map_err(|e| RegistryError::io("remove", &data, e))?;
                }
            }
        }
        // Drop the now-empty name and publisher directories.
        if fs::remove_dir(&root).is_ok()
            && let Some(publisher) = root.parent()
        {
            let _ = fs::remove_dir(publisher);
        }
        Ok(())
    }

    /// Every `store/@<publisher>/<name>/<version>-<hash12>` directory, readable manifest or
    /// not: `(id, version, dir relative to the plugins folder)`. `finisherd` compares it with
    /// its rows at start (orphans are removed, rows without a folder are flagged).
    pub fn installed_dirs(&self) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        let name_of = |p: &Path| p.file_name().map(|f| f.to_string_lossy().into_owned());
        for publisher in subdirs(&self.store_dir()) {
            let Some(pubn) = name_of(&publisher).filter(|n| n.starts_with('@')) else {
                continue;
            };
            for name in subdirs(&publisher) {
                let Some(namen) = name_of(&name).filter(|n| !n.starts_with(".tmp-")) else {
                    continue;
                };
                for dir in subdirs(&name) {
                    let Some(dn) = name_of(&dir).filter(|n| !n.starts_with(".tmp-")) else {
                        continue;
                    };
                    let Some((version, hash)) = dn.rsplit_once('-') else {
                        continue;
                    };
                    if hash.len() != 12 {
                        continue;
                    }
                    out.push((
                        format!("{pubn}/{namen}"),
                        version.to_string(),
                        format!("store/{pubn}/{namen}/{dn}"),
                    ));
                }
            }
        }
        out
    }

    /// Every installed package directory with its manifest (for the catalog-id check).
    pub fn installed_manifests(&self) -> Vec<(PathBuf, Manifest)> {
        Self::installed_manifests_in(&self.base)
    }

    /// Read-only scan of `<base>/store` for installed package directories and their manifests,
    /// without creating any directories.
    pub fn installed_manifests_in(base: &Path) -> Vec<(PathBuf, Manifest)> {
        let mut out = Vec::new();
        let level = |p: &Path| -> Vec<PathBuf> {
            subdirs(p)
                .into_iter()
                .filter(|d| {
                    d.file_name()
                        .is_some_and(|f| !f.to_string_lossy().starts_with(".tmp-"))
                })
                .collect()
        };
        for publisher in level(&base.join("store")) {
            for name in level(&publisher) {
                for dir in level(&name) {
                    let m = fs::read(dir.join(MANIFEST_FILE))
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Manifest>(&b).ok());
                    if let Some(m) = m {
                        out.push((dir, m));
                    }
                }
            }
        }
        out
    }
}

/// Files read-only (or writable again) under `root`; directories keep their modes so the tree
/// can be renamed and removed.
pub(super) fn set_read_only(root: &Path, on: bool) -> Result<(), RegistryError> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|e| RegistryError::io("read", &dir, e))?;
        for e in entries {
            let e = e.map_err(|e| RegistryError::io("read", &dir, e))?;
            let path = e.path();
            let ft = e
                .file_type()
                .map_err(|err| RegistryError::io("stat", &path, err))?;
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                read_only_file(&path, on)?;
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn read_only_file(path: &Path, on: bool) -> Result<(), RegistryError> {
    use std::os::unix::fs::PermissionsExt;
    let meta = fs::metadata(path).map_err(|e| RegistryError::io("stat", path, e))?;
    let exec = meta.permissions().mode() & 0o100 != 0;
    let mode = match (on, exec) {
        (true, true) => 0o555,
        (true, false) => 0o444,
        (false, true) => 0o755,
        (false, false) => 0o644,
    };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|e| RegistryError::io("chmod", path, e))
}

#[cfg(not(unix))]
fn read_only_file(path: &Path, on: bool) -> Result<(), RegistryError> {
    let mut perms = fs::metadata(path)
        .map_err(|e| RegistryError::io("stat", path, e))?
        .permissions();
    perms.set_readonly(on);
    fs::set_permissions(path, perms).map_err(|e| RegistryError::io("chmod", path, e))
}

/// The directories directly under `p`.
pub(super) fn subdirs(p: &Path) -> Vec<PathBuf> {
    fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

pub(super) fn tree_hash_of(p: &Path) -> Option<String> {
    tree_hash(p).ok()
}

pub(super) fn remove_tree(p: &Path) {
    let _ = set_read_only(p, false);
    let _ = fs::remove_dir_all(p);
}
