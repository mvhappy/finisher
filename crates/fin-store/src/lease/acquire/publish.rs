//! Creating `lease.json`, the only time it is ever created ([`create_record`]).
//!
//! Never replacing one: two acquirers can both get here (the claims alone do not prevent it:
//! acquirers whose views differ claim different epochs), so the step that gives the record
//! its name must be decided by the file system or file server, as `create_new` is. And, where
//! possible, never leaving a partial record: a short `lease.json` reads as damaged to
//! everyone, and a damaged record is never taken over automatically.
//!
//! The whole record is staged in a temp file and fsynced, then published:
//! - **Unix:** `link(tmp, lease.json)`, which never replaces: decided by the server on NFS
//!   (`LINK`) and SMB (`FileLinkInformation` with `ReplaceIfExists` 0), and by the kernel
//!   locally. No-replace *renames* are not used: Linux cifs enforces `RENAME_NOREPLACE` only
//!   by a local lookup and sends the rename with `ReplaceIfExists` 1, and `renamex_np`'s
//!   `RENAME_EXCL` on macOS smbfs is no better known.
//! - **Windows:** `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`, which is
//!   `FileRenameInformation` with `ReplaceIfExists` 0 on SMB, decided by the server.
//! - **No hard links** (`link` unsupported or refused, e.g. FAT/exFAT, macOS smbfs, some NAS
//!   shares answering `EACCES`): the name by `create_new` (exclusive, decided by the file
//!   server), left empty, then the staged record `rename`d over it, expected to replace our
//!   own empty file in one step (to be measured in Task 19; #55, folded-in #56). A crash between the two leaves an empty
//!   `lease.json`, which reads as no record ([`Seen::Placeholder`]): held by the newest claim
//!   (or its own age) and taken over automatically once stale, like a claim without a record,
//!   never a short record that only `takeover --confirm` clears. A share that refuses that
//!   rename gets the record written into the empty file instead, as before (a crash mid-write
//!   can leave a short record there). Misreading a refusal as "unsupported" never costs
//!   exclusivity: `create_new` fails on an existing name.
//!
//! An empty `lease.json` judged stale is replaced the same way ([`replace_placeholder`]): not
//! exclusively, as a stale record is overwritten, after the same claim and re-read steps.
//!
//! Crash-safe, then: local disks with hard links (ext4, XFS, Btrfs, APFS, HFS+, NTFS), NFS,
//! Linux cifs to servers with hard links (Windows, Samba), every Windows client, and the
//! fallback wherever the file system's rename over a file is atomic: expected on macOS smbfs
//! and NAS shares (the server renames), to be measured in Task 19 (spec §3.13 item 19);
//! FAT/exFAT have no atomic rename, nor anything else to publish with. Task 19 records which
//! real mounts take which path.

use std::fs::OpenOptions;
use std::io::{self, ErrorKind, Write};
use std::path::Path;

#[cfg(doc)]
use super::super::record::Seen;
use crate::{fsio, names};

/// Creates `dir/lease.json` (`path`) holding `bytes` (module docs). `AlreadyExists` if another
/// record holds the name. An error means our record is not in place: a publish reported as
/// failed that did land (a lost reply) is recognised by reading the record back. The temp
/// file is removed on every path but a crash; [`remove_temps`] sweeps those.
pub(in crate::lease) fn create_record(dir: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = stage(dir, bytes)?;
    #[cfg(any(test, feature = "test-hooks"))]
    if super::super::hooks::faults(dir, |f| std::mem::take(&mut f.crash_before_publish)) {
        return Err(io::Error::other(
            "injected crash before publishing lease.json",
        ));
    }
    let published = match publish(dir, &tmp, path) {
        Err(e) if e.kind() == ErrorKind::Unsupported => name_then_move(dir, &tmp, path, bytes),
        other => other,
    };
    let _ = std::fs::remove_file(&tmp);
    published_or_ours(dir, path, bytes, published)
}

/// Replaces the empty `lease.json` at `path` (judged stale, re-read empty) by `bytes`: staged
/// whole and renamed over it (module docs).
pub(in crate::lease) fn replace_placeholder(
    dir: &Path,
    path: &Path,
    bytes: &[u8],
) -> io::Result<()> {
    let tmp = stage(dir, bytes)?;
    let moved = move_over(&tmp, path, bytes);
    let _ = std::fs::remove_file(&tmp);
    published_or_ours(dir, path, bytes, moved)
}

/// `bytes` staged whole in a fsynced temp file in `dir`.
fn stage(dir: &Path, bytes: &[u8]) -> io::Result<std::path::PathBuf> {
    crate::reserved::no_links(dir)?;
    let tmp = dir.join(names::temp_name());
    let staged = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            fsio::sync_file(&file)
        });
    if let Err(e) = staged {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(tmp)
}

fn published_or_ours(dir: &Path, path: &Path, bytes: &[u8], r: io::Result<()>) -> io::Result<()> {
    match r {
        Ok(()) => {
            // Its error is not fatal: the caller reads the record back.
            let _ = fsio::sync_dir(dir);
            Ok(())
        }
        // The name is decided; whether it is ours, the content tells (our epoch is ours alone).
        Err(_) if fsio::read_uncached_once(path).is_ok_and(|now| now == bytes) => Ok(()),
        Err(e) => Err(e),
    }
}

/// `tmp` under the name `path`, never replacing it; `Unsupported` where this cannot be done
/// by the server (module docs).
fn publish(dir: &Path, tmp: &Path, path: &Path) -> io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    if super::super::hooks::faults(dir, |f| f.no_links) {
        return Err(ErrorKind::Unsupported.into());
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = dir;
    #[cfg(unix)]
    {
        std::fs::hard_link(tmp, path).map_err(|e| {
            if fsio::links_unsupported(&e) {
                ErrorKind::Unsupported.into()
            } else {
                e
            }
        })
    }
    #[cfg(windows)]
    {
        fsio::rename_noreplace(tmp, path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (tmp, path);
        Err(ErrorKind::Unsupported.into())
    }
}

/// The fallback of [`create_record`] (module docs): the name by `create_new`, left empty,
/// then the staged `tmp` moved over it. If that fails, the name is removed again while it is
/// still empty: it is ours and young, so nobody else replaces it meanwhile.
fn name_then_move(dir: &Path, tmp: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    drop(OpenOptions::new().write(true).create_new(true).open(path)?);
    #[cfg(any(test, feature = "test-hooks"))]
    if super::super::hooks::faults(dir, |f| std::mem::take(&mut f.crash_after_placeholder)) {
        return Err(io::Error::other("injected crash after naming lease.json"));
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = dir;
    let moved = move_over(tmp, path, bytes);
    if moved.is_err() && fsio::read_uncached_once(path).is_ok_and(|now| now.is_empty()) {
        let _ = std::fs::remove_file(path);
    }
    moved
}

/// `tmp` renamed over the empty `lease.json` at `path`. A rename reported as failed whose
/// record is ours on reading back landed; a transient error ([`fsio::is_transient`]) is
/// retried as reads are: that covers Windows refusing it while another process holds
/// `lease.json` open (`ERROR_ACCESS_DENIED`, `ERROR_SHARING_VIOLATION`). Only a rename the
/// share refuses ([`rename_refused`]; on Unix that includes `EACCES`/`EPERM`) falls back to
/// writing `bytes` into the empty file (not crash-safe; the file is emptied again if that
/// write fails, as it was never valid); any other error fails this attempt.
fn move_over(tmp: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut attempt = 0;
    loop {
        match rename(tmp, path) {
            Ok(()) => return Ok(()),
            Err(_) if fsio::read_uncached_once(path).is_ok_and(|now| now == bytes) => {
                return Ok(());
            }
            Err(e) if attempt < fsio::RETRIES && fsio::is_transient(&e) => {
                attempt += 1;
                std::thread::sleep(fsio::RETRY_DELAY);
            }
            Err(e) if rename_refused(&e) => break,
            Err(e) => return Err(e),
        }
    }
    let mut file = OpenOptions::new().write(true).open(path)?;
    let result = file.write_all(bytes).and_then(|()| fsio::sync_file(&file));
    if result.is_err() {
        let _ = file.set_len(0);
    }
    result
}

/// Whether a rename error means the file system or share will not rename over a file (as
/// opposed to a failure of this attempt): unsupported, or refused with `EACCES`/`EPERM`.
fn rename_refused(e: &io::Error) -> bool {
    if matches!(
        e.kind(),
        ErrorKind::Unsupported | ErrorKind::PermissionDenied
    ) {
        return true;
    }
    #[cfg(unix)]
    return e
        .raw_os_error()
        .is_some_and(|c| [libc::ENOTSUP, libc::EOPNOTSUPP, libc::ENOSYS].contains(&c));
    #[cfg(not(unix))]
    false
}

/// `std::fs::rename`; a test may make the share refuse it (`refuse_rename_for_test`) or the
/// file busy (`busy_renames_for_test`).
fn rename(tmp: &Path, path: &Path) -> io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(dir) = path.parent()
        && let Some(e) = super::super::hooks::faults(dir, |f| {
            f.renames += 1;
            if f.busy_renames > 0 {
                f.busy_renames -= 1;
                Some(super::super::hooks::busy_error())
            } else {
                f.refuse_rename.then(|| ErrorKind::PermissionDenied.into())
            }
        })
    {
        return Err(e);
    }
    std::fs::rename(tmp, path)
}

/// Best effort, once we hold the lease: removes temp files in `dir` left by a
/// [`create_record`] that crashed. Only that writes temp files directly in `.finisher/`, and
/// with `lease.json` in place any creation still in progress fails anyway.
pub(in crate::lease) fn remove_temps(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if e.file_name().to_str().is_some_and(names::is_temp)
            && crate::reserved::no_links(dir).is_ok()
        {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// [`remove_temps`] for `leases/`, which every branch's acquisition publishes in: only the
/// temps older than `older_ms` by their mtime in server time (`server_now`), so another
/// branch's publish in flight keeps its temp; none without server time.
pub(in crate::lease) fn remove_old_temps(dir: &Path, server_now: Option<i64>, older_ms: i64) {
    let Some(now) = server_now else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if !e.file_name().to_str().is_some_and(names::is_temp) {
            continue;
        }
        #[cfg(target_os = "linux")]
        let mtime = std::fs::File::open(e.path()).and_then(|f| fsio::modified_on_server(&f));
        #[cfg(not(target_os = "linux"))]
        let mtime = e.metadata().and_then(|m| m.modified());
        let old = mtime.is_ok_and(|m| now - super::super::clock::unix_ms(m) > older_ms);
        if old && crate::reserved::no_links(dir).is_ok() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both ways never replace an existing record, and leave no temp file.
    #[test]
    fn create_record_never_replaces() {
        for no_links in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path();
            if no_links {
                crate::lease::no_hard_links_for_test(dir);
            }
            let path = dir.join(crate::lease::names::RECORD);
            create_record(dir, &path, b"first").unwrap();
            let e = create_record(dir, &path, b"second").unwrap_err();
            assert_eq!(e.kind(), ErrorKind::AlreadyExists, "{no_links}: {e}");
            assert_eq!(std::fs::read(&path).unwrap(), b"first");
            assert_eq!(std::fs::read_dir(dir).unwrap().count(), 1, "{no_links}");
        }
    }
}
