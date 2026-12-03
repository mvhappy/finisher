//! Installed trees by exact identity (8H Task 8, judge ruling 2): a tree is `(plugin, version,
//! raw full tree hash)`. Since 8H a version directory is named `<version>-<treeHash>` with the
//! full 64-character hash, so two trees of one version never share a directory; one named
//! before 8H, `<version>-<treeHash12>`, is still read, its full hash taken from its files.
//! Removal and lookup name the full hash; a lookup returns only a tree whose files it hashed
//! to it. A native code package is also found by its platform-free `rest_hash`, the hash a pin
//! of it records. Also the file-mode and removal helpers the store shares.

use std::fs;
use std::path::{Path, PathBuf};

use fin_plugin_api::{MANIFEST_FILE, Manifest, PluginId};
use serde_json::json;

use super::{Store, rand_suffix};
use crate::error::RegistryError;
use crate::package::{rest_hash, tree_hash};

/// Which hash a lookup names (ruling 2): the raw full tree hash, or a native code package's
/// platform-free `rest_hash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeHashKind {
    Raw,
    Rest,
}

/// A tree a lookup found, its files hashed to `tree_hash` just now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundTree {
    pub dir: PathBuf,
    pub tree_hash: String,
}

/// One version directory of the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreTree {
    /// `@publisher/name`.
    pub id: String,
    pub version: String,
    /// The tree's full hash: a directory's full-hash name, or the hash of the files of one
    /// named before 8H (`None` when they cannot be read).
    pub tree_hash: Option<String>,
    /// Relative to the plugins folder, as `control.db` records it.
    pub dir: String,
}

/// What a version directory's name says of its tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Named {
    /// `<version>-<treeHash>`: the full hash.
    Full(String),
    /// `<version>-<treeHash12>`, before 8H: only a prefix.
    Legacy(String),
}

fn lower_hex(s: &str) -> bool {
    s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `(version, named)` of a version directory's name; `None` for anything else.
fn parse_name(name: &str) -> Option<(&str, Named)> {
    let (version, hash) = name.rsplit_once('-')?;
    if !lower_hex(hash) {
        return None;
    }
    match hash.len() {
        64 => Some((version, Named::Full(hash.into()))),
        12 => Some((version, Named::Legacy(hash.into()))),
        _ => None,
    }
}

/// The directory name of `version`'s tree `tree_hash`.
pub(super) fn tree_dir_name(version: &semver::Version, tree_hash: &str) -> String {
    format!("{version}-{tree_hash}")
}

/// The directories of `version` under a plugin's `root` (never `.tmp-*`), by name.
pub(super) fn version_dirs(root: &Path, version: &semver::Version) -> Vec<(PathBuf, Named)> {
    let version = version.to_string();
    let mut out: Vec<(PathBuf, Named)> = subdirs(root)
        .into_iter()
        .filter_map(|dir| {
            let name = dir.file_name()?.to_str()?.to_string();
            let (v, named) = parse_name(&name)?;
            (v == version).then_some((dir, named))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The full hash of `dir`'s files when they agree with its name (the whole hash a full name
/// says, the prefix an old name says); `None` otherwise or when they cannot be read.
pub(super) fn verified_hash(dir: &Path, named: &Named) -> Option<String> {
    let actual = tree_hash_of(dir)?;
    let agrees = match named {
        Named::Full(h) => actual == *h,
        Named::Legacy(p) => actual.starts_with(p.as_str()),
    };
    agrees.then_some(actual)
}

/// Whether `dir`, named `named`, is the tree `want` (raw): a full name says it by itself (a
/// copy damaged after install is still that tree's directory, never another's); an old name
/// only when its files hash to `want`.
fn holds(dir: &Path, named: &Named, want: &str) -> bool {
    match named {
        Named::Full(h) => h == want,
        Named::Legacy(_) => tree_hash_of(dir).as_deref() == Some(want),
    }
}

impl Store {
    /// Deletes the tree `tree_hash` (raw, full) of `id` `version` and nothing else: every other
    /// tree of that version stays. Its data goes too with `purge_data`.
    /// `PLUGIN_NOT_INSTALLED` when the store has no such tree.
    pub fn remove_tree(
        &self,
        id: &PluginId,
        version: &semver::Version,
        tree_hash: &str,
        purge_data: bool,
    ) -> Result<(), RegistryError> {
        let _busy = self.lock();
        let root = self.plugin_root(id);
        let found: Vec<PathBuf> = version_dirs(&root, version)
            .into_iter()
            .filter(|(dir, named)| holds(dir, named, tree_hash))
            .map(|(dir, _)| dir)
            .collect();
        // A store folder that is already gone (an interrupted removal) still lets the data go
        // when asked: a person who wants a plugin's data deleted gets it deleted.
        if found.is_empty() && !purge_data {
            return Err(RegistryError::new(
                "PLUGIN_NOT_INSTALLED",
                format!("{id} {version} ({tree_hash}) is not in the store"),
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

    /// The installed tree of `id` `version` that `hash` names, as `kind` says, whose files
    /// hash to its full hash now: a raw hash names one tree; a rest hash any tree of that
    /// version with that platform-free part (the first, by name). A tree changed after install
    /// is never returned. Reads only; a removal running beside it can still delete the
    /// directory it returns.
    pub fn lookup(
        &self,
        id: &PluginId,
        version: &semver::Version,
        hash: &str,
        kind: TreeHashKind,
    ) -> Option<FoundTree> {
        version_dirs(&self.plugin_root(id), version)
            .into_iter()
            .find_map(|(dir, named)| {
                let named_it = match (&named, kind) {
                    (Named::Full(h), TreeHashKind::Raw) => h == hash,
                    (Named::Legacy(p), TreeHashKind::Raw) => hash.starts_with(p.as_str()),
                    (_, TreeHashKind::Rest) => true,
                };
                if !named_it {
                    return None;
                }
                let full = verified_hash(&dir, &named)?;
                let found = match kind {
                    TreeHashKind::Raw => full == hash,
                    TreeHashKind::Rest => rest_hash(&dir).ok().as_deref() == Some(hash),
                };
                found.then_some(FoundTree {
                    dir,
                    tree_hash: full,
                })
            })
    }

    /// Every `store/@<publisher>/<name>/<version>-<hash>` directory, readable manifest or not,
    /// with its tree's full hash. `finisherd` compares it with its rows at start (orphans are
    /// removed by their identity, rows without a folder are flagged).
    pub fn installed_dirs(&self) -> Vec<StoreTree> {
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
                    let Some((version, named)) = parse_name(&dn) else {
                        continue;
                    };
                    let tree_hash = match named {
                        Named::Full(h) => Some(h),
                        Named::Legacy(_) => tree_hash_of(&dir),
                    };
                    out.push(StoreTree {
                        id: format!("{pubn}/{namen}"),
                        version: version.to_string(),
                        tree_hash,
                        dir: format!("store/{pubn}/{namen}/{dn}"),
                    });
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

fn tree_hash_of(p: &Path) -> Option<String> {
    tree_hash(p).ok()
}

pub(super) fn remove_tree(p: &Path) {
    let _ = set_read_only(p, false);
    let _ = fs::remove_dir_all(p);
}
