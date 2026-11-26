//! [`LocalFolder`]: the project folder on a filesystem, through the same `crate::fsio` and
//! `std::fs` calls the store's modules made before the seam (plan Task 2: no logic changed).
//!
//! No method checks for links by itself: callers run [`SegmentStore::validate`] (here
//! `reserved::no_links`) where they did before (module docs of `crate::folder`).

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use fin_core::CoreError;

use super::{FolderKey, Listed, Listing, Meta, Named, PublishError, ReadHow, SegmentStore, What};
use crate::fsio;
use crate::reserved::no_links;
use crate::storage_kind::{self, StorageKind};

/// The project folder at `root` on a filesystem.
#[derive(Debug, Clone)]
pub struct LocalFolder {
    root: PathBuf,
    /// Classified when first asked ([`LocalFolder::open`]), as `open` did before the seam.
    kind: OnceLock<StorageKind>,
}

impl LocalFolder {
    /// The folder at `root`, classified as `kind` by the caller (`storage_kind::detect`).
    pub fn new(root: PathBuf, kind: StorageKind) -> LocalFolder {
        LocalFolder {
            root,
            kind: OnceLock::from(kind),
        }
    }

    /// The folder at `root`, classified (`storage_kind::detect`) when its kind is first
    /// asked for: a store opens or creates it before it reads the project file or makes the
    /// folder, and detects the kind after.
    pub fn open(root: PathBuf) -> LocalFolder {
        LocalFolder {
            root,
            kind: OnceLock::new(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where `key` is on disk.
    pub fn path(&self, key: &FolderKey) -> PathBuf {
        key.to_path(&self.root)
    }

    /// `key`'s directory path and its name, or `InvalidInput` for the root.
    fn split<'k>(&self, key: &'k FolderKey) -> io::Result<(PathBuf, &'k str)> {
        let dir = key
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the folder itself"))?;
        Ok((self.path(&dir), key.name().unwrap_or_default()))
    }

    /// `meta` (not following a link) of `path`.
    fn meta(path: &Path, meta: &fs::Metadata) -> Meta {
        Meta {
            what: what(meta.file_type()),
            len: meta.len(),
            modified: meta.modified().ok(),
            placeholder: fsio::is_placeholder(path, meta) || crate::scan::hooked_placeholder(path),
            identity: free_identity(meta),
        }
    }

    /// `dir`'s entries, each made by `entry`, sorted by the OS name (`read_dir`'s error as is).
    fn entries<E>(
        &self,
        dir: &FolderKey,
        mut entry: impl FnMut(&fs::DirEntry, Option<FolderKey>, String) -> E,
    ) -> io::Result<Listing<E>> {
        let rd = fs::read_dir(self.path(dir))?;
        let mut out = Listing::default();
        let mut v: Vec<(OsString, E)> = Vec::new();
        for e in rd {
            let e = match e {
                Ok(e) => e,
                Err(e) => {
                    out.cut_short = Some(e);
                    break;
                }
            };
            let name = e.file_name();
            let key = name.to_str().and_then(|n| dir.child(n).ok());
            let made = entry(&e, key, name.to_string_lossy().into_owned());
            v.push((name, made));
        }
        v.sort_by(|a, b| a.0.cmp(&b.0));
        out.entries = v.into_iter().map(|(_, l)| l).collect();
        Ok(out)
    }
}

/// The identity the metadata carries (Unix: device and inode, as the scan's
/// `file_identity`); elsewhere none without opening the file.
fn free_identity(meta: &fs::Metadata) -> Option<(u64, u128)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (meta.ino() != 0).then(|| (meta.dev(), u128::from(meta.ino())))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

fn what(ft: fs::FileType) -> What {
    if ft.is_file() {
        What::File
    } else if ft.is_dir() {
        What::Dir
    } else {
        What::Other
    }
}

impl SegmentStore for LocalFolder {
    fn kind(&self) -> StorageKind {
        *self
            .kind
            .get_or_init(|| storage_kind::detect(&self.root, None))
    }

    fn local_root(&self) -> Option<&Path> {
        Some(&self.root)
    }

    fn describe(&self, key: &FolderKey) -> PathBuf {
        self.path(key)
    }

    /// `fsio::write_once` into `key`'s directory.
    fn put_once(&self, key: &FolderKey, bytes: &[u8]) -> io::Result<()> {
        let (dir, name) = self.split(key)?;
        fsio::write_once(&dir, name, bytes)
    }

    /// `collect.rs`'s rewrite of the project file: a temp file created, written and synced,
    /// the check, the rename over the target, the directory synced; the temp file removed on
    /// any failure.
    fn publish_replacing(
        &self,
        key: &FolderKey,
        bytes: &[u8],
        before_publish: &mut dyn FnMut() -> Result<(), CoreError>,
    ) -> Result<(), PublishError> {
        let (dir, _) = self.split(key).map_err(PublishError::Io)?;
        let path = self.path(key);
        let tmp = dir.join(crate::names::temp_name());
        let written = (|| -> Result<(), PublishError> {
            let io = PublishError::Io;
            let mut file = File::create(&tmp).map_err(io)?;
            file.write_all(bytes).map_err(io)?;
            fsio::sync_file(&file).map_err(io)?;
            drop(file);
            before_publish().map_err(PublishError::Refused)?;
            fs::rename(&tmp, &path).map_err(io)?;
            fsio::sync_dir(&dir).map_err(io)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written
    }

    fn read(&self, key: &FolderKey, how: ReadHow) -> io::Result<Vec<u8>> {
        let path = self.path(key);
        match how {
            ReadHow::Uncached => fsio::read_uncached(&path),
            ReadHow::UncachedOnce => fsio::read_uncached_once(&path),
            ReadHow::Plain => fs::read(&path),
            ReadHow::Hydrating => fsio::hydrating(&path, || fs::read(&path)),
        }
    }

    /// `import/hydrate.rs`: a copy into a sink.
    fn read_through(&self, key: &FolderKey) -> io::Result<u64> {
        io::copy(&mut File::open(self.path(key))?, &mut io::sink())
    }

    /// `symlink_metadata`.
    fn stat(&self, key: &FolderKey) -> io::Result<Option<Meta>> {
        let path = self.path(key);
        match fs::symlink_metadata(&path) {
            Ok(meta) => Ok(Some(Self::meta(&path, &meta))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The scan's `file_identity` of the file's own metadata (links not followed). On
    /// Windows the file is opened (`identity::file_identity`), as the scan did: a missing
    /// file has none.
    fn identity(&self, key: &FolderKey) -> io::Result<Option<(u64, u128)>> {
        let path = self.path(key);
        #[cfg(windows)]
        return Ok(crate::identity::file_identity(&path));
        #[cfg(not(windows))]
        match fs::symlink_metadata(&path) {
            Ok(meta) => Ok(crate::scan::file::file_identity(&path, &meta)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// `read_dir` and each entry's `DirEntry::metadata` (links not followed). Where an entry's
    /// metadata cannot be read (gone since the listing, or refused), the entry is listed with
    /// that error ([`Listed::meta`]); a failure of the directory's iterator ends the listing
    /// ([`Listing::cut_short`]).
    fn list(&self, dir: &FolderKey) -> io::Result<Listing> {
        self.entries(dir, |e, key, name| Listed {
            key,
            name,
            os_name: e.file_name(),
            meta: e.metadata().map(|m| Self::meta(&e.path(), &m)),
        })
    }

    /// `read_dir`, and each entry's `DirEntry::file_type` when `types`.
    fn list_names(&self, dir: &FolderKey, types: bool) -> io::Result<Listing<Named>> {
        self.entries(dir, |e, key, name| Named {
            key,
            name,
            what: types.then(|| e.file_type().map(what)),
        })
    }

    fn is_dir(&self, dir: &FolderKey) -> bool {
        self.path(dir).is_dir()
    }

    fn remove(&self, key: &FolderKey) -> io::Result<()> {
        fs::remove_file(self.path(key))
    }

    fn rename_noreplace(&self, from: &FolderKey, to: &FolderKey) -> io::Result<()> {
        fsio::rename_noreplace(&self.path(from), &self.path(to))
    }

    /// `create.rs`'s undo: `remove_dir`, which only removes an empty directory.
    fn remove_empty_root(&self) -> io::Result<()> {
        fs::remove_dir(&self.root)
    }

    /// `create_dir_all` (which follows a link: callers validate before and after).
    fn make_dir(&self, dir: &FolderKey) -> io::Result<()> {
        fs::create_dir_all(self.path(dir))
    }

    fn sync_dir(&self, dir: &FolderKey) -> io::Result<()> {
        fsio::sync_dir(&self.path(dir))
    }

    /// `scan::refresh_listing`.
    fn refresh_listing(&self, dir: &FolderKey) -> Option<FolderKey> {
        let probe = crate::scan::refresh_listing(&self.path(dir))?;
        dir.child(probe.file_name()?.to_str()?).ok()
    }

    /// `no_links` of each directory.
    fn validate(&self, dirs: &[FolderKey]) -> io::Result<()> {
        for d in dirs {
            no_links(&self.path(d))?;
        }
        Ok(())
    }

    /// Judged by the folder, or by its parent when the folder itself is what the cache hides,
    /// or by its grandparent when the parent is hidden too ([`missing_retry`], for as long as
    /// [`network_retry`] says). Read at open, before the store exists, so the mount table is
    /// read here.
    fn missing_file_retry(&self) -> (Duration, bool) {
        let root = &self.root;
        let abs = std::path::absolute(root).unwrap_or_else(|_| root.clone());
        let Some((up, existing)) = abs
            .ancestors()
            .take(3)
            .enumerate()
            .find(|(_, a)| may_be_dir(a))
        else {
            return (Duration::ZERO, false);
        };
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(w) = crate::project_file::network_hook() {
            return missing_retry(up, StorageKind::Network, true, true, w);
        }
        let kind = storage_kind::detect(existing, None);
        let cache = storage_kind::dir_cache(existing, kind);
        let (window, deep) = network_retry(cache);
        missing_retry(up, kind, cache.refresh, deep, window)
    }

    fn refresh_root(&self, left: &mut RootProbes) {
        left.sweep();
        let (root, parent, grand) = root_and_above(&self.root);
        if let Some(parent) = parent {
            // A parent the cache hides too (#58): its own parent's listing shows it.
            if !parent.is_dir()
                && let Some(grand) = grand
            {
                left.0.extend(crate::scan::refresh_listing(&grand));
            }
            left.0.extend(crate::scan::refresh_listing(&parent));
        }
        if root.is_dir() {
            left.0.extend(crate::scan::refresh_listing(&root));
        }
    }
}

/// `root` made absolute (against the working directory, as [`SegmentStore::missing_file_retry`]
/// judges it), with its parent and grandparent: a relative root such as `run/p` still has a
/// grandparent to refresh (#58 review).
fn root_and_above(root: &Path) -> (PathBuf, Option<PathBuf>, Option<PathBuf>) {
    let abs = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    let up = |p: &Path| {
        p.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
    };
    let parent = up(&abs);
    let grand = parent.as_deref().and_then(up);
    (abs, parent, grand)
}

/// Whether `path` is a directory, or might be: a stat that fails other than "not found" (or
/// "not a directory") proves nothing missing (a share answering `EIO`, `ESTALE` or, from one
/// test server, `EREMOTEIO` right after a failed lookup), so the read keeps retrying.
pub(crate) fn may_be_dir(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(m) => m.is_dir(),
        Err(e) => !matches!(
            e.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
        ),
    }
}

/// How long a missing project file is retried, and whether listings are refreshed meanwhile,
/// when the nearest directory that exists is `up` levels above the folder (0: the folder, 1:
/// its parent, 2: its grandparent) on storage `kind` (`refresh`:
/// [`storage_kind::DirCache::refresh`]); `window` is the network retry. On network storage a
/// folder or a parent the client's cache hides is retried (spec 4 §3.4). A hidden parent is
/// retried only where the cache can hide it (`deep`): on macOS shares, whose cache hides a
/// directory another host just made for up to 60 s, its grandparent's listing refreshed
/// (spec 4 §4.8 item 4, #58), and on Linux NFS mounts, whose negative lookups hide it until
/// the grandparent's attributes time out (#43); anywhere else, and on any local disk, a
/// missing parent is a typo and fails at once.
pub(crate) fn missing_retry(
    up: usize,
    kind: StorageKind,
    refresh: bool,
    deep: bool,
    window: Duration,
) -> (Duration, bool) {
    match (kind, up) {
        (StorageKind::Network, 0 | 1) => (window, refresh),
        (StorageKind::Network, 2) if deep => (window, refresh),
        _ => (Duration::ZERO, false),
    }
}

/// The longest a missing project file is retried on a Linux NFS mount: the window at the
/// kernel's default cache (`acdirmax` 60 s + 5 s).
pub(crate) const NFS_RETRY_CAP: Duration = Duration::from_secs(65);

/// How long a missing project file is retried on a network share whose directory cache is
/// `cache`, and whether a hidden parent is too: a Linux NFS mount's negative lookups
/// ([`storage_kind::DirCache::negative_lookups`]) hide the folder, and its parent, that long;
/// elsewhere [`crate::project_file::NETWORK_RETRY`], a hidden parent only where the listing
/// is refreshed (a macOS share). The NFS retry stops at [`NFS_RETRY_CAP`]: it only spares a
/// person a second try, and a long cache (`actimeo=600`) would otherwise hold every typo'd
/// path that long before `PROJECT_NOT_FOUND`.
pub(crate) fn network_retry(cache: storage_kind::DirCache) -> (Duration, bool) {
    match cache.negative_lookups {
        Some(w) => (w.min(NFS_RETRY_CAP), true),
        None => (crate::project_file::NETWORK_RETRY, cache.refresh),
    }
}

/// Refresh probes that could not be removed ([`SegmentStore::refresh_root`]): removed again
/// on the next attempt and when dropped (the read ends); one still there then is reported on
/// stderr. It has a temp name, which every Finisher reader skips, but it sits in the user's
/// folder (or its parent), where nothing sweeps it.
#[derive(Debug, Default)]
pub struct RootProbes(Vec<PathBuf>);

impl RootProbes {
    fn sweep(&mut self) {
        self.0.retain(|p| {
            fs::remove_file(p).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        });
    }
}

impl Drop for RootProbes {
    fn drop(&mut self) {
        self.sweep();
        for p in &self.0 {
            eprintln!(
                "finisher: could not remove the listing-refresh probe {}; delete it by hand",
                p.display()
            );
        }
    }
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
