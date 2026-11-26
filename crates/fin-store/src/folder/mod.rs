//! The storage seam for the project folder (arch D55, #326; plan
//! `docs/superpowers/plans/2026-11-23-arch-store-seam.md`, Task 2).
//!
//! [`SegmentStore`] is every read, write, listing and delete of Finisher's own files under the
//! project folder: `finisher.project.json` and `.finisher/{segments,snapshots,compaction,
//! devices}/**`, and the listing of the folder that finds conflict copies of the project file.
//! Not the lease's files (`LeaseAuthority`), not server data, not assets. Files are named by
//! [`FolderKey`], a validated relative name; `.finisher` is spelled once, in [`key`].
//!
//! The methods are blocking and return `io::Error` unchanged, so `fsio::is_transient`, the
//! placeholder retry and the callers' error mapping (`StoreError::io`, using
//! [`SegmentStore::describe`]) keep deciding as they do today.
//!
//! [`LocalFolder`] is the only implementation that ships: the same `crate::fsio` and `std::fs`
//! calls the store's modules made before the seam, in the same order. The store reaches the
//! folder only through [`Store::folder`](crate::Store) (the ratchet `tests/folder_io_gate.rs`
//! counts what is left).
//!
//! Links: no method checks for them by itself. A caller runs [`SegmentStore::validate`] where
//! it checked with `reserved::no_links` before the seam, so each call site keeps its own
//! checks, no more and no fewer (`LocalFolder`: `no_links`; a store without links: `Ok`).

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use fin_core::CoreError;

use crate::storage_kind::StorageKind;

#[cfg(any(test, feature = "test-hooks"))]
pub mod conformance;
mod key;
mod local;

pub use key::{FolderKey, KeyError};
pub use local::{LocalFolder, RootProbes};

/// How [`SegmentStore::read`] reads, as the call sites do today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadHow {
    /// Bypassing the client cache, retrying a placeholder's timed-out download
    /// (`fsio::read_uncached`).
    Uncached,
    /// Bypassing the client cache, no retry (`fsio::read_uncached_once`).
    UncachedOnce,
    /// A plain read (`std::fs::read`).
    Plain,
    /// A plain read with the placeholder retry (`fsio::hydrating` around `std::fs::read`).
    Hydrating,
}

/// What a listed name is. A link is [`What::Other`]: it is never followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    File,
    Dir,
    Other,
}

/// What [`SegmentStore::stat`] and a listed entry report about a name (a link not followed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub what: What,
    pub len: u64,
    pub modified: Option<SystemTime>,
    /// A cloud-sync placeholder whose data is not local (`fsio::is_placeholder`, or marked by
    /// the scan's test hook).
    pub placeholder: bool,
    /// The file's identity where reading the metadata gives it for free (device and inode on
    /// Unix); `None`: ask [`SegmentStore::identity`] when it matters.
    pub identity: Option<(u64, u128)>,
}

/// One entry of [`SegmentStore::list`]: named even when its metadata could not be read.
#[derive(Debug)]
pub struct Listed {
    /// The entry's key; `None` when its name is not a valid key segment (not UTF-8, or holding
    /// a `\`), which the scan treats as a foreign file.
    pub key: Option<FolderKey>,
    /// The name (lossy where it is not UTF-8).
    pub name: String,
    /// The name as the OS spells it (what `name` is the lossy form of): the scan joins it to
    /// the directory's path for an entry without a key, so the path names the file itself.
    pub os_name: std::ffi::OsString,
    /// `Err(NotFound)` when the entry went between the listing and its metadata (the scan
    /// leaves it out); another `Err` when its metadata could not be read (the scan fails,
    /// callers that only need names use the name).
    pub meta: io::Result<Meta>,
}

/// One entry of [`SegmentStore::list_names`]: its name and, when asked for, its type; its
/// metadata not read.
#[derive(Debug)]
pub struct Named {
    /// As [`Listed::key`].
    pub key: Option<FolderKey>,
    /// As [`Listed::name`].
    pub name: String,
    /// What the name is (a link: [`What::Other`]), when the listing was asked for types; `Err`
    /// when the type could not be read.
    pub what: Option<io::Result<What>>,
}

/// What [`SegmentStore::list`] (entries [`Listed`]) or [`SegmentStore::list_names`] (entries
/// [`Named`]) found.
#[derive(Debug)]
pub struct Listing<E = Listed> {
    /// Every entry met, sorted by name as the OS spells it (the scan sorts by path).
    pub entries: Vec<E>,
    /// The listing itself failed part way (the directory's iterator): `entries` are those met
    /// before. The scan fails; callers that skip what they cannot read go on. A caller that
    /// fails on the first error checks the entries' `meta` errors before this one, as the
    /// iterator's failure is always met last.
    pub cut_short: Option<io::Error>,
}

impl<E> Default for Listing<E> {
    fn default() -> Self {
        Listing {
            entries: Vec::new(),
            cut_short: None,
        }
    }
}

/// Why [`SegmentStore::publish_replacing`] did not publish. The staged bytes are gone either
/// way and the old content is untouched.
#[derive(Debug)]
pub enum PublishError {
    Io(io::Error),
    /// The `before_publish` check refused (the lease changed since the bytes were staged).
    Refused(CoreError),
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PublishError::Io(e) => e.fmt(f),
            PublishError::Refused(e) => write!(f, "{}: {}", e.code, e.message),
        }
    }
}

impl std::error::Error for PublishError {}

/// The project folder's files, wherever they are kept (module docs).
pub trait SegmentStore: Send + Sync + fmt::Debug {
    /// What the folder is on (`storage_kind`'s verdict), which sets the export and follow
    /// rules.
    fn kind(&self) -> StorageKind;

    /// The directory on this machine's filesystem the folder is, when it is one
    /// ([`LocalFolder`], or a wrapper around one). Until the lease has its own seam
    /// (`LeaseAuthority`, plan Tasks 6–7) a store needs it: the lease lives beside the files.
    fn local_root(&self) -> Option<&std::path::Path>;

    /// Where `key` is, for messages, errors and scan entries: its path on a filesystem (a
    /// store without paths gives a path-shaped name).
    fn describe(&self, key: &FolderKey) -> PathBuf;

    /// Writes `key` once (`fsio::write_once`): `AlreadyExists` if the name exists, whatever its
    /// bytes, and the existing content is untouched. An error after the bytes are in place is
    /// possible, so callers verify by reading back.
    fn put_once(&self, key: &FolderKey, bytes: &[u8]) -> io::Result<()>;

    /// Replaces `key` as a whole (the project file only): stages and syncs `bytes`, calls
    /// `before_publish` (the lease check between the sync and the publish), then publishes
    /// and syncs the directory. The staged bytes are removed on any error.
    fn publish_replacing(
        &self,
        key: &FolderKey,
        bytes: &[u8],
        before_publish: &mut dyn FnMut() -> Result<(), CoreError>,
    ) -> Result<(), PublishError>;

    /// The whole content of `key`. `NotFound` if it is missing.
    fn read(&self, key: &FolderKey, how: ReadHow) -> io::Result<Vec<u8>>;

    /// Reads `key` to its end, keeping nothing (a placeholder's download); the byte count.
    fn read_through(&self, key: &FolderKey) -> io::Result<u64>;

    /// `key`'s metadata, without following a link; `None` if it is missing.
    fn stat(&self, key: &FolderKey) -> io::Result<Option<Meta>>;

    /// The file's identity for the scan's cache: device and inode on Unix, volume serial and
    /// file id on Windows (which opens the file: asked only for a regular file that is not a
    /// placeholder). `None`: missing, or unknown (a store without identities).
    fn identity(&self, key: &FolderKey) -> io::Result<Option<(u64, u128)>>;

    /// The entries directly in `dir` with their metadata ([`Listing`]; links not followed).
    /// A missing `dir` is `NotFound`, one that is a file another error (as `read_dir`): each
    /// caller keeps its own policy for both, as for each entry's outcome.
    fn list(&self, dir: &FolderKey) -> io::Result<Listing>;

    /// [`Self::list`] without reading each entry's metadata: names, and their types when
    /// `types` (free where the listing carries them; a filesystem whose listing does not
    /// needs an lstat per entry, so callers that need names only pass `false`).
    fn list_names(&self, dir: &FolderKey, types: bool) -> io::Result<Listing<Named>>;

    /// Whether `dir` is a directory, a link followed (`Path::is_dir`): for the folder itself
    /// and `.finisher`, which may be reached through a link. Any error is `false`.
    fn is_dir(&self, dir: &FolderKey) -> bool;

    /// Deletes the file `key`. `NotFound` if it is missing.
    fn remove(&self, key: &FolderKey) -> io::Result<()>;

    /// Renames `from` to `to` in the same directory, never replacing `to` (`AlreadyExists`),
    /// as `fsio::rename_noreplace`.
    fn rename_noreplace(&self, from: &FolderKey, to: &FolderKey) -> io::Result<()>;

    /// Removes the folder itself, only if it is still empty (a create that did not happen).
    fn remove_empty_root(&self) -> io::Result<()>;

    /// Makes `dir` and its parents; nothing to do if it exists.
    fn make_dir(&self, dir: &FolderKey) -> io::Result<()>;

    /// Makes the renames in `dir` durable (`fsio::sync_dir`).
    fn sync_dir(&self, dir: &FolderKey) -> io::Result<()>;

    /// Makes the client drop a cached listing of `dir` (`scan::refresh_listing`, best effort).
    /// The probe it created but could not remove, for the caller to [`SegmentStore::remove`].
    fn refresh_listing(&self, dir: &FolderKey) -> Option<FolderKey>;

    /// Checks that nothing from `.finisher` down to each of `dirs` is a link (module docs):
    /// called where the store checked with `reserved::no_links` before the seam. `Ok` where
    /// there are no links.
    fn validate(&self, dirs: &[FolderKey]) -> io::Result<()>;

    /// How long a missing project file is retried because a client's cached listing may hide
    /// the folder (a network share), and whether listings are refreshed meanwhile
    /// ([`Self::refresh_root`]). `(ZERO, false)` where nothing caches.
    fn missing_file_retry(&self) -> (Duration, bool);

    /// Drops cached listings that could hide the folder: its parent's and its own (best
    /// effort). Probes that could not be removed go to `left`, which removes them again.
    fn refresh_root(&self, left: &mut RootProbes);
}

/// Which folder a store works on, and where its lease comes from
/// ([`crate::OpenOptions::backends`]). `Default` is the folder at the path the store is given,
/// on the filesystem ([`LocalFolder`]), with the lease in its `.finisher/`.
#[derive(Debug, Clone, Default)]
pub struct Backends {
    /// The project folder's files; `None`: a [`LocalFolder`] at the path.
    pub folder: Option<Arc<dyn SegmentStore>>,
    /// The lease; `None`: lease v3 on the lease's files in the folder at the path
    /// ([`crate::lease::authority::FolderLeaseAuthority`]).
    pub authority: Option<Arc<dyn crate::lease::authority::LeaseAuthority>>,
}

impl dyn SegmentStore + '_ {
    /// The key whose [`SegmentStore::describe`] is `path`: `path` below the folder's own,
    /// segment by segment (`describe` joins the root's path and the key's segments; the
    /// conformance suite checks it). `None` outside the folder or for a name that is not a
    /// key.
    pub(crate) fn key_at(&self, path: &std::path::Path) -> Option<FolderKey> {
        let rel = path.strip_prefix(self.describe(&FolderKey::root())).ok()?;
        let mut key = FolderKey::root();
        for c in rel.components() {
            match c {
                std::path::Component::Normal(s) => key = key.child(s.to_str()?).ok()?,
                _ => return None,
            }
        }
        Some(key)
    }

    /// `.finisher` is a real directory (not missing, not a link, not a file).
    pub(crate) fn dot_is_dir(&self) -> bool {
        self.stat(&FolderKey::dot())
            .is_ok_and(|m| m.is_some_and(|m| m.what == What::Dir))
    }

    /// The real directories directly in `dir` (links are not directories), or none when `dir`
    /// does not validate or cannot be listed (`reserved::subdirs`).
    pub(crate) fn subdirs(&self, dir: &FolderKey) -> Vec<FolderKey> {
        if self.validate(std::slice::from_ref(dir)).is_err() {
            return vec![];
        }
        self.list_names(dir, true)
            .into_iter()
            .flat_map(|l| l.entries)
            .filter(|e| {
                e.what
                    .as_ref()
                    .is_some_and(|w| w.as_ref().is_ok_and(|w| *w == What::Dir))
            })
            .filter_map(|e| e.key)
            .collect()
    }

    /// The highest epoch in a segment name under `.finisher/segments/*/` (0 if none): an
    /// acquisition's floor ([`crate::lease::authority::LeaseContender`]). A listing that fails,
    /// or is cut short, part way is an error (transient), as is a link check that fails other
    /// than on a link or a branch entry whose type cannot be read: each may hide the highest
    /// epoch, and a claim above a floor too low could repeat an epoch (plan Task 7, 7.2). The
    /// error names the directory (relative). A directory that is not there counts as empty;
    /// a link where a directory belongs as before (0, as [`Self::subdirs`]: the link check
    /// refuses the store's own folder I/O).
    pub(crate) fn highest_segment_epoch(&self) -> Result<u64, crate::lease::LeaseLost> {
        self.highest_segment_epoch_in(None)
    }

    /// [`Self::highest_segment_epoch`] of `branch` alone (`.finisher/segments/<branch>/`, spec 4
    /// §4.9.3: epochs are per branch), by the same rules; other branches' entries are not
    /// looked at. A branch's lease floor ([`crate::lease::branch::BranchContender`]).
    #[cfg_attr(not(test), allow(dead_code))] // the store's caller comes with plan Task 6
    pub(crate) fn highest_branch_segment_epoch(
        &self,
        branch: &str,
    ) -> Result<u64, crate::lease::LeaseLost> {
        self.highest_segment_epoch_in(Some(branch))
    }

    fn highest_segment_epoch_in(
        &self,
        branch: Option<&str>,
    ) -> Result<u64, crate::lease::LeaseLost> {
        fn whole<E>(l: io::Result<Listing<E>>) -> io::Result<Vec<E>> {
            match l {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
                Err(e) => Err(e),
                Ok(Listing {
                    cut_short: Some(e), ..
                }) => Err(e),
                Ok(l) => Ok(l.entries),
            }
        }
        let partial = |dir: &FolderKey| {
            let dir = dir.to_string();
            move |e: io::Error| crate::lease::LeaseLost {
                transient: true,
                reason: format!(
                    "cannot list {dir} in full: {e}; fix the folder's permissions or mount"
                ),
            }
        };
        let root = FolderKey::segments_root();
        match self.validate(std::slice::from_ref(&root)) {
            Err(e) if crate::reserved::is_linked(&e) => return Ok(0),
            Err(e) => return Err(partial(&root)(e)),
            Ok(()) => {}
        }
        let mut max = 0;
        for b in whole(self.list_names(&root, true)).map_err(partial(&root))? {
            if branch.is_some_and(|want| b.name != want) {
                continue;
            }
            let is_dir = match b.what {
                Some(Ok(w)) => w == What::Dir,
                Some(Err(e)) => {
                    let e = io::Error::new(e.kind(), format!("the type of {}: {e}", b.name));
                    return Err(partial(&root)(e));
                }
                None => false,
            };
            let Some(key) = b.key.filter(|_| is_dir) else {
                continue;
            };
            for f in whole(self.list_names(&key, false)).map_err(partial(&key))? {
                if f.key.is_some()
                    && let Some(n) = crate::names::SegmentName::parse(&f.name)
                {
                    max = max.max(n.epoch());
                }
            }
        }
        Ok(max)
    }

    /// `StoreError::io` of `key`.
    pub(crate) fn io_err(&self, key: &FolderKey) -> impl FnOnce(io::Error) -> crate::StoreError {
        let path = self.describe(key);
        move |e| crate::StoreError::io(&path)(e)
    }

    /// `crate::unwritable` of `key` (`PROJECT_DIR_UNWRITABLE`).
    pub(crate) fn unwritable(
        &self,
        key: &FolderKey,
    ) -> impl FnOnce(io::Error) -> crate::StoreError {
        let path = self.describe(key);
        move |e| crate::unwritable(&path)(e)
    }
}
