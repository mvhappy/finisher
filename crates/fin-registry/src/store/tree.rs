//! Installed trees by exact identity (8H Task 8, judge ruling 2): a tree is `(plugin, version,
//! raw full tree hash)`. Since 8H a version directory is named `<version>-<treeHash>` with the
//! full 64-character hash, so two trees of one version never share a directory (a version too
//! long for that to fit in 255 bytes is replaced in the name by a tag, `v~<hash of it>`, and
//! read back from the manifest); one named before 8H, `<version>-<treeHash12>`, is still read,
//! its full hash taken from its files, and answers only a raw lookup.
//! Removal and lookup name the full hash; a lookup returns only a tree whose files it hashed
//! to it. A native code package is also found by its platform-free `rest_hash`, the hash a pin
//! of it records. Also the file-mode and removal helpers the store shares.

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fin_plugin_api::{MANIFEST_FILE, Manifest, PluginId, PluginKind, Runtime};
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

/// `(prefix, named)` of a version directory's name, its prefix the version or, for a version
/// too long for one path component, its [`version_tag`]; `None` for anything else.
fn parse_name(name: &str) -> Option<(&str, Named)> {
    let (prefix, hash) = name.rsplit_once('-')?;
    if !lower_hex(hash) {
        return None;
    }
    match hash.len() {
        64 => Some((prefix, Named::Full(hash.into()))),
        12 => Some((prefix, Named::Legacy(hash.into()))),
        _ => None,
    }
}

/// A path component's limit on every OS the store runs on.
const COMPONENT_BYTES: usize = 255;
const TAG_DOMAIN: &[u8] = b"finisher-store-version-v1\n";
/// The tag marker: `~` is in no SemVer string, so a tag never reads as a version.
const TAG_PREFIX: &str = "v~";

/// The name prefix standing for a `version` too long to be one: `v~` and 32 hex of its hash.
fn version_tag(version: &str) -> String {
    let mut h = blake3::Hasher::new();
    h.update(TAG_DOMAIN);
    h.update(version.as_bytes());
    format!("{TAG_PREFIX}{}", &h.finalize().to_hex()[..32])
}

/// The name prefix of `version`'s trees: the version itself while `<version>-<treeHash>` fits
/// one path component, else its [`version_tag`] (the version is then read from the manifest).
fn version_prefix(version: &str) -> String {
    if version.len() + 1 + 64 <= COMPONENT_BYTES {
        version.to_string()
    } else {
        version_tag(version)
    }
}

/// Whether a directory name's `prefix` is one the store writes: a SemVer version as it prints,
/// short enough to be one, or a long version's tag.
fn valid_prefix(prefix: &str) -> bool {
    match prefix.strip_prefix(TAG_PREFIX) {
        Some(tag) => tag.len() == 32 && lower_hex(tag),
        None => semver::Version::parse(prefix)
            .is_ok_and(|v| v.to_string() == prefix && version_prefix(prefix) == prefix),
    }
}

/// The directory `name` among the entries of `root`, matched by its exact file name and never a
/// symbolic link. A caller's name is never joined to a path: on Windows `C:x` would replace it.
fn child_dir(root: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(root)
        .ok()?
        .flatten()
        .find(|e| e.file_name() == OsStr::new(name) && e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
}

/// Whether `p` exists; any failure but its absence (a folder that cannot be searched) is an
/// `IO_ERROR`, never "gone".
fn present(p: &Path) -> Result<bool, RegistryError> {
    match fs::symlink_metadata(p) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(RegistryError::io("stat", p, e)),
    }
}

/// The directory name of `version`'s tree `tree_hash`, at most 255 bytes whatever the version.
pub(super) fn tree_dir_name(version: &semver::Version, tree_hash: &str) -> String {
    format!("{}-{tree_hash}", version_prefix(&version.to_string()))
}

/// The directories of `version` under a plugin's `root` (never `.tmp-*`), by name.
pub(super) fn version_dirs(root: &Path, version: &semver::Version) -> Vec<(PathBuf, Named)> {
    let version = version.to_string();
    let prefix = version_prefix(&version);
    let mut out: Vec<(PathBuf, Named)> = subdirs(root)
        .into_iter()
        .filter_map(|dir| {
            let name = dir.file_name()?.to_str()?.to_string();
            let (p, named) = parse_name(&name)?;
            let ours = match named {
                Named::Full(_) => p == prefix,
                Named::Legacy(_) => p == version,
            };
            ours.then_some((dir, named))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The version a directory name's `prefix` stands for: the prefix itself, or for a tag the
/// version in the tree's manifest when its tag is that one (`None` otherwise).
fn version_of(prefix: &str, dir: &Path) -> Option<String> {
    if !prefix.starts_with(TAG_PREFIX) {
        return Some(prefix.to_string());
    }
    let m = read_manifest(dir)?;
    let v = m.version.to_string();
    (version_tag(&v) == prefix).then_some(v)
}

fn read_manifest(dir: &Path) -> Option<Manifest> {
    fs::read(dir.join(MANIFEST_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<Manifest>(&b).ok())
}

/// Whether the tree in `dir` is a native-runtime code package, the only kind a rest hash
/// names (ruling 2).
fn native_code(dir: &Path) -> bool {
    read_manifest(dir).is_some_and(|m| {
        m.kind == PluginKind::Code && matches!(m.runtime, Some(Runtime::Native { .. }))
    })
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
    /// Deletes the one folder `dir` (relative to the plugins folder, as `control.db` records
    /// it) when it is a folder of `id` `version` holding the tree `tree_hash` (raw, full): its
    /// full-hash name says so, or an old-style folder's files hash to it. Nothing else is
    /// touched, not another folder of the same tree nor another tree of the version. The
    /// plugin's data goes too with `purge_data`. `PLUGIN_NOT_INSTALLED` when `dir` is no such
    /// folder, unless `purge_data`: then the data still goes.
    pub fn remove_tree(
        &self,
        id: &PluginId,
        version: &semver::Version,
        tree_hash: &str,
        dir: &str,
        purge_data: bool,
    ) -> Result<(), RegistryError> {
        let _busy = self.lock();
        let root = self.real_root(id)?;
        let own = format!("store/@{}/{}/", id.publisher(), id.name());
        // Matched by file name among the version's folders, never joined (see [`child_dir`]).
        let found: Vec<PathBuf> = dir
            .strip_prefix(&own)
            .map(|c| {
                version_dirs(&root, version)
                    .into_iter()
                    .filter(|(d, named)| {
                        d.file_name() == Some(OsStr::new(c)) && holds(d, named, tree_hash)
                    })
                    .map(|(d, _)| d)
                    .collect()
            })
            .unwrap_or_default();
        let missing = || format!("{id} {version} ({tree_hash}) is not in the store at {dir}");
        self.remove_found(id, &root, &found, purge_data, missing)
    }

    /// Deletes the one full-hash-named folder `dir` of `id` whose name carries `tree_hash`,
    /// whatever version it is of: the full hash names the tree, its manifest and so its version
    /// (an orphan whose version cannot be read, a long version's tag with its manifest gone).
    /// An old-style folder is never removed this way. Its data too with `purge_data`, as
    /// [`Store::remove_tree`]: with `purge_data` and no `dir` (empty) it purges the data only.
    pub fn remove_folder(
        &self,
        id: &PluginId,
        tree_hash: &str,
        dir: &str,
        purge_data: bool,
    ) -> Result<(), RegistryError> {
        let _busy = self.lock();
        let root = self.real_root(id)?;
        let own = format!("store/@{}/{}/", id.publisher(), id.name());
        // A name the store writes (a version or its tag, and the hash), then the folder of that
        // exact name among the root's entries: a drive prefix, `..`, a path or a link is none.
        let found: Vec<PathBuf> = dir
            .strip_prefix(&own)
            .and_then(|c| match parse_name(c) {
                Some((p, Named::Full(h))) if h == tree_hash && valid_prefix(p) => {
                    child_dir(&root, c)
                }
                _ => None,
            })
            .into_iter()
            .collect();
        let missing = || format!("{id} ({tree_hash}) is not in the store at {dir}");
        self.remove_found(id, &root, &found, purge_data, missing)
    }

    /// The plugin's root under `store/`, refused (`IO_ERROR`) when it or a folder above it up to
    /// the store is a symbolic link: removal never follows one out of the store. A folder that is
    /// not there is fine (nothing under it is found).
    fn real_root(&self, id: &PluginId) -> Result<PathBuf, RegistryError> {
        let root = self.plugin_root(id);
        let publisher = root.parent().map(Path::to_path_buf).unwrap_or_default();
        for p in [self.store_dir(), publisher, root.clone()] {
            match fs::symlink_metadata(&p) {
                Ok(m) if m.file_type().is_symlink() => {
                    return Err(RegistryError::io(
                        "symlink",
                        &p,
                        "a symbolic link in the store",
                    ));
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => break,
                Err(e) => return Err(RegistryError::io("stat", &p, e)),
            }
        }
        Ok(root)
    }

    /// Whether `id` has data (`pdata/` or the layout before #310) a purge would delete;
    /// `IO_ERROR` when that cannot be told (a folder on the way that cannot be searched).
    pub fn has_data(&self, id: &PluginId) -> Result<bool, RegistryError> {
        let mut any = false;
        for d in [self.data_dir(id), self.legacy_data_dir(id)] {
            any |= present(&d)?;
        }
        Ok(any)
    }

    /// Removes the folders `found` under a plugin's `root`, then its data with `purge_data`.
    fn remove_found(
        &self,
        id: &PluginId,
        root: &Path,
        found: &[PathBuf],
        purge_data: bool,
        missing: impl FnOnce() -> String,
    ) -> Result<(), RegistryError> {
        // A store folder that is already gone (an interrupted removal) still lets the data go
        // when asked: a person who wants a plugin's data deleted gets it deleted.
        if found.is_empty() && !purge_data {
            return Err(RegistryError::new(
                "PLUGIN_NOT_INSTALLED",
                missing(),
                json!({}),
            ));
        }
        for dir in found {
            // Hidden first, so a deletion that fails half way leaves nothing that looks
            // installed; the sweep finishes it.
            let hidden = root.join(format!(".tmp-rm-{}", rand_suffix()));
            fs::rename(dir, &hidden).map_err(|e| RegistryError::io("rename", dir, e))?;
            // A folder swapped for a link since it was listed: the link goes, never its target.
            let linked = fs::symlink_metadata(&hidden)
                .map_err(|e| RegistryError::io("stat", &hidden, e))?
                .file_type()
                .is_symlink();
            // Either check seeing a link fails the removal before any purge.
            if remove_tree(&hidden) || linked {
                return Err(RegistryError::io(
                    "remove",
                    dir,
                    "it became a symbolic link",
                ));
            }
        }
        if purge_data {
            for data in [self.data_dir(id), self.legacy_data_dir(id)] {
                // Data it cannot see is an error, so a retry still purges it.
                if present(&data)? {
                    fs::remove_dir_all(&data).map_err(|e| RegistryError::io("remove", &data, e))?;
                }
            }
        }
        // Drop the now-empty name and publisher directories.
        if fs::remove_dir(root).is_ok()
            && let Some(publisher) = root.parent()
        {
            let _ = fs::remove_dir(publisher);
        }
        Ok(())
    }

    /// The installed tree of `id` `version` that `hash` names, as `kind` says, whose files
    /// hash to its full hash now: a raw hash names one tree; a rest hash any native-runtime code
    /// package of that version with that platform-free part under a full-hash name (the first,
    /// by name; an old-style folder never answers one). A tree changed after install is never
    /// returned. Reads only; a removal running beside it can still delete the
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
                // An old-style name proves no raw hash, so it never answers a rest lookup
                // (only a raw lookup, which names the full hash its files must have).
                let named_it = match (&named, kind) {
                    (Named::Full(h), TreeHashKind::Raw) => h == hash,
                    (Named::Legacy(p), TreeHashKind::Raw) => hash.starts_with(p.as_str()),
                    (Named::Full(_), TreeHashKind::Rest) => true,
                    (Named::Legacy(_), TreeHashKind::Rest) => false,
                };
                if !named_it {
                    return None;
                }
                let full = verified_hash(&dir, &named)?;
                let found = match kind {
                    TreeHashKind::Raw => full == hash,
                    TreeHashKind::Rest => {
                        native_code(&dir) && rest_hash(&dir).ok().as_deref() == Some(hash)
                    }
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
                    let Some((prefix, named)) = parse_name(&dn) else {
                        continue;
                    };
                    // A tagged name whose manifest cannot be read lists with no version: a
                    // row naming its folder keeps it, and nothing removes it by identity.
                    let version = version_of(prefix, &dir).unwrap_or_default();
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
    /// without creating any directories; a manifest that is a link or no file is skipped.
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
                    // A manifest that is a link, or anything but a file (a FIFO would block the
                    // scan), is never read: a store package holds no link (8K Task 7); nor one
                    // spelt otherwise (a case alias on APFS or NTFS), as validation reads it.
                    let path = dir.join(MANIFEST_FILE);
                    if !fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file())
                        || !fs::read_dir(&dir).is_ok_and(|mut entries| {
                            entries.any(|e| e.is_ok_and(|e| e.file_name() == MANIFEST_FILE))
                        })
                    {
                        continue;
                    }
                    let m = fs::read(&path)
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
/// can be renamed and removed. A symbolic link is never followed: `root` being one is an
/// `IO_ERROR`, and one inside is left alone.
pub(super) fn set_read_only(root: &Path, on: bool) -> Result<(), RegistryError> {
    let meta = fs::symlink_metadata(root).map_err(|e| RegistryError::io("stat", root, e))?;
    if meta.file_type().is_symlink() {
        return Err(RegistryError::io("chmod", root, "a symbolic link"));
    }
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

/// Deletes the directory `p`, never following a symbolic link: a link is unlinked and what it
/// points at stays as it was. Returns whether `p` was a link (callers that only clean up may
/// ignore it).
pub(super) fn remove_tree(p: &Path) -> bool {
    match fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => {
            // A link to a directory is a directory entry on Windows, a file elsewhere.
            if fs::remove_file(p).is_err() {
                let _ = fs::remove_dir(p);
            }
            true
        }
        Ok(_) => {
            let _ = set_read_only(p, false);
            let _ = fs::remove_dir_all(p);
            false
        }
        Err(_) => false,
    }
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
