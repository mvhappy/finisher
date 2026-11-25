//! Opens under a handle (`roots.rs`' file API; #447, arch D46). Under the strict handles `in`
//! and `out` a link at any segment under the root is refused (the root itself may be a link,
//! the host's): on Unix by an `openat` descent from the root's descriptor, each directory
//! `openat(O_DIRECTORY | O_NOFOLLOW)` from the one before with search permission only (Linux
//! `O_PATH`, macOS `O_SEARCH`; made first by `mkdirat` where a write makes its parents) and
//! the file `openat(O_NOFOLLOW | O_NONBLOCK)` in the last, so no segment is a link and none
//! swapped for one after it was opened redirects what follows; a write truncates only once
//! the file is known to be regular. `list` reads the last directory's descriptor
//! (`fdopendir`) and `remove` unlinks by descriptor (`unlinkat`), a directory by a descent of
//! its own that keeps each entry's own bytes (a name that is not UTF-8 is removed as
//! itself). A refused `openat` (`ELOOP`, `ENOTDIR` for a link opened `O_DIRECTORY`, `EMLINK`
//! on the BSDs) is a link when `fstatat(AT_SYMLINK_NOFOLLOW)` says so, else I/O (as
//! `fin-shm`'s `open/unix.rs`).
//!
//! Windows (std only): each directory and the final component are checked by
//! `symlink_metadata` before the open (a symlink, a junction or any reparse point is a link,
//! so a final directory link is `link` though opening it would fail), and the file is opened
//! `FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS` and refused when what was
//! opened is a reparse point; a write opens without truncating and truncates after that
//! check. A parent swapped between the walk and the open is followed there, and `list` and
//! `remove` are the walk and std's calls.
//!
//! Every other open (`pkg`, `data`, `tmp`, and a file handle's root, `""`) is [`open_plain`]:
//! lexical containment, links followed, and on Unix the same non-blocking open.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

use fin_jobs::FileMode;

use crate::roots::{DirEntry, EntryKind};

/// How an open, a listing or a removal under a handle failed: a link it refused, a FIFO,
/// socket or device it would not wait on, or another I/O error.
pub(crate) enum OpenFail {
    Link,
    NotRegular,
    Io(io::Error),
}

impl From<io::Error> for OpenFail {
    fn from(e: io::Error) -> OpenFail {
        OpenFail::Io(e)
    }
}

/// The options of `mode` (`Write` truncates unless `truncate` is false: Windows truncates
/// after its check).
fn options(mode: FileMode, truncate: bool) -> OpenOptions {
    let mut opts = OpenOptions::new();
    match mode {
        FileMode::Read => opts.read(true),
        FileMode::Write => opts.write(true).create(true).truncate(truncate),
        FileMode::ReadWrite => opts.read(true).write(true).create(true),
    };
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts
}

/// Opens `full` in `mode`, its parents made for a write when `make_parents`: `O_NONBLOCK` (a
/// FIFO with no peer never blocks the open), `O_NOCTTY`, and `O_NOFOLLOW` when `no_follow`;
/// the descriptor is then held to a regular file and `O_NONBLOCK` cleared. Windows has no
/// FIFOs and no `O_NOFOLLOW`: a final link is checked before the open there.
pub(crate) fn open_plain(
    full: &Path,
    mode: FileMode,
    make_parents: bool,
    no_follow: bool,
) -> Result<File, OpenFail> {
    if make_parents && let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let opts = options(mode, true);
    #[cfg(unix)]
    let opts = {
        let mut opts = opts;
        let flags =
            libc::O_NONBLOCK | libc::O_NOCTTY | if no_follow { libc::O_NOFOLLOW } else { 0 };
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut opts, flags);
        opts
    };
    #[cfg(not(unix))]
    if no_follow && std::fs::symlink_metadata(full).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(OpenFail::Link);
    }
    let file = opts.open(full).map_err(|e| {
        #[cfg(unix)]
        match e.raw_os_error() {
            // `O_NOFOLLOW` on a final link: ELOOP (Linux, macOS), EMLINK (FreeBSD).
            Some(libc::ELOOP | libc::EMLINK) if no_follow => return OpenFail::Link,
            // A FIFO with no reader opened for writing, a socket, a device with no driver; a
            // directory opened for writing (#513).
            Some(libc::ENXIO | libc::EISDIR) => return OpenFail::NotRegular,
            _ => {}
        }
        // Windows opens no directory without backup semantics: one fails the open itself, so
        // a path that is there but not a regular file is `notRegular`, as on Unix (#498).
        #[cfg(not(unix))]
        if std::fs::metadata(full).is_ok_and(|m| !m.is_file()) {
            return OpenFail::NotRegular;
        }
        OpenFail::Io(e)
    })?;
    regular(file)
}

/// `file` when it is a regular file, its `O_NONBLOCK` cleared for plain I/O.
fn regular(file: File) -> Result<File, OpenFail> {
    if !file.metadata()?.is_file() {
        return Err(OpenFail::NotRegular);
    }
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let fd = file.as_raw_fd();
        // SAFETY: plain `fcntl` calls on a descriptor this function owns.
        let cleared = unsafe {
            let fl = libc::fcntl(fd, libc::F_GETFL);
            fl >= 0 && libc::fcntl(fd, libc::F_SETFL, fl & !libc::O_NONBLOCK) >= 0
        };
        if !cleared {
            return Err(OpenFail::Io(io::Error::last_os_error()));
        }
    }
    Ok(file)
}

fn kind_of(t: std::fs::FileType) -> EntryKind {
    if t.is_symlink() {
        EntryKind::Link
    } else if t.is_file() {
        EntryKind::File
    } else if t.is_dir() {
        EntryKind::Dir
    } else {
        EntryKind::Other
    }
}

/// The entries of `dir` (std, links not followed), unsorted.
pub(crate) fn list_plain(dir: &Path) -> io::Result<Vec<DirEntry>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        out.push(DirEntry {
            name: e.file_name().to_string_lossy().into_owned(),
            kind: kind_of(e.file_type()?),
        });
    }
    Ok(out)
}

/// Removes `full`: a file, a link (not what it points to) or a directory with all it holds.
pub(crate) fn remove_plain(full: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(full)?;
    if meta.is_dir() {
        std::fs::remove_dir_all(full)
    } else if cfg!(windows) && meta.file_type().is_symlink() {
        // A directory symlink or junction is removed as a directory, never followed.
        std::fs::remove_file(full).or_else(|_| std::fs::remove_dir(full))
    } else {
        std::fs::remove_file(full)
    }
}

#[cfg(unix)]
pub(crate) use unix::{list_strict, open_strict, remove_strict};

#[cfg(not(unix))]
pub(crate) use walked::{list_strict, open_strict, remove_strict};

#[cfg(unix)]
mod unix {
    use std::ffi::{CStr, CString};
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd, RawFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use fin_jobs::FileMode;
    use libc::c_int;

    use super::{OpenFail, regular};
    use crate::roots::{DirEntry, EntryKind};

    /// A directory the descent only passes through needs search permission alone: Linux
    /// `O_PATH`, macOS `O_SEARCH` (as `fin-shm`'s walk); elsewhere it is opened for reading.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const WALK: c_int = libc::O_PATH | libc::O_DIRECTORY;
    #[cfg(target_vendor = "apple")]
    const WALK: c_int = libc::O_SEARCH;
    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    const WALK: c_int = libc::O_RDONLY | libc::O_DIRECTORY;
    /// A directory that is listed (`fdopendir`) is opened for reading.
    const READ: c_int = libc::O_RDONLY | libc::O_DIRECTORY;

    fn cname(s: &str) -> Result<CString, OpenFail> {
        CString::new(s).map_err(|_| OpenFail::Io(io::ErrorKind::InvalidInput.into()))
    }

    fn retry<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        loop {
            match f() {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                r => return r,
            }
        }
    }

    fn last<T>(r: c_int, ok: T) -> io::Result<T> {
        if r < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(ok)
        }
    }

    fn openat(dir: RawFd, name: &CStr, flags: c_int) -> io::Result<OwnedFd> {
        retry(|| {
            let mode: libc::c_uint = 0o600;
            // SAFETY: a valid C string; the mode is read only with `O_CREAT`.
            let fd = unsafe { libc::openat(dir, name.as_ptr(), flags, mode) };
            // SAFETY: on success `openat` returned a new descriptor that we own.
            last(fd, ()).map(|()| unsafe { OwnedFd::from_raw_fd(fd) })
        })
    }

    fn stat_nofollow(dir: RawFd, name: &CStr) -> io::Result<libc::stat> {
        // SAFETY: `stat` is plain data, filled by the call.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: valid descriptor, C string and out pointer.
        let r = unsafe { libc::fstatat(dir, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
        last(r, st)
    }

    fn kind(st: &libc::stat) -> EntryKind {
        match st.st_mode & libc::S_IFMT {
            libc::S_IFREG => EntryKind::File,
            libc::S_IFDIR => EntryKind::Dir,
            libc::S_IFLNK => EntryKind::Link,
            _ => EntryKind::Other,
        }
    }

    /// A refused `openat` of `name` in `dir`: a link when it is one (`ELOOP`, `ENOTDIR` for a
    /// link opened `O_DIRECTORY`, `EMLINK` on the BSDs), a FIFO, socket or device with no
    /// peer (`ENXIO`) or a directory opened for writing (`EISDIR`) not regular, else I/O.
    fn open_error(dir: RawFd, name: &CStr, e: io::Error) -> OpenFail {
        match e.raw_os_error() {
            Some(libc::ELOOP | libc::ENOTDIR | libc::EMLINK) => {
                match stat_nofollow(dir, name).map(|st| kind(&st)) {
                    Ok(EntryKind::Link) => OpenFail::Link,
                    _ => OpenFail::Io(e),
                }
            }
            Some(libc::ENXIO | libc::EISDIR) => OpenFail::NotRegular,
            _ => OpenFail::Io(e),
        }
    }

    /// The directory `name` in `dir` opened `how` (`WALK` or `READ`), never through a link;
    /// made first (default mode) when `make`.
    fn open_dir(dir: RawFd, name: &CStr, how: c_int, make: bool) -> Result<OwnedFd, OpenFail> {
        if make {
            // SAFETY: a valid descriptor and C string.
            let r = unsafe { libc::mkdirat(dir, name.as_ptr(), 0o777) };
            if let Err(e) = last(r, ())
                && e.raw_os_error() != Some(libc::EEXIST)
            {
                return Err(OpenFail::Io(e));
            }
        }
        let flags = how | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        openat(dir, name, flags).map_err(|e| open_error(dir, name, e))
    }

    /// The root's descriptor (following a link: the root is the host's), then each of
    /// `dirs` below it, made first when `make`.
    fn descend(root: &Path, dirs: &[&str], make: bool) -> Result<OwnedFd, OpenFail> {
        let c = CString::new(root.as_os_str().as_bytes())
            .map_err(|_| OpenFail::Io(io::ErrorKind::InvalidInput.into()))?;
        let mut cur = openat(libc::AT_FDCWD, &c, WALK | libc::O_CLOEXEC)?;
        for seg in dirs {
            cur = open_dir(cur.as_raw_fd(), &cname(seg)?, WALK, make)?;
        }
        Ok(cur)
    }

    /// Opens the file `name` in the directory `dir` in `mode`, never through a link and
    /// never waiting on a FIFO; a regular file only. `Write` truncates once that is known.
    pub(super) fn open_in(dir: RawFd, name: &str, mode: FileMode) -> Result<File, OpenFail> {
        let name = cname(name)?;
        let access = match mode {
            FileMode::Read => libc::O_RDONLY,
            FileMode::Write => libc::O_WRONLY | libc::O_CREAT,
            FileMode::ReadWrite => libc::O_RDWR | libc::O_CREAT,
        };
        let flags = access | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC;
        let fd = openat(dir, &name, flags).map_err(|e| open_error(dir, &name, e))?;
        let file = regular(File::from(fd))?;
        if mode == FileMode::Write {
            file.set_len(0)?;
        }
        Ok(file)
    }

    /// `segs` (a path's segments, at least one) under `root` opened in `mode`; a write makes
    /// the parents.
    pub(crate) fn open_strict(
        root: &Path,
        segs: &[&str],
        mode: FileMode,
    ) -> Result<File, OpenFail> {
        let (name, dirs) = segs.split_last().expect("a path has a segment");
        let dir = descend(root, dirs, mode != FileMode::Read)?;
        open_in(dir.as_raw_fd(), name, mode)
    }

    /// Clears `errno` before a `readdir`, whose end and failure both answer NULL.
    fn clear_errno() {
        // SAFETY: the thread's own `errno`.
        unsafe {
            #[cfg(target_os = "linux")]
            {
                *libc::__errno_location() = 0;
            }
            #[cfg(target_os = "android")]
            {
                *libc::__errno() = 0;
            }
            #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
            {
                *libc::__error() = 0;
            }
        }
    }

    /// The entries of the directory `dir` (consumed) by their own bytes, unsorted; `.` and
    /// `..` left out.
    fn entries(dir: OwnedFd) -> io::Result<Vec<(CString, EntryKind)>> {
        // SAFETY: `fdopendir` takes the descriptor over (on success, closed by `closedir`).
        let d = unsafe { libc::fdopendir(dir.as_raw_fd()) };
        if d.is_null() {
            return Err(io::Error::last_os_error());
        }
        let _ = dir.into_raw_fd();
        // SAFETY: `d` is an open directory stream, closed once below.
        let fd = unsafe { libc::dirfd(d) };
        let mut out = Vec::new();
        let result = loop {
            clear_errno();
            // SAFETY: `d` is open; the entry is read before the next call.
            let ent = unsafe { libc::readdir(d) };
            if ent.is_null() {
                let e = io::Error::last_os_error();
                break if e.raw_os_error().unwrap_or(0) == 0 {
                    Ok(out)
                } else {
                    Err(e)
                };
            }
            // SAFETY: `d_name` is a NUL-terminated name inside the entry.
            let name = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) };
            if name == c"." || name == c".." {
                continue;
            }
            // SAFETY: as above.
            let kind = match unsafe { (*ent).d_type } {
                libc::DT_REG => EntryKind::File,
                libc::DT_DIR => EntryKind::Dir,
                libc::DT_LNK => EntryKind::Link,
                libc::DT_UNKNOWN => match stat_nofollow(fd, name) {
                    Ok(st) => kind(&st),
                    Err(e) => break Err(e),
                },
                _ => EntryKind::Other,
            };
            out.push((name.to_owned(), kind));
        };
        // SAFETY: `d` is open and closed once.
        unsafe { libc::closedir(d) };
        result
    }

    /// The entries of the directory `segs` (at least one) names under `root`, unsorted; a
    /// name that is not UTF-8 is shown lossily (a listing is read, never acted on by name).
    pub(crate) fn list_strict(root: &Path, segs: &[&str]) -> Result<Vec<DirEntry>, OpenFail> {
        let (name, dirs) = segs.split_last().expect("a path has a segment");
        let parent = descend(root, dirs, false)?;
        let dir = open_dir(parent.as_raw_fd(), &cname(name)?, READ, false)?;
        Ok(entries(dir)?
            .into_iter()
            .map(|(name, kind)| DirEntry {
                name: String::from_utf8_lossy(name.to_bytes()).into_owned(),
                kind,
            })
            .collect())
    }

    /// Removes everything in the directory `dir`, never following a link (one is unlinked).
    fn empty(dir: &OwnedFd) -> Result<(), OpenFail> {
        // `entries` consumes its descriptor: a duplicate, the one to unlink in kept.
        let listed = entries(dir.try_clone()?)?;
        for (name, _) in listed {
            remove_in(dir.as_raw_fd(), &name)?;
        }
        Ok(())
    }

    /// Removes `name` in `dir`: a file or a link unlinked, a directory emptied (by its own
    /// descriptor) and then removed. `name` is the entry's own bytes.
    fn remove_in(dir: RawFd, c: &CStr) -> Result<(), OpenFail> {
        let flag = if kind(&stat_nofollow(dir, c)?) == EntryKind::Dir {
            empty(&open_dir(dir, c, READ, false)?)?;
            libc::AT_REMOVEDIR
        } else {
            0
        };
        // SAFETY: a valid descriptor and C string.
        Ok(last(unsafe { libc::unlinkat(dir, c.as_ptr(), flag) }, ())?)
    }

    /// Removes what `segs` (at least one) names under `root`: a file, a link (not what it
    /// points to) or a directory with all it holds.
    pub(crate) fn remove_strict(root: &Path, segs: &[&str]) -> Result<(), OpenFail> {
        let (name, dirs) = segs.split_last().expect("a path has a segment");
        let dir = descend(root, dirs, false)?;
        remove_in(dir.as_raw_fd(), &cname(name)?)
    }

    #[cfg(test)]
    mod tests {
        use std::io::Read;
        use std::os::fd::AsRawFd;

        use super::*;

        /// The parent's descriptor is held while its directory is swapped for a link: the
        /// final open lands in the directory that was opened, never the link's target.
        #[test]
        fn a_parent_swapped_after_its_open_does_not_redirect_the_file() {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("root");
            std::fs::create_dir_all(root.join("a")).unwrap();
            std::fs::create_dir_all(dir.path().join("away")).unwrap();
            std::fs::write(root.join("a/f.txt"), "original").unwrap();
            std::fs::write(dir.path().join("away/f.txt"), "away").unwrap();
            let parent = descend(&root, &["a"], false).ok().unwrap();
            std::fs::rename(root.join("a"), root.join("a-moved")).unwrap();
            std::os::unix::fs::symlink(dir.path().join("away"), root.join("a")).unwrap();
            let mut got = String::new();
            let mut f = open_in(parent.as_raw_fd(), "f.txt", FileMode::Read)
                .ok()
                .unwrap();
            f.read_to_string(&mut got).unwrap();
            assert_eq!(got, "original");
            // A fresh descent meets the link and refuses it.
            assert!(matches!(
                open_strict(&root, &["a", "f.txt"], FileMode::Read),
                Err(OpenFail::Link)
            ));
            assert!(matches!(
                open_strict(&root, &["a", "new.txt"], FileMode::Write),
                Err(OpenFail::Link)
            ));
            assert!(!dir.path().join("away/new.txt").exists());
        }
    }
}

#[cfg(not(unix))]
mod walked {
    use std::fs::File;
    use std::io;
    use std::path::{Path, PathBuf};

    use fin_jobs::FileMode;

    use super::{OpenFail, list_plain, options, regular, remove_plain};
    use crate::roots::DirEntry;

    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    /// Opens the file itself rather than a reparse point's target.
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    /// Lets a directory (or a directory's reparse point) be opened, so its handle is checked.
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

    /// Whether `meta` (not followed) is a link: a symlink, a junction or any reparse point.
    fn is_link(meta: &std::fs::Metadata) -> bool {
        meta.file_type().is_symlink() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }

    /// `root` joined to `dirs`, each checked not to be a link (a junction is one too); made
    /// first when `make`.
    fn walk(root: &Path, dirs: &[&str], make: bool) -> Result<PathBuf, OpenFail> {
        let mut at = root.to_path_buf();
        for seg in dirs {
            at.push(seg);
            if make
                && let Err(e) = std::fs::create_dir(&at)
                && e.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(OpenFail::Io(e));
            }
            if is_link(&std::fs::symlink_metadata(&at)?) {
                return Err(OpenFail::Link);
            }
        }
        Ok(at)
    }

    pub(crate) fn open_strict(
        root: &Path,
        segs: &[&str],
        mode: FileMode,
    ) -> Result<File, OpenFail> {
        let (name, dirs) = segs.split_last().expect("a path has a segment");
        let full = walk(root, dirs, mode != FileMode::Read)?.join(name);
        // A final link is `link` even where opening it would fail (a directory's reparse
        // point); one made between this and the open is refused by the handle's attributes.
        match std::fs::symlink_metadata(&full) {
            Ok(meta) if is_link(&meta) => return Err(OpenFail::Link),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(OpenFail::Io(e)),
        }
        let mut opts = options(mode, false);
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
        let file = opts.open(&full)?;
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(OpenFail::Link);
        }
        let file = regular(file)?;
        if mode == FileMode::Write {
            file.set_len(0)?;
        }
        Ok(file)
    }

    pub(crate) fn list_strict(root: &Path, segs: &[&str]) -> Result<Vec<DirEntry>, OpenFail> {
        Ok(list_plain(&walk(root, segs, false)?)?)
    }

    pub(crate) fn remove_strict(root: &Path, segs: &[&str]) -> Result<(), OpenFail> {
        let (name, dirs) = segs.split_last().expect("a path has a segment");
        Ok(remove_plain(&walk(root, dirs, false)?.join(name))?)
    }
}
