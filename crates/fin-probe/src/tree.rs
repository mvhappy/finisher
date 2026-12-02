//! A project folder's server-owned trees, listed and pruned (plan 7G Task 11, Decision 13:
//! `fin workspace ls|gc`): `workspace/`, `assets/` and `.finisher/tmp/place/`.
//!
//! - [`scan_beneath`] lists the regular files under a folder beneath the root, each with its
//!   identity (device, file id, size, modification time in nanoseconds) and, for the sizes asked
//!   for, its BLAKE3. It reads **relative to folder handles** too (#668, module `scan`): the root
//!   opened once (its identity compared), each folder reached from its parent's handle without
//!   following a link, its names read from that handle and each name examined (and hashed)
//!   relative to it, so a folder swapped for a link mid-scan never shows what the link leads to.
//!   A link, junction or other reparse point is neither listed nor entered. The listing is
//!   advisory: what is deleted is checked again by [`remove_beneath`].
//! - [`remove_beneath`] removes files **relative to an open folder handle**: the root is opened
//!   once (its identity compared, #620), each parent folder is reached from it one folder handle
//!   at a time without following a link (`openat(O_DIRECTORY | O_NOFOLLOW)`; Windows
//!   `NtCreateFile` with the folder as `RootDirectory` and `FILE_OPEN_REPARSE_POINT`), and the
//!   name is unlinked relative to that handle (`unlinkat`; Windows: the name opened as itself
//!   with `DELETE` access, then `FILE_DISPOSITION_INFO_EX`) only while it is still a regular file
//!   with the identity listed. A folder on the way that became a link, or a name that changed,
//!   is skipped (`Changed`), never followed, so a folder swapped for a link between the listing
//!   and the deletion deletes nothing outside it. On Windows a file another process holds open
//!   without sharing deletion is `Busy`.
//! - [`remove_folders_beneath`] removes folders the same way, each only while it is empty (#668:
//!   the folders a gc emptied).

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::path::{Component, Path, PathBuf};

use fin_core::CoreError;
use serde::{Deserialize, Serialize};

use crate::create::{FolderId, refusal, root_handle};
use crate::open::{self, Refused};

#[path = "tree_scan.rs"]
mod scan;
pub use scan::{scan_beneath, scan_beneath_with};

/// A file's identity: what must still hold for it to be removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    /// Relative to the root, `/`-separated, plain components only.
    pub path: String,
    /// Decimal (64-bit values do not fit a JSON number).
    pub dev: String,
    pub ino: String,
    pub size: u64,
    /// Nanoseconds since the Unix epoch, decimal.
    pub mtime_ns: String,
    /// The inode's change time (Unix `st_ctime`; Windows `ChangeTime`), nanoseconds since the
    /// Unix epoch, decimal: a `chmod`, a new hard link or a rename changes it, not the content.
    pub ctime_ns: String,
}

/// One listed file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    #[serde(flatten)]
    pub id: Identity,
    /// 64 lower-case hex digits; only for the sizes asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
}

/// A listing; `truncated` when more files were there than `max`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    pub files: Vec<Listed>,
    pub truncated: bool,
}

/// What became of one file asked to be removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Removed {
    Removed,
    /// Gone, replaced, changed, or reached through a link now: left alone.
    Changed,
    /// Held open by another process that does not share deletion (Windows).
    Busy,
    /// The check or the removal failed (an I/O error other than "gone"): left alone, the
    /// other files still go.
    Failed,
}

/// Which listed files get their BLAKE3.
#[derive(Clone, Debug)]
pub enum Hash {
    /// Those of these sizes.
    Sizes(BTreeSet<u64>),
    /// Those at these paths (relative to the root, `/`-separated).
    Paths(BTreeSet<String>),
}

impl Hash {
    fn wants(&self, path: &str, size: u64) -> bool {
        match self {
            Hash::Sizes(s) => s.contains(&size),
            Hash::Paths(p) => p.contains(path),
        }
    }
}

/// Folders deeper than this are not entered (a listing is for people and agents to read).
pub const MAX_DEPTH: usize = 32;

fn plain(rel: &Path) -> bool {
    rel.components().all(|c| matches!(c, Component::Normal(_)))
}

/// `rel` as `/`-separated text, `None` when a component is not UTF-8.
fn slashed(rel: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = rel.iter().map(|c| c.to_str()).collect();
    parts.map(|p| p.join("/"))
}

/// What a listed identity says, parsed; `None` when it does not parse (never removed).
struct Want {
    dev: u64,
    ino: u64,
    size: u64,
    mtime_ns: i128,
    ctime_ns: i128,
}

impl Want {
    fn of(id: &Identity) -> Option<Want> {
        Some(Want {
            dev: id.dev.parse().ok()?,
            ino: id.ino.parse().ok()?,
            size: id.size,
            mtime_ns: id.mtime_ns.parse().ok()?,
            ctime_ns: id.ctime_ns.parse().ok()?,
        })
    }

    fn same_dev(&self, dev: u64) -> bool {
        // As `FolderId::same`: only the low 32 bits of a Windows volume serial count.
        if cfg!(windows) {
            self.dev & 0xFFFF_FFFF == dev & 0xFFFF_FFFF
        } else {
            self.dev == dev
        }
    }
}

/// Removes each of `files` beneath the canonical `root` as the module docs say, answering what
/// became of each, in order. With `expect`, `root` must still be that folder (otherwise
/// `PATH_NOT_ALLOWED {reason: projectReplaced}` and nothing is removed).
pub fn remove_beneath(
    root: &Path,
    expect: Option<FolderId>,
    files: &[Identity],
) -> Result<Vec<Removed>, CoreError> {
    let handle = root_handle(root, expect).map_err(|r| refusal(r, root, root))?;
    // Each parent folder is opened once, from the root's handle.
    let mut folders: HashMap<PathBuf, Option<File>> = HashMap::new();
    let mut out = Vec::with_capacity(files.len());
    for f in files {
        let rel = PathBuf::from(&f.path);
        let (Some(want), Some(name), true) = (Want::of(f), rel.file_name(), plain(&rel)) else {
            out.push(Removed::Changed);
            continue;
        };
        let parent = rel.parent().unwrap_or(Path::new("")).to_path_buf();
        if !folders.contains_key(&parent) {
            let opened = handle
                .try_clone()
                .map_err(Refused::Io)
                .and_then(|h| open::folder_beneath(h, &parent))
                .ok();
            folders.insert(parent.clone(), opened);
        }
        let Some(dir) = folders.get(&parent).and_then(Option::as_ref) else {
            out.push(Removed::Changed);
            continue;
        };
        // An I/O error on one file is that file's (`Failed`), never the batch's.
        out.push(sys::remove_in(dir, name, &want).unwrap_or(Removed::Failed));
    }
    Ok(out)
}

/// Removes each of `folders` (relative to the canonical `root`, plain components, the deepest
/// first: a caller's order) **while it is empty**, relative to its parent folder's handle reached
/// from the root's without a link (#668: `unlinkat(AT_REMOVEDIR)`; Windows the name opened as
/// itself with `DELETE`, a reparse point refused, then `FILE_DISPOSITION_INFO`). The system
/// refuses a folder that is not empty, atomically; a link, file or anything gone is `Changed`,
/// never followed. A folder above one refused is not tried (`Changed`). Which folders may go is
/// the caller's to decide; this only never removes more than an empty folder.
pub fn remove_folders_beneath(
    root: &Path,
    expect: Option<FolderId>,
    folders: &[String],
) -> Result<Vec<Removed>, CoreError> {
    let handle = root_handle(root, expect).map_err(|r| refusal(r, root, root))?;
    let mut refused: Vec<&str> = Vec::new();
    let mut out = Vec::with_capacity(folders.len());
    for f in folders {
        let rel = PathBuf::from(f);
        let above = refused.iter().any(|r| {
            r.strip_prefix(f.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        });
        let (Some(name), true, false) = (rel.file_name(), plain(&rel), above) else {
            refused.push(f);
            out.push(Removed::Changed);
            continue;
        };
        let parent = rel.parent().unwrap_or(Path::new(""));
        let got = match handle
            .try_clone()
            .map_err(Refused::Io)
            .and_then(|h| open::folder_beneath(h, parent))
        {
            Ok(dir) => sys::rmdir_in(&dir, name).unwrap_or(Removed::Failed),
            Err(_) => Removed::Changed,
        };
        if got != Removed::Removed {
            refused.push(f);
        }
        out.push(got);
    }
    Ok(out)
}

/// Removes the entry `name` (one plain component) from the folder `dir` beneath the canonical
/// `root`: `root` is opened without following a link at it and `dir` (plain components, relative
/// to `root`) reached from its handle one folder at a time, no link or reparse point in any
/// component (as `remove_beneath` reaches a folder); a link anywhere on the way is `PATH_NOT_ALLOWED
/// {reason: symlink}` and nothing behind it is touched. Then the name is removed relative to that
/// folder's handle: Unix `unlinkat`, Windows the name opened as itself with `DELETE`
/// (`FILE_NON_DIRECTORY_FILE`; `FILE_WRITE_ATTRIBUTES` if allowed), then `FILE_DISPOSITION_INFO_EX`
/// ignoring read-only (else `FILE_DISPOSITION_INFO`). What is removed at the name, never followed:
/// on Unix a regular file or a symbolic link of any target (the link itself; unlinking it never
/// touches its target), while a folder, FIFO, socket or device is refused and kept; on Windows a
/// regular file or a file symbolic link (`IO_REPARSE_TAG_SYMLINK`, the link itself), while a
/// folder, a folder link or junction (refused by the open) and any other reparse point (an AF_UNIX
/// socket entry, a mount point, a cloud placeholder) are refused and kept. `Ok(false)`: nothing of
/// that name (8L Task 4: a file command's staged input in its job's `in/`).
pub fn remove_name_in(root: &Path, dir: &Path, name: &std::ffi::OsStr) -> Result<bool, CoreError> {
    let mut parts = Path::new(name).components();
    let one = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    );
    let at = root.join(dir).join(name);
    if !one || !plain(dir) {
        return Err(refusal(Refused::Outside("outsideRoot"), root, &at));
    }
    let handle = open::open_root(root).map_err(|r| refusal(r, root, root))?;
    let folder =
        open::folder_beneath(handle, dir).map_err(|r| refusal(r, root, &root.join(dir)))?;
    sys::unlink_in(&folder, name).map_err(|e| refusal(Refused::Io(e), root, &at))
}

#[cfg(unix)]
mod sys {
    use std::ffi::{CString, OsStr};
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;

    use super::{Removed, Want};

    /// `unlinkat` of `name` relative to `dir`: a regular file, or a symbolic link of any target
    /// (removed itself, never followed); a folder, FIFO, socket or device refused; `false` when
    /// nothing has that name.
    pub(super) fn unlink_in(dir: &File, name: &OsStr) -> io::Result<bool> {
        let c = CString::new(name.as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: an all-zero `stat` is valid; it is only written by the call.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: valid fd, NUL-terminated name and a `stat` to fill.
        if unsafe {
            libc::fstatat(
                dir.as_raw_fd(),
                c.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } < 0
        {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(libc::ENOENT) {
                Ok(false)
            } else {
                Err(e)
            };
        }
        if !matches!(st.st_mode & libc::S_IFMT, libc::S_IFREG | libc::S_IFLNK) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file or a symbolic link",
            ));
        }
        // SAFETY: valid fd and NUL-terminated name.
        if unsafe { libc::unlinkat(dir.as_raw_fd(), c.as_ptr(), 0) } < 0 {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(libc::ENOENT) {
                Ok(false)
            } else {
                Err(e)
            };
        }
        Ok(true)
    }

    /// `fstatat` (no follow) checks the name, then `unlinkat` removes it, both relative to `dir`.
    pub(super) fn remove_in(dir: &File, name: &OsStr, want: &Want) -> io::Result<Removed> {
        let c = CString::new(name.as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: an all-zero `stat` is valid; it is only written by the call.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: valid fd, NUL-terminated name and a `stat` to fill.
        if unsafe {
            libc::fstatat(
                dir.as_raw_fd(),
                c.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } < 0
        {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(libc::ENOENT) {
                Ok(Removed::Changed)
            } else {
                Err(e)
            };
        }
        let mtime = i128::from(st.st_mtime) * 1_000_000_000 + i128::from(st.st_mtime_nsec);
        let ctime = i128::from(st.st_ctime) * 1_000_000_000 + i128::from(st.st_ctime_nsec);
        #[allow(clippy::unnecessary_cast)] // `dev_t`/`ino_t` widths differ between platforms
        let same = (st.st_mode & libc::S_IFMT) == libc::S_IFREG
            && want.same_dev(st.st_dev as u64)
            && want.ino == st.st_ino as u64
            && want.size == st.st_size as u64
            && want.mtime_ns == mtime
            && want.ctime_ns == ctime;
        if !same {
            return Ok(Removed::Changed);
        }
        // SAFETY: valid fd and NUL-terminated name.
        if unsafe { libc::unlinkat(dir.as_raw_fd(), c.as_ptr(), 0) } < 0 {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(libc::ENOENT) {
                Ok(Removed::Changed)
            } else {
                Err(e)
            };
        }
        Ok(Removed::Removed)
    }

    /// `unlinkat(AT_REMOVEDIR)` of `name` relative to `dir`: never follows a link (`ENOTDIR`), and
    /// the system refuses a folder that is not empty (`ENOTEMPTY`, `EEXIST`).
    pub(super) fn rmdir_in(dir: &File, name: &OsStr) -> io::Result<Removed> {
        let c = CString::new(name.as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: valid fd and NUL-terminated name.
        if unsafe { libc::unlinkat(dir.as_raw_fd(), c.as_ptr(), libc::AT_REMOVEDIR) } < 0 {
            let e = io::Error::last_os_error();
            return match e.raw_os_error() {
                Some(libc::ENOENT | libc::ENOTDIR | libc::ENOTEMPTY | libc::EEXIST) => {
                    Ok(Removed::Changed)
                }
                _ => Err(e),
            };
        }
        Ok(Removed::Removed)
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
        ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_FLAG_DELETE,
        FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_INFO,
        FILE_DISPOSITION_INFO_EX, FileDispositionInfo, FileDispositionInfoEx,
        SetFileInformationByHandle,
    };

    use super::{Removed, Want};
    use crate::create::folder_id;

    /// The name opened as itself relative to `dir` with `DELETE` and `FILE_NON_DIRECTORY_FILE`
    /// (a reparse point is the link itself, never its target; a folder, a folder link or a
    /// junction is refused by the open); a reparse point other than a file symbolic link is
    /// refused; then marked for deletion; `false` when nothing has that name.
    pub(super) fn unlink_in(dir: &File, name: &OsStr) -> io::Result<bool> {
        let file = match crate::open::open_for_delete(dir, name) {
            Ok(f) => f,
            Err(e) if matches!(e.raw_os_error(), Some(c) if c == ERROR_FILE_NOT_FOUND as i32 || c == ERROR_PATH_NOT_FOUND as i32) =>
            {
                return Ok(false);
            }
            Err(e) => return Err(e),
        };
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_TAG_INFO, FileAttributeTagInfo, GetFileInformationByHandleEx,
        };
        /// `IO_REPARSE_TAG_SYMLINK` (winnt.h): a symbolic link.
        const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
        // SAFETY: an all-zero FILE_ATTRIBUTE_TAG_INFO is valid; it is only written by the call.
        let mut tag: FILE_ATTRIBUTE_TAG_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: a live handle and a struct of the size given.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileAttributeTagInfo,
                (&raw mut tag).cast(),
                std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let attrs = tag.FileAttributes;
        let reparse = attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0;
        if attrs & FILE_ATTRIBUTE_DIRECTORY != 0
            || (reparse && tag.ReparseTag != IO_REPARSE_TAG_SYMLINK)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file or a file symbolic link",
            ));
        }
        mark_deleted(&file, true)?;
        Ok(true)
    }

    /// Marks `file` (open with `DELETE` access) for deletion; with `ignore_readonly` a read-only
    /// one too (`FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE`, which needs the handle's
    /// `FILE_WRITE_ATTRIBUTES`: the plain disposition is refused with `ACCESS_DENIED` for a
    /// read-only file, such as a workspace spill file). A system or file system without
    /// `FileDispositionInfoEx`, or no `ignore_readonly`, gets the plain `FILE_DISPOSITION_INFO`.
    fn mark_deleted(file: &File, ignore_readonly: bool) -> io::Result<()> {
        if ignore_readonly && try_ignore_readonly(file)? {
            return Ok(());
        }
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: a live handle opened with DELETE access and a struct of the size given.
        let ok = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&raw const info).cast(),
                std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// `FileDispositionInfoEx` ignoring the read-only attribute: `false` where the system or
    /// file system lacks it (`ERROR_INVALID_PARAMETER`, `_NOT_SUPPORTED`, `_INVALID_FUNCTION`).
    fn try_ignore_readonly(file: &File) -> io::Result<bool> {
        let ex = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
        };
        // SAFETY: a live handle opened with DELETE access and a struct of the size given.
        let ok = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfoEx,
                (&raw const ex).cast(),
                std::mem::size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
            )
        };
        if ok != 0 {
            return Ok(true);
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error().map(|c| c as u32) {
            Some(ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION) => {
                Ok(false)
            }
            _ => Err(e),
        }
    }

    /// 100 ns ticks from 1601 to 1970.
    const EPOCH_TICKS: i128 = 116_444_736_000_000_000;

    /// The handle's `ChangeTime` (`FILE_BASIC_INFO`), ns since the Unix epoch.
    pub(super) fn change_time(file: &File) -> io::Result<i128> {
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandleEx,
        };
        // SAFETY: an all-zero FILE_BASIC_INFO is valid; it is only written by the call.
        let mut info: FILE_BASIC_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: a live handle and a struct of the size given.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileBasicInfo,
                (&raw mut info).cast(),
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((i128::from(info.ChangeTime) - EPOCH_TICKS) * 100)
    }

    /// The name opened as itself relative to `dir` (`open::open_for_delete`), its identity
    /// checked on the handle, then marked for deletion (`mark_deleted`, a read-only file too):
    /// removed when the handle closes.
    pub(super) fn remove_in(dir: &File, name: &OsStr, want: &Want) -> io::Result<Removed> {
        let file = match crate::open::open_for_delete(dir, name) {
            Ok(f) => f,
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => {
                return Ok(Removed::Busy);
            }
            Err(e) if matches!(e.raw_os_error(), Some(c) if c == ERROR_FILE_NOT_FOUND as i32 || c == ERROR_PATH_NOT_FOUND as i32) =>
            {
                return Ok(Removed::Changed);
            }
            Err(e) => return Err(e),
        };
        let m = file.metadata()?;
        if m.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0 {
            return Ok(Removed::Changed);
        }
        let id = folder_id(&file)?;
        let mtime = (i128::from(m.last_write_time()) - EPOCH_TICKS) * 100;
        if !(want.same_dev(id.dev)
            && want.ino == id.ino
            && want.size == m.file_size()
            && want.mtime_ns == mtime
            && want.ctime_ns == change_time(&file)?)
        {
            return Ok(Removed::Changed);
        }
        if let Err(e) = mark_deleted(&file, true) {
            return if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) {
                Ok(Removed::Busy)
            } else {
                Err(e)
            };
        }
        Ok(Removed::Removed)
    }

    /// The folder `name` opened as itself relative to `dir` with `DELETE` access (a reparse point
    /// refused), then marked for deletion (the plain disposition: Win32 ignores a folder's
    /// read-only attribute): the system refuses one that is not empty (`ERROR_DIR_NOT_EMPTY`).
    pub(super) fn rmdir_in(dir: &File, name: &OsStr) -> io::Result<Removed> {
        use windows_sys::Wdk::Storage::FileSystem::{
            FILE_DIRECTORY_FILE, FILE_OPEN_FOR_BACKUP_INTENT,
        };
        use windows_sys::Win32::Foundation::{ERROR_DIR_NOT_EMPTY, ERROR_DIRECTORY};
        use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_READ_ATTRIBUTES, SYNCHRONIZE};
        let access = DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
        let options = FILE_DIRECTORY_FILE | FILE_OPEN_FOR_BACKUP_INTENT;
        let file = match crate::open::entry_in(dir, name, access, options) {
            Ok(f) => f,
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => {
                return Ok(Removed::Busy);
            }
            Err(e) if matches!(e.raw_os_error(), Some(c) if c == ERROR_FILE_NOT_FOUND as i32 || c == ERROR_PATH_NOT_FOUND as i32 || c == ERROR_DIRECTORY as i32) =>
            {
                return Ok(Removed::Changed);
            }
            Err(e) => return Err(e),
        };
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Ok(Removed::Changed);
        }
        if let Err(e) = mark_deleted(&file, false) {
            return match e.raw_os_error() {
                Some(c) if c == ERROR_DIR_NOT_EMPTY as i32 => Ok(Removed::Changed),
                Some(c) if c == ERROR_SHARING_VIOLATION as i32 => Ok(Removed::Busy),
                _ => Err(e),
            };
        }
        Ok(Removed::Removed)
    }
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
