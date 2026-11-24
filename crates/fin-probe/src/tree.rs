//! A project folder's server-owned trees, listed and pruned (plan 7G Task 11, Decision 13:
//! `fin workspace ls|gc`): `workspace/`, `assets/` and `.finisher/tmp/place/`.
//!
//! - [`scan_beneath`] lists the regular files under a folder beneath the root, each with its
//!   identity (device, file id, size, modification time in nanoseconds) and, for the sizes asked
//!   for, its BLAKE3 (read through [`crate::open`]'s confined open, no link followed). A link,
//!   junction or other reparse point is neither listed nor entered. The listing is advisory:
//!   what is deleted is checked again by [`remove_beneath`].
//! - [`remove_beneath`] removes files **relative to an open folder handle**: the root is opened
//!   once (its identity compared, #620), each parent folder is reached from it one folder handle
//!   at a time without following a link (`openat(O_DIRECTORY | O_NOFOLLOW)`; Windows
//!   `NtCreateFile` with the folder as `RootDirectory` and `FILE_OPEN_REPARSE_POINT`), and the
//!   name is unlinked relative to that handle (`unlinkat`; Windows: the name opened as itself
//!   with `DELETE` access, then `FILE_DISPOSITION_INFO`) only while it is still a regular file
//!   with the identity listed. A folder on the way that became a link, or a name that changed,
//!   is skipped (`Changed`), never followed, so a folder swapped for a link between the listing
//!   and the deletion deletes nothing outside it. On Windows a file another process holds open
//!   without sharing deletion is `Busy`.

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};

use fin_core::CoreError;
use serde::{Deserialize, Serialize};

use crate::create::{FolderId, refusal, root_handle};
use crate::open::{self, Refused};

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

fn mtime_ns(m: &std::fs::Metadata) -> io::Result<i128> {
    let t = m.modified()?;
    Ok(match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    })
}

/// A file's device and file id as Node's bigint `lstat` reports them, and its change time (ns).
fn ids(m: &std::fs::Metadata, path: &Path) -> io::Result<(u64, u64, i128)> {
    #[cfg(unix)]
    {
        let _ = path;
        use std::os::unix::fs::MetadataExt;
        Ok((
            m.dev(),
            m.ino(),
            i128::from(m.ctime()) * 1_000_000_000 + i128::from(m.ctime_nsec()),
        ))
    }
    #[cfg(windows)]
    {
        let _ = m;
        // `std` keeps the volume serial and file index unstable on Windows: read them from a
        // handle opened as the name itself (never through a reparse point).
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        let f = std::fs::OpenOptions::new()
            .access_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let id = crate::create::folder_id(&f)?;
        Ok((id.dev, id.ino, sys::change_time(&f)?))
    }
}

#[cfg(windows)]
fn is_reparse(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT != 0
}
#[cfg(not(windows))]
fn is_reparse(_: &std::fs::Metadata) -> bool {
    false
}

/// The BLAKE3 of the regular file `path` beneath `root`, opened without following a link.
fn hash_beneath(root: &Path, path: &Path) -> Result<String, Refused> {
    let (file, _) = open::open_beneath(root, path)?;
    let mut h = blake3::Hasher::new();
    h.update_reader(file)?;
    Ok(h.finalize().to_hex().to_string())
}

/// Lists the regular files under `dir` (relative to the canonical `root`, plain components;
/// empty: the root) as the module docs say; `dir` missing is an empty listing. `hash_sizes`:
/// the sizes whose files are hashed. With `expect`, `root` must still be that folder.
pub fn scan_beneath(
    root: &Path,
    expect: Option<FolderId>,
    dir: &Path,
    hash_sizes: &BTreeSet<u64>,
    max: usize,
) -> Result<Scan, CoreError> {
    scan_beneath_with(
        root,
        expect,
        dir,
        &Hash::Sizes(hash_sizes.clone()),
        max,
        MAX_DEPTH,
    )
}

/// [`scan_beneath`], hashing what `hash` says and entering at most `depth` levels of folders
/// (`1`: `dir`'s own files only; at most [`MAX_DEPTH`]).
pub fn scan_beneath_with(
    root: &Path,
    expect: Option<FolderId>,
    dir: &Path,
    hash: &Hash,
    max: usize,
    depth: usize,
) -> Result<Scan, CoreError> {
    let max_depth = depth.clamp(1, MAX_DEPTH);
    let refuse = |r: Refused| refusal(r, root, &root.join(dir));
    if !plain(dir) {
        return Err(refuse(Refused::Outside("outsideRoot")));
    }
    // The root as recorded, and the folder reached through plain folders only.
    let handle = root_handle(root, expect).map_err(refuse)?;
    match open::folder_beneath(handle, dir) {
        Ok(_) => {}
        Err(Refused::Io(e)) if e.kind() == io::ErrorKind::NotFound => return Ok(Scan::default()),
        Err(r) => return Err(refuse(r)),
    }
    let mut out = Scan::default();
    let mut stack: Vec<(PathBuf, usize)> = vec![(dir.to_path_buf(), 0)];
    while let Some((rel, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(root.join(&rel)) else {
            continue;
        };
        let mut names: Vec<_> = rd.filter_map(Result::ok).map(|e| e.file_name()).collect();
        names.sort();
        // Files in name order, then each folder's (depth first, in name order).
        let mut folders = Vec::new();
        for name in names {
            let child = rel.join(&name);
            let abs = root.join(&child);
            let Ok(m) = std::fs::symlink_metadata(&abs) else {
                continue;
            };
            if m.file_type().is_symlink() || is_reparse(&m) {
                continue;
            }
            if m.is_dir() {
                if depth + 1 < max_depth {
                    folders.push((child, depth + 1));
                }
                continue;
            }
            if !m.is_file() {
                continue;
            }
            let Some(path) = slashed(&child) else {
                continue;
            };
            if out.files.len() >= max {
                out.truncated = true;
                return Ok(out);
            }
            let Ok((dev, ino, ctime)) = ids(&m, &abs) else {
                continue;
            };
            let Ok(mtime) = mtime_ns(&m) else { continue };
            let blake3 = if hash.wants(&path, m.len()) {
                hash_beneath(root, &abs).ok()
            } else {
                None
            };
            out.files.push(Listed {
                id: Identity {
                    path,
                    dev: dev.to_string(),
                    ino: ino.to_string(),
                    size: m.len(),
                    mtime_ns: mtime.to_string(),
                    ctime_ns: ctime.to_string(),
                },
                blake3,
            });
        }
        stack.extend(folders.into_iter().rev());
    }
    Ok(out)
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

#[cfg(unix)]
mod sys {
    use std::ffi::{CString, OsStr};
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;

    use super::{Removed, Want};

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
}

#[cfg(windows)]
mod sys {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO,
        FileDispositionInfo, SetFileInformationByHandle,
    };

    use super::{Removed, Want};
    use crate::create::folder_id;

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
    /// checked on the handle, then marked for deletion (`FILE_DISPOSITION_INFO`): removed when
    /// the handle closes.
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
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) {
                Ok(Removed::Busy)
            } else {
                Err(e)
            };
        }
        Ok(Removed::Removed)
    }
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
