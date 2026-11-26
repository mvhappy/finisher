//! `finisher.project.json` (sub-project 4 spec §3.4): the one file of the project folder that
//! is replaced rather than written once. It is written temp-then-rename ([`write`]), at
//! create and when settings change, and by the lease holder's backfill
//! ([`Store::open`](crate::Store::open); never into an old layout).
//!
//! Fields:
//! - `id`, `name`, `schemaVersion` (sub-project 2), `minSchemaVersion` (arch D39, absent
//!   while it equals `schemaVersion`): a file whose floor is above this code's model opens
//!   read-only (`NEWER_FORMAT`), like a newer `minReaderVersion`;
//! - `formatVersion`, `minReaderVersion` ([`FORMAT_VERSION`], [`MIN_READER_VERSION`]): a file
//!   whose `minReaderVersion` is above ours opens read-only (`NEWER_FORMAT`); one whose
//!   `formatVersion` is below ours (absent counts as 1: a sub-project 2 file) is an old
//!   layout and opens read-only (`OLD_LAYOUT`, spec §4.9.5; no conversion). `NEWER_FORMAT`
//!   wins over `OLD_LAYOUT`. Format 2 (U2 stage 1) adds `.finisher/devices/`, format 3 (U2
//!   stage 2) per-branch logs and format-4 segments, format 4 (U2 stage 3) per-branch leases
//!   (`.finisher/leases/<branch>.json`, created by the first lease);
//! - `storage`: the storage kind detected when the file was written (informational only;
//!   every open detects again);
//! - `storageOverride`: the user's choice of storage kind (Task 10);
//! - `genesis`: what the rev-0 project is built from ([`Genesis`]). A server with no database
//!   rebuilds the project from it plus the folder's segments (spec §3.8).
//!
//! Fields this version does not know are kept when the file is rewritten.
//!
//! Reading retries a missing file for up to [`READ_RETRY`] (15 s) once the folder holds
//! `.finisher/`: Windows can report a just-renamed file missing for about 5 s (spec §3.4).
//! On a network share a folder that shows neither (a project another host has just created)
//! is retried for up to [`NETWORK_RETRY`] (12 s): a client that looked the path up before
//! keeps answering "not found" from its cache for a while (measured: Windows ~4.9 s, its
//! not-found cache, once the path and `.finisher/` were looked up; macOS smbfs 0.4–2.4 s
//! after listing the parent or looking the path up). On macOS network shares
//! each retry first refreshes the listings of the folder's parent and the folder (at most once
//! a second, `scan::refresh_listing`), which shows the new folder at once there; on Windows
//! that does not help, so only the wait does. On a macOS share a folder whose parent is hidden
//! too is retried the same way, its grandparent's listing refreshed as well (#58). Anywhere
//! else (local disks, sync folders: a typo) a folder without `.finisher/` fails at once.
//! Transient errors ([`crate::fsio::is_transient`]: Windows sharing violations and access
//! denied while another process replaces the file, `EINTR`/`EAGAIN`/`EBUSY`/`ESTALE`) are
//! retried for the same 15 s.

mod fields;

pub use fields::{FORMAT_VERSION, Genesis, MIN_READER_VERSION, ProjectFile, genesis_hash};
pub(crate) use fields::{db_genesis_hash, genesis_from, genesis_mismatch, genesis_of};

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use fin_core::{CoreError, SCHEMA_VERSION};
use serde_json::json;

use crate::StoreError;
use crate::folder::{FolderKey, LocalFolder, PublishError, ReadHow, RootProbes, SegmentStore};
use crate::paths::PROJECT_FILE;

/// How long a missing project file is retried once the folder holds `.finisher/`.
pub const READ_RETRY: Duration = Duration::from_secs(15);
const RETRY_EVERY: Duration = Duration::from_millis(100);
/// How long a project file that a network share does not show at all is retried.
pub const NETWORK_RETRY: Duration = Duration::from_secs(12);
/// Listings are refreshed at most this often while retrying.
const REFRESH_EVERY: Duration = Duration::from_secs(1);

/// Test hook: the read retry window (`None`: [`READ_RETRY`]).
static RETRY_MS: AtomicU64 = AtomicU64::new(u64::MAX);

/// Test hook: how long a missing project file is retried.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn set_read_retry_for_test(d: Duration) {
    RETRY_MS.store(
        u64::try_from(d.as_millis()).unwrap_or(u64::MAX - 1),
        Ordering::SeqCst,
    );
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static NETWORK: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

/// Test hook: on this thread, every folder counts as on a macOS network share whose missing
/// project file is retried for `window` (instead of [`NETWORK_RETRY`]); `None` undoes it.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn network_for_test(window: Option<Duration>) {
    NETWORK.with(|n| n.set(window));
}

/// The test hook of [`network_for_test`] on this thread (`folder::LocalFolder`).
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) fn network_hook() -> Option<Duration> {
    NETWORK.with(std::cell::Cell::get)
}

fn retry_window() -> Duration {
    match RETRY_MS.load(Ordering::SeqCst) {
        u64::MAX => READ_RETRY,
        ms => Duration::from_millis(ms),
    }
}

/// Reads and checks `<project_dir>/finisher.project.json` (module docs for the retry).
pub fn read_project_file(project_dir: &Path) -> Result<ProjectFile, StoreError> {
    read(
        &LocalFolder::open(project_dir.to_path_buf()),
        retry_window(),
    )
}

/// [`read_project_file`] of `folder`.
pub(crate) fn read_in(folder: &dyn SegmentStore) -> Result<ProjectFile, StoreError> {
    read(folder, retry_window())
}

/// [`read_project_file`] without the retry.
pub(crate) fn read_project_file_once(project_dir: &Path) -> Result<ProjectFile, StoreError> {
    read(
        &LocalFolder::open(project_dir.to_path_buf()),
        Duration::ZERO,
    )
}

/// [`read_in`] without the retry.
pub(crate) fn read_once_in(folder: &dyn SegmentStore) -> Result<ProjectFile, StoreError> {
    read(folder, Duration::ZERO)
}

fn read(folder: &dyn SegmentStore, retry: Duration) -> Result<ProjectFile, StoreError> {
    let key = FolderKey::project_file();
    let path = folder.describe(&key);
    let invalid = |why: String| {
        CoreError::new(
            "PROJECT_INVALID",
            format!("{} is not a valid project file: {why}", path.display()),
        )
        .with_details(json!({ "path": path.to_string_lossy() }))
    };
    let started = Instant::now();
    let mut network: Option<(Duration, bool)> = None;
    let mut refreshed: Option<Instant> = None;
    let mut left = RootProbes::default();
    let bytes = loop {
        // The once-only read (each poll's reread, under the store's mutex) never waits out a
        // placeholder's download: a failed reread changes nothing.
        let how = if retry.is_zero() {
            ReadHow::Plain
        } else {
            ReadHow::Hydrating
        };
        match folder.read(&key, how) {
            Ok(b) => break b,
            Err(e)
                if started.elapsed() < retry
                    && ((e.kind() == std::io::ErrorKind::NotFound
                        && folder.is_dir(&FolderKey::dot()))
                        || crate::fsio::is_transient(&e)) =>
            {
                std::thread::sleep(RETRY_EVERY);
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && !retry.is_zero()
                    && started.elapsed()
                        < network.get_or_insert_with(|| folder.missing_file_retry()).0 =>
            {
                if network.is_some_and(|n| n.1)
                    && refreshed.is_none_or(|t| t.elapsed() >= REFRESH_EVERY)
                {
                    folder.refresh_root(&mut left);
                    refreshed = Some(Instant::now());
                    continue;
                }
                std::thread::sleep(RETRY_EVERY);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(CoreError::new(
                    "PROJECT_NOT_FOUND",
                    format!(
                        "no {PROJECT_FILE} in {}",
                        folder.describe(&FolderKey::root()).display()
                    ),
                )
                .with_details(json!({ "path": path.to_string_lossy() }))
                .with_fix(
                    "create the project first, or pass the folder that holds finisher.project.json",
                )
                .into());
            }
            Err(e) => return Err(StoreError::io(&path)(e)),
        }
    };
    let file: ProjectFile = serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
    // The id names a directory under the server data dir: accept only a lowercase ULID.
    if file.id.len() != 26
        || !file
            .id
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    {
        return Err(invalid(format!("id {:?} is not a lowercase ULID", file.id)).into());
    }
    // A newer schema version opens read-only ([`ProjectFile::is_newer`]); 0 never existed.
    if file.schema_version == 0 {
        return Err(CoreError::new("SCHEMA_VERSION", format!("project schema version {} is not supported", file.schema_version))
            .with_details(json!({ "expected": SCHEMA_VERSION, "actual": file.schema_version, "path": path.to_string_lossy() }))
            .into());
    }
    Ok(file)
}

/// The project file's bytes as [`write`] and `collect.rs` write them.
pub(crate) fn encode(file: &ProjectFile) -> Result<Vec<u8>, StoreError> {
    let mut bytes = serde_json::to_vec_pretty(file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Writes `file` to `finisher.project.json`, temp-then-rename.
pub(crate) fn write(folder: &dyn SegmentStore, file: &ProjectFile) -> Result<(), StoreError> {
    let key = FolderKey::project_file();
    let bytes = encode(file)?;
    match folder.publish_replacing(&key, &bytes, &mut || Ok(())) {
        Ok(()) => Ok(()),
        Err(PublishError::Io(e)) => Err(folder.unwritable(&key)(e)),
        Err(PublishError::Refused(e)) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests;
