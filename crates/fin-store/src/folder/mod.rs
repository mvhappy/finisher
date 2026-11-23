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
//! calls the store's modules make today. Nothing in the store uses it yet (Tasks 3–5 move the
//! call sites, the ratchet `tests/folder_io_gate.rs` counts what is left).

use std::fmt;
use std::io;
use std::time::SystemTime;

use fin_core::CoreError;

use crate::storage_kind::StorageKind;

#[cfg(any(test, feature = "test-hooks"))]
pub mod conformance;
mod key;
mod local;

pub use key::{FolderKey, KeyError};
pub use local::LocalFolder;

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

/// One entry of [`SegmentStore::list`] or [`SegmentStore::stat`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The entry's key; `None` when its name is not a valid key segment (not UTF-8, or holding
    /// a `\`), which the scan treats as a foreign file.
    pub key: Option<FolderKey>,
    /// The name (lossy where it is not UTF-8), for messages.
    pub name: String,
    pub what: What,
    pub len: u64,
    pub modified: Option<SystemTime>,
    /// Device and inode on Unix; volume serial and file id on Windows (the scan cache's
    /// identity). Only for a regular file that is not a placeholder, in a reserved directory
    /// (where the scan uses it; on Windows it opens the file). `None`: unknown or not asked.
    pub identity: Option<(u64, u128)>,
    /// A cloud-sync placeholder whose data is not local (`fsio::is_placeholder`, or marked by
    /// the scan's test hook).
    pub placeholder: bool,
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

    /// `key` for messages (the path today).
    fn describe(&self, key: &FolderKey) -> String;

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

    /// `key`'s entry, without following a link; `None` if it is missing.
    fn stat(&self, key: &FolderKey) -> io::Result<Option<Listed>>;

    /// The entries directly in `dir`. A missing `dir` (or one that is a file) lists empty; an
    /// entry that vanishes while it is listed is left out. An entry that cannot be read is an
    /// `Err` entry, so each caller keeps its own policy (the scan fails on the first, most
    /// callers skip it): the `Err` entries first, in the order met (a failure of the listing
    /// itself ends it), then the others sorted by name as the OS spells it.
    fn list(&self, dir: &FolderKey) -> io::Result<Vec<io::Result<Listed>>>;

    /// Deletes the file `key`. `NotFound` if it is missing.
    fn remove(&self, key: &FolderKey) -> io::Result<()>;

    /// Removes the folder itself, only if it is still empty (a create that did not happen).
    fn remove_empty_root(&self) -> io::Result<()>;

    /// Makes `dir` and its parents; nothing to do if it exists.
    fn make_dir(&self, dir: &FolderKey) -> io::Result<()>;

    /// Makes the renames in `dir` durable (`fsio::sync_dir`).
    fn sync_dir(&self, dir: &FolderKey) -> io::Result<()>;

    /// Makes the client drop a cached listing of `dir` (`scan::refresh_listing`, best effort).
    /// The probe it created but could not remove, for the caller to [`SegmentStore::remove`].
    fn refresh_listing(&self, dir: &FolderKey) -> Option<FolderKey>;

    /// Checks that what was listed and read under `dirs` was not reached through a link (the
    /// scan's checks after a listing and after the whole walk). `Ok` where there are no links.
    fn validate(&self, dirs: &[FolderKey]) -> io::Result<()>;
}
