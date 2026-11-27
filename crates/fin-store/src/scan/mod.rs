//! Scan of a project folder's `.finisher/` directory (sub-project 4 spec §3.4, §3.6, §3.7).
//!
//! Layout read:
//! - `.finisher/*`: regular files. Our own lease files (probes; `lease.json` and its claims,
//!   still recognised for `OLD_LAYOUT` folders) are skipped; anything else is foreign, so a
//!   conflict copy of `lease.json` or of a probe shows up.
//! - `.finisher/leases/*` (U2 stage 3): the per-branch lease files (records, claims, beats) are
//!   skipped; anything else is foreign, a sync client's copy of one of them with that provider
//!   as `conflict_copy` (`crate::scope` maps it to its branch, or lists it only).
//! - `.finisher/segments/<branch>/*` and `.finisher/snapshots/<branch>/*`, where `<branch>`
//!   is `main` or `br<digits>`. A directory with any other name is one `Foreign` entry and is
//!   not entered (with `conflict_copy` set when it is a sync client's copy of a branch
//!   directory).
//! - Files directly in `segments/` or `snapshots/` are foreign.
//! - `.finisher/compaction/*`: compaction manifests (spec §3.9) are listed by name only
//!   ([`Entry::Manifest`]; compaction reads them itself). Anything else there is foreign (a
//!   sync client's copy of a manifest is a conflict copy), and so is any directory in it.
//! - `.finisher/devices/*`: only sync clients' conflict copies are listed (`Foreign`, never
//!   read): a copy of a per-device file makes nothing read-only (spec 4 §4.9.2,
//!   `crate::scope`). The claims themselves are read by `crate::devices`.
//! - Not scanned: any other directory (and none inside `leases/`, each a `Foreign` entry).
//!
//! A path that is not a regular file (symlink, FIFO, socket, device) is `Foreign` and never
//! opened. A link in place of `.finisher/` itself or of `segments/`, `snapshots/` or
//! `compaction/` fails the scan ([`crate::reserved`]): each listed directory is checked from
//! `.finisher` down before it is refreshed or listed and after it is listed, and all of them
//! again once the files are read. A linked branch directory is a `Foreign` entry, not
//! entered. Known OS and sync litter is skipped: `.DS_Store`, AppleDouble `._*`,
//! `desktop.ini`, `Thumbs.db`, `.dropbox`, `.dropbox.attr`, `.nfs*`, `.fuse_hidden*`,
//! `.smbdelete*`. Sync temp files (`.syncthing.*.tmp`, `~syncthing~*.tmp`) are
//! `NotArrived { Temp }`.
//!
//! - `segments/<copy>/*`, where `<copy>` is a sync client's copy of a branch directory: one
//!   level, every file `Foreign` with the directory's provider as `conflict_copy`, decoded
//!   like any foreign file, so its segments' records reach quarantine (Gitea #50). A
//!   conflicted `snapshots/` directory is not entered (snapshots are derived).
//!
//! Decoding is stateless apart from the [`Scanner`] cache: only *verified* files are cached,
//! keyed by path, `(len, mtime)` and the file's identity (`file::file_identity`): segments and
//! snapshots, and foreign files that decode as a verified segment or snapshot or as a newer
//! format (a conflict copy is otherwise read again on every pass, Gitea #50). Names are
//! content-addressed and files are write-once, so a hit needs no read. `NotArrived`,
//! `Damaged`, `Unreadable` and foreign files that are not a verified Finisher file are never
//! cached, because sync roots hydrate out of order and a file that looks bad now may be
//! valid on the next poll. Entries whose files leave the listing are evicted. A placeholder
//! is never read; its status comes from the directory entry's own metadata.
//!
//! Size caps (from `metadata().len()`, before reading): a segment above [`SEGMENT_CAP`] or a
//! snapshot above [`SNAPSHOT_CAP`] is `Damaged("too large")`; a foreign file above
//! [`SEGMENT_CAP`] is listed without decoding.

mod dirs;
pub(crate) use dirs::arriving;
#[cfg(any(test, feature = "test-hooks"))]
pub use dirs::branch_dirs_listed_for_test;
pub(crate) mod file;

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::conflict_names::Provider;
use crate::folder::{FolderKey, LocalFolder, Meta, SegmentStore, What};
use crate::names::{ManifestName, SegmentName, SnapName};
use crate::segment::{self, Segment};
use crate::snapfile::SnapHeader;
use crate::storage_kind::StorageKind;

/// The largest segment file accepted: twice the writer's cap plus slack for a header.
pub const SEGMENT_CAP: u64 = 2 * segment::MAX_BYTES as u64 + 64 * 1024;
/// The largest snapshot file accepted. A snapshot holds the whole model on one line.
pub const SNAPSHOT_CAP: u64 = 256 << 20;

/// Why a file is not usable yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotArrivedWhy {
    /// A cloud-sync placeholder; hydrate it by reading it (the caller decides when).
    Placeholder,
    /// Short, or no trailer yet.
    Incomplete,
    /// Momentarily unreadable: a transient error ([`crate::fsio::is_transient`]), as a sync
    /// client or another app holding it open without sharing (Windows 32), or a file deleted
    /// while another SMB client still holds it open (pending deletion: Windows 5) (spec §3.13
    /// items 13, 15).
    Locked,
    /// A `.~fin-*.tmp` or sync-client temp file.
    Temp,
}

/// What a foreign file decodes to, for import into quarantine (spec §3.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForeignContent {
    Segment(Arc<Segment>),
    Snapshot(SnapHeader),
    Newer {
        min_reader: u32,
    },
    /// Carries a Finisher magic but does not verify.
    Damaged(String),
    UnsupportedHash,
}

/// One classified file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A verified segment whose name, directory and header agree.
    Segment {
        branch: String,
        name: SegmentName,
        seg: Arc<Segment>,
    },
    /// A verified snapshot. The body was decoded to check the trailer, then dropped.
    Snapshot {
        branch: String,
        name: SnapName,
        header: SnapHeader,
        /// `blake3:<64 hex>` of the file.
        hash: String,
    },
    /// A compaction manifest (`compaction/<ulid>.json`), not read by the scan.
    Manifest {
        path: PathBuf,
        name: ManifestName,
    },
    NotArrived {
        path: PathBuf,
        why: NotArrivedWhy,
    },
    /// Anything else. `conflict_copy` is `Some` for a known provider pattern, or
    /// `Some(Unknown)` for a Finisher file stored under a name that is not its own.
    /// `content` is the decoded Finisher file, if it is one.
    Foreign {
        path: PathBuf,
        conflict_copy: Option<Provider>,
        content: Option<ForeignContent>,
    },
    /// Needs a newer Finisher (`minReaderVersion` above ours).
    Newer {
        path: PathBuf,
        min_reader: u32,
    },
    /// A canonically named file that decodes as `Corrupt` (or is too large). The spec treats
    /// damage as not arrived until the file stops changing for 60 s, which needs state across
    /// scans; `len` and `modified` let the caller track that.
    Damaged {
        path: PathBuf,
        reason: String,
        len: u64,
        modified: Option<SystemTime>,
    },
    /// A newer format revision uses a hash algorithm this code does not know
    /// (`UNSUPPORTED_HASH`).
    UnsupportedHash {
        path: PathBuf,
    },
    /// A read failed for a reason that is not transient (permissions, I/O error, a cloud
    /// file that cannot be fetched). The rest of the scan is unaffected.
    Unreadable {
        path: PathBuf,
        error: String,
    },
}

#[derive(Clone)]
struct Cached {
    len: u64,
    modified: SystemTime,
    /// `file::file_identity` when cached: a file replaced under the same name (a sync client's
    /// rename over it, with the remote's length and mtime) is read again.
    id: Option<(u64, u128)>,
    entry: Entry,
}

/// A scan in progress.
struct Walk {
    /// The cache the scan started from (a shared snapshot: entries are verified write-once
    /// files, valid whoever reads them).
    old: Arc<HashMap<PathBuf, Cached>>,
    new: HashMap<PathBuf, Cached>,
    out: Vec<Entry>,
}

#[derive(Clone, Copy)]
enum Place<'a> {
    /// Directly in `.finisher/`.
    Root,
    /// Directly in `segments/` or `snapshots/`, outside any branch directory.
    Loose,
    Seg(&'a str),
    Snap(&'a str),
    /// In a sync client's copy of a branch directory under `segments/` (spec §3.6.1, Gitea
    /// #50): every file is a conflict copy of that provider's.
    Conflicted(Provider),
    /// Directly in `compaction/`.
    Compaction,
    /// Directly in `leases/`.
    Leases,
}

/// A scanner that remembers verified files between polls.
#[derive(Default, Clone)]
pub struct Scanner {
    cache: Arc<HashMap<PathBuf, Cached>>,
    /// What the last [`Scanner::scan_branch_dirs`] found: its directories and their entries,
    /// for the cache that owns them (`dirs::settle_dirs`, `dirs::adopt_dirs`).
    dirs_found: Option<(Vec<PathBuf>, HashMap<PathBuf, Cached>)>,
    /// The cache the last full walk started from: what another pass added to the store's cache
    /// since is kept when this one replaces it (`dirs::keep_since`).
    walked_from: Option<Arc<HashMap<PathBuf, Cached>>>,
    /// Raised: the scan stops before its next segment or snapshot file (`Interrupted`; an
    /// in-session seed rebuild's cancel, `crate::rebuild::live`).
    pub(crate) cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl Scanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Scans `<project_dir>/.finisher/`. A missing directory is an empty result; only a
    /// directory that cannot be listed, or a reserved directory that is a link, fails the
    /// scan. Entries are ordered by directory, then name.
    pub fn scan(&mut self, project_dir: &Path) -> io::Result<Vec<Entry>> {
        self.walk(&LocalFolder::open(project_dir.to_path_buf()), false)
    }

    /// [`Scanner::scan`] of a folder on `kind`, as import and follow need it: fresh. Where the
    /// client caches listings for up to a minute ([`crate::storage_kind::DirCache::refresh`]),
    /// `segments/` and each `segments/<branch>/` are refreshed ([`refresh_listing`]) right
    /// before they are listed.
    pub fn scan_for(&mut self, project_dir: &Path, kind: StorageKind) -> io::Result<Vec<Entry>> {
        let cache = crate::storage_kind::dir_cache(project_dir, kind);
        self.scan_folder_for(&LocalFolder::open(project_dir.to_path_buf()), cache)
    }

    /// [`Scanner::scan`] of `folder`'s `.finisher/` (entry paths are its
    /// [`SegmentStore::describe`]).
    pub fn scan_folder(&mut self, folder: &dyn SegmentStore) -> io::Result<Vec<Entry>> {
        self.walk(folder, false)
    }

    /// [`Scanner::scan_for`] of `folder`, whose directory cache is `cache`.
    pub fn scan_folder_for(
        &mut self,
        folder: &dyn SegmentStore,
        cache: crate::storage_kind::DirCache,
    ) -> io::Result<Vec<Entry>> {
        self.walk(folder, cache.refresh)
    }

    /// The scan, refreshing the segment listings first when `refresh`.
    fn walk(&mut self, folder: &dyn SegmentStore, refresh: bool) -> io::Result<Vec<Entry>> {
        let mut w = Walk {
            old: self.cache.clone(),
            new: HashMap::new(),
            out: Vec::new(),
        };
        let base = FolderKey::dot();
        let mut listed = vec![base.clone()];
        for it in list(folder, &base)? {
            if it.meta.what != What::Dir {
                file::entry(&mut w, folder, &it, Place::Root);
            }
        }
        for (sub, is_seg) in [
            (FolderKey::segments_root(), true),
            (FolderKey::snapshots_root(), false),
        ] {
            let refresh = refresh && is_seg;
            listed.push(sub.clone());
            if refresh {
                // The probe is a write: never through a link.
                folder.validate(std::slice::from_ref(&sub))?;
                folder.refresh_listing(&sub);
            }
            for it in list(folder, &sub)? {
                if it.meta.what != What::Dir {
                    file::entry(&mut w, folder, &it, Place::Loose);
                    continue;
                }
                // A name that is not a key (not UTF-8: its listed name is lossy) is neither a
                // branch nor a copy of one.
                let name = it.key.as_ref().and_then(FolderKey::name);
                let Some((branch, dir)) = name.filter(|b| valid_branch(b)).zip(it.key.clone())
                else {
                    // A sync client's copy of a branch directory (`main (conflicted copy)`)
                    // is a conflict copy; it is not entered.
                    let conflict_copy = name.and_then(crate::conflict_names::classify_branch_dir);
                    w.out.push(Entry::Foreign {
                        path: it.path.clone(),
                        conflict_copy,
                        content: None,
                    });
                    // A conflicted segments directory is entered, one level, so the
                    // records of its segments reach quarantine like any conflict copy's
                    // (one whose name is not a key cannot be: its files stay unread).
                    if let Some((p, dir)) = conflict_copy.filter(|_| is_seg).zip(it.key.as_ref()) {
                        file::conflicted_dir(&mut w, folder, dir, &it.path, p);
                    }
                    continue;
                };
                listed.push(dir.clone());
                if refresh {
                    folder.validate(std::slice::from_ref(&dir))?;
                    folder.refresh_listing(&dir);
                }
                for f in list(folder, &dir)? {
                    self.check_cancel()?;
                    if f.meta.what != What::Dir {
                        let place = if is_seg {
                            Place::Seg(branch)
                        } else {
                            Place::Snap(branch)
                        };
                        file::entry(&mut w, folder, &f, place);
                    }
                }
            }
        }
        let compaction = FolderKey::compaction();
        listed.push(compaction.clone());
        for it in list(folder, &compaction)? {
            if it.meta.what == What::Dir {
                w.out.push(Entry::Foreign {
                    path: it.path,
                    conflict_copy: None,
                    content: None,
                });
            } else {
                file::entry(&mut w, folder, &it, Place::Compaction);
            }
        }
        listed.push(FolderKey::devices());
        file::device_copies(&mut w, folder)?;
        listed.push(FolderKey::leases());
        file::lease_files(&mut w, folder)?;
        // A link swapped in while the files were read: nothing read through it is used.
        folder.validate(&listed)?;
        self.walked_from = Some(w.old);
        self.cache = Arc::new(w.new);
        Ok(w.out)
    }
}

/// An uncached scan: see [`Scanner::scan`].
pub fn scan(project_dir: &Path) -> io::Result<Vec<Entry>> {
    Scanner::new().scan(project_dir)
}

/// Makes the client drop its cached listing of `dir` by creating and removing a file in it:
/// on macOS smbfs a change made through this machine invalidates that directory's cache at
/// once (measured; a `stat` of the directory does not); on a Linux NFS mount without
/// close-to-open the create's reply carries the directory's new attributes, which do the same
/// ([`crate::storage_kind::DirCache::on`]). Best effort: any failure (a read-only share, a
/// missing directory) is ignored and the listing may then be up to a minute old, which only
/// delays following; the ordering rule never relies on this
/// ([`crate::storage_kind::DirCache::window`]). The file has a temp name ([`crate::names::temp_name`]), which
/// every reader skips and the holder's temp sweep removes if a crash leaves it. Returns the
/// probe if it was created but could not be removed (outside `.finisher/` nothing sweeps it:
/// the caller does).
pub(crate) fn refresh_listing(dir: &Path) -> Option<PathBuf> {
    let path = dir.join(crate::names::temp_name());
    note_refresh();
    let created = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .is_ok();
    (created && (keep_probe() || fs::remove_file(&path).is_err())).then_some(path)
}

/// `main` or `br<digits>`, optionally `_<tag>` (spec §3.3, §4.9.1).
pub(crate) fn valid_branch(b: &str) -> bool {
    b == "main" || fin_core::branch::id_number(b).is_some()
}

/// One listed entry the scan classifies.
pub(super) struct Item {
    /// Where it is ([`SegmentStore::describe`]; for a name that is not a key, the
    /// directory's path joined with the name as the OS spells it, [`crate::folder::Listed::os_name`]).
    pub(super) path: PathBuf,
    pub(super) key: Option<FolderKey>,
    pub(super) meta: Meta,
}

/// `dir`'s entries with their metadata (links not followed), sorted by name. A missing
/// directory (or a file) is empty; an entry that vanishes mid-listing (a writer's temp file
/// renamed) is skipped; any other entry error, then a failure of the listing itself, fails.
/// `dir` or a directory above it up to `.finisher` that is a link, before or after the
/// listing, is an error ([`SegmentStore::validate`]).
fn list(folder: &dyn SegmentStore, dir: &FolderKey) -> io::Result<Vec<Item>> {
    folder.validate(std::slice::from_ref(dir))?;
    let listing = match folder.list(dir) {
        Ok(l) => l,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(vec![]);
        }
        Err(e) => return Err(e),
    };
    let base = folder.describe(dir);
    let mut v = Vec::new();
    for l in listing.entries {
        let path = l
            .key
            .as_ref()
            .map_or_else(|| base.join(&l.os_name), |k| folder.describe(k));
        #[cfg(any(test, feature = "test-hooks"))]
        if is_hidden(&path) {
            continue;
        }
        match l.meta {
            Ok(meta) => v.push(Item {
                path,
                key: l.key,
                meta,
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    if let Some(e) = listing.cut_short {
        return Err(e);
    }
    folder.validate(std::slice::from_ref(dir))?;
    Ok(v)
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static HOOKED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
    static LOCKED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
    static PENDING_DELETE: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
    static READS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static REFRESHES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static KEEP_PROBES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test hook: on this thread, [`refresh_listing`] leaves its probe file in place, as when
/// removing it fails.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn keep_refresh_probes_for_test(keep: bool) {
    KEEP_PROBES.with(|k| k.set(keep));
}

fn keep_probe() -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    if KEEP_PROBES.with(std::cell::Cell::get) {
        return true;
    }
    false
}

pub(crate) fn hooked_placeholder(path: &Path) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    return HOOKED.with(|h| h.borrow().iter().any(|p| p == path));
    #[cfg(not(any(test, feature = "test-hooks")))]
    {
        let _ = path;
        false
    }
}

/// Whether a read of `path` fails as with a transient error (test hooks [`lock_for_test`],
/// [`pending_deletion_for_test`]).
fn hooked_locked(path: &Path) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    return LOCKED.with(|h| h.borrow().iter().any(|p| p == path)) || hooked_pending_deletion(path);
    #[cfg(not(any(test, feature = "test-hooks")))]
    {
        let _ = path;
        false
    }
}

/// Whether a stat of `path` fails as for a file pending deletion (test hook
/// [`pending_deletion_for_test`]).
fn hooked_pending_deletion(path: &Path) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    return PENDING_DELETE.with(|h| h.borrow().iter().any(|p| p == path));
    #[cfg(not(any(test, feature = "test-hooks")))]
    {
        let _ = path;
        false
    }
}

/// `(len, mtime)` of a file the scan could not use (damaged, incomplete or locked), read
/// again after the scan to tell whether it changes; `(0, None)` when even a stat fails, as on
/// Windows for a file pending deletion (`crate::verify::DamageSeen::observe`). `path` is a
/// scan entry's (`folder.describe` of its key).
pub(crate) fn stat_now(folder: &dyn SegmentStore, path: &Path) -> (u64, Option<SystemTime>) {
    if hooked_pending_deletion(path) {
        return (0, None);
    }
    let m = folder
        .key_at(path)
        .and_then(|k| folder.stat(&k).ok().flatten());
    (m.as_ref().map_or(0, |m| m.len), m.and_then(|m| m.modified))
}

/// Test hook: on this thread, scans read `path` as momentarily locked (a transient error, as
/// a Windows sharing violation or a file pending deletion that another client holds open);
/// `false` undoes it.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn lock_for_test(path: &Path, locked: bool) {
    LOCKED.with(|h| {
        let mut h = h.borrow_mut();
        h.retain(|p| p != path);
        if locked {
            h.push(path.to_path_buf());
        }
    });
}

/// Test hook: on this thread, `path` behaves as a file deleted while another client still
/// holds it open (Windows: pending deletion): it is still listed, but every read fails as
/// with a transient error and a stat after the listing fails too, so it is seen without
/// length or mtime. `false` undoes it.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn pending_deletion_for_test(path: &Path, pending: bool) {
    PENDING_DELETE.with(|h| {
        let mut h = h.borrow_mut();
        h.retain(|p| p != path);
        if pending {
            h.push(path.to_path_buf());
        }
    });
}

fn note_read() {
    #[cfg(any(test, feature = "test-hooks"))]
    READS.with(|n| n.set(n.get() + 1));
}

fn note_refresh() {
    #[cfg(any(test, feature = "test-hooks"))]
    REFRESHES.with(|n| n.set(n.get() + 1));
}

/// Test hook: scans on this thread treat `path` as a cloud-sync placeholder.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn mark_placeholder(path: &Path) {
    HOOKED.with(|h| h.borrow_mut().push(path.to_path_buf()));
}

/// A placeholder at `path` was read through, which hydrates it. Real placeholders lose their
/// placeholder state by themselves; under test hooks this forgets a [`mark_placeholder`].
pub(crate) fn hydrated(path: &Path) {
    #[cfg(any(test, feature = "test-hooks"))]
    HOOKED.with(|h| h.borrow_mut().retain(|p| p != path));
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = path;
}

/// Test hook: forgets every [`mark_placeholder`] on this thread.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn clear_placeholders() {
    HOOKED.with(|h| h.borrow_mut().clear());
}

/// Test hook: how many file reads scans on this thread have made.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn reads() -> u32 {
    READS.with(std::cell::Cell::get)
}

/// Test hook: how many listing refreshes ([`refresh_listing`]) this thread has attempted.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn refreshes() -> u32 {
    REFRESHES.with(std::cell::Cell::get)
}

#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "test-hooks"))]
mod hidden;
#[cfg(any(test, feature = "test-hooks"))]
use hidden::is_hidden;
#[cfg(any(test, feature = "test-hooks"))]
pub use hidden::{hide_for_test, unhide_for_test};
