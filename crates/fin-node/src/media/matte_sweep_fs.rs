//! The folder access of the orphan matte sweep (`matte_sweep_core.rs`).
//!
//! - Unix: `assets/` is opened once without following a link (`O_NOFOLLOW`), and every list,
//!   stat, create and unlink after that is relative to that descriptor (`fdopendir`,
//!   `fstatat`, `openat`, `unlinkat`): a link swapped in for `assets/` later changes nothing.
//! - Windows: `assets/` is opened once as a directory handle without following a reparse point,
//!   and its file id recorded; before each list, stat, probe and removal the path is re-opened
//!   the same way and must still be a non-reparse directory with that id (a junction swapped in
//!   fails the operation). A file is removed through its own handle, opened without following a
//!   reparse point with `DELETE` access, whose id, size, times and link count must match the
//!   listing: the file deleted is the file listed. The delete uses POSIX semantics
//!   (`FileDispositionInfoEx`), so the name goes at once even while a reader holds the file
//!   open with `FILE_SHARE_DELETE`; where those are unsupported (FAT, Windows before 10 1709)
//!   it falls back to `FileDispositionInfo`, and such a reader keeps the name, pending
//!   delete, until it closes the file.

#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::io;
#[cfg(unix)]
use std::path::Path;

/// One directory entry as the sweep compares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    /// Device and inode (Windows: volume serial and file index).
    pub id: (u64, u64),
    pub size: u64,
    /// Nanoseconds since the Unix epoch (Windows: the last write).
    pub mtime_ns: i128,
    /// The time the age counts from: the latest of the file's times (Unix: mtime and ctime;
    /// Windows: creation, last write and change). `None`: a time is unreadable, the age unknown.
    pub since_ns: Option<i128>,
    /// Unix: ctime; Windows: the change time (any metadata change moves it).
    pub ctime_ns: i128,
    pub nlink: u64,
    /// A regular file (not a link, reparse point, folder or device).
    pub regular: bool,
}

/// The file listed (`was`) is the file there now.
pub fn same(was: &Stat, now: &Stat) -> bool {
    now.regular
        && now.nlink == 1
        && now.id == was.id
        && now.size == was.size
        && now.mtime_ns == was.mtime_ns
        && now.ctime_ns == was.ctime_ns
}

/// What [`Dir::unlink_if_same`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlinked {
    Removed,
    /// Not the file listed: left in place.
    Changed,
}

#[cfg(unix)]
pub use unix::Dir;
#[cfg(windows)]
pub use windows::Dir;

/// Opens `path` for appending, creating it (0600) when missing; `true` when it was created
/// (its folder then needs a sync for the name to be durable).
#[cfg(unix)]
pub fn open_append(path: &Path) -> io::Result<(File, bool)> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::FromRawFd;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    let flags = libc::O_WRONLY | libc::O_APPEND | libc::O_CLOEXEC | libc::O_NOFOLLOW;
    let mut created = false;
    // SAFETY: `c` is a valid NUL-terminated path.
    let mut fd = unsafe { libc::open(c.as_ptr(), flags) };
    if fd < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT) {
        created = true;
        // SAFETY: as above.
        fd = unsafe { libc::open(c.as_ptr(), flags | libc::O_CREAT, 0o600 as libc::c_uint) };
    }
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just opened and is owned by nothing else.
    Ok((unsafe { File::from_raw_fd(fd) }, created))
}

#[cfg(windows)]
pub use windows::open_append;

#[cfg(unix)]
mod unix {
    use std::ffi::{CStr, CString};
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use super::{Stat, Unlinked};

    /// `assets/`, open as a directory.
    pub struct Dir {
        fd: libc::c_int,
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            // SAFETY: `fd` is owned by this Dir.
            unsafe { libc::close(self.fd) };
        }
    }

    fn cstr(name: &str) -> io::Result<CString> {
        CString::new(name).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
    }

    fn ns(sec: i64, nsec: i64) -> i128 {
        i128::from(sec) * 1_000_000_000 + i128::from(nsec)
    }

    #[allow(clippy::unnecessary_cast)] // the stat field types differ between Unixes
    fn of(st: &libc::stat) -> Stat {
        let mtime = ns(st.st_mtime as i64, st.st_mtime_nsec as i64);
        let ctime = ns(st.st_ctime as i64, st.st_ctime_nsec as i64);
        Stat {
            id: (st.st_dev as u64, st.st_ino as u64),
            size: st.st_size as u64,
            mtime_ns: mtime,
            since_ns: Some(mtime.max(ctime)),
            ctime_ns: ctime,
            nlink: st.st_nlink as u64,
            regular: st.st_mode & libc::S_IFMT == libc::S_IFREG,
        }
    }

    impl Dir {
        /// `path` as a directory, never through a link: `None` when it is missing, a link or
        /// not a directory.
        pub fn open(path: &Path) -> io::Result<Option<Dir>> {
            let c = CString::new(path.as_os_str().as_bytes())?;
            let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
            // SAFETY: `c` is a valid NUL-terminated path.
            let fd = unsafe { libc::open(c.as_ptr(), flags) };
            if fd < 0 {
                let e = io::Error::last_os_error();
                return match e.raw_os_error() {
                    Some(libc::ENOENT | libc::ELOOP | libc::ENOTDIR) => Ok(None),
                    _ => Err(e),
                };
            }
            Ok(Some(Dir { fd }))
        }

        /// Every name in the folder (not `.`, `..`), UTF-8 ones only.
        pub fn names(&self) -> io::Result<Vec<String>> {
            // SAFETY: duplicating an fd this Dir owns; the copy is handed to `fdopendir`.
            let dup = unsafe { libc::fcntl(self.fd, libc::F_DUPFD_CLOEXEC, 0) };
            if dup < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `dup` is a fresh directory fd; on success the stream owns it.
            let dir = unsafe { libc::fdopendir(dup) };
            if dir.is_null() {
                let e = io::Error::last_os_error();
                // SAFETY: `fdopendir` failed, so `dup` is still ours.
                unsafe { libc::close(dup) };
                return Err(e);
            }
            // SAFETY: the stream is fresh; rewinding makes the listing start at the beginning.
            unsafe { libc::rewinddir(dir) };
            let mut out = Vec::new();
            loop {
                // SAFETY: `dir` is a valid stream used by this thread only.
                let ent = unsafe { libc::readdir(dir) };
                if ent.is_null() {
                    break;
                }
                // SAFETY: `d_name` is NUL-terminated inside the entry readdir returned.
                let name = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) };
                if let Ok(s) = name.to_str()
                    && s != "."
                    && s != ".."
                {
                    out.push(s.to_owned());
                }
            }
            // SAFETY: closes the stream (and `dup`) once.
            unsafe { libc::closedir(dir) };
            Ok(out)
        }

        /// `name`'s own metadata (a link is not followed).
        pub fn stat(&self, name: &str) -> io::Result<Stat> {
            let c = cstr(name)?;
            // SAFETY: an all-zero `stat` is a valid value to be overwritten.
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            // SAFETY: `c` is valid, `st` is writable, `fd` is open.
            let rc =
                unsafe { libc::fstatat(self.fd, c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
            if rc != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(of(&st))
        }

        /// Creates `name` exclusively (0600), answers its mtime, removes it.
        pub fn probe(&self, name: &str) -> io::Result<i128> {
            let c = cstr(name)?;
            let flags =
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
            // SAFETY: `c` is valid and `fd` is open.
            let fd = unsafe { libc::openat(self.fd, c.as_ptr(), flags, 0o600 as libc::c_uint) };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: as in `stat`.
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            // SAFETY: `fd` was just opened.
            let rc = unsafe { libc::fstat(fd, &mut st) };
            let err = (rc != 0).then(io::Error::last_os_error);
            // SAFETY: `fd` is ours, closed once.
            unsafe { libc::close(fd) };
            let removed = self.unlink(name);
            if let Some(e) = err {
                return Err(e);
            }
            removed?;
            Ok(of(&st).mtime_ns)
        }

        /// Removes the file `name` of this folder.
        fn unlink(&self, name: &str) -> io::Result<()> {
            let c = cstr(name)?;
            // SAFETY: `c` is valid and `fd` is open.
            if unsafe { libc::unlinkat(self.fd, c.as_ptr(), 0) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        /// Removes `name` if it is still the file listed (`was`), re-stat'ed right before.
        pub fn unlink_if_same(&self, name: &str, was: &Stat) -> io::Result<Unlinked> {
            match self.stat(name) {
                Ok(now) if super::same(was, &now) => {}
                Ok(_) => return Ok(Unlinked::Changed),
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Unlinked::Changed),
                Err(e) => return Err(e),
            }
            self.unlink(name)?;
            Ok(Unlinked::Removed)
        }

        /// Makes the folder's entries durable.
        pub fn sync(&self) -> io::Result<()> {
            // SAFETY: `fd` is open.
            if unsafe { libc::fsync(self.fd) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }
}

#[cfg(windows)]
#[allow(clippy::disallowed_methods)] // the project's own assets folder, never a library path
mod windows {
    use std::fs::{self, File, OpenOptions};
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Foundation::{
        ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, HANDLE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_BASIC_INFO, FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
        FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FileBasicInfo, FileDispositionInfo,
        FileDispositionInfoEx, GetFileInformationByHandle, GetFileInformationByHandleEx,
        SetFileInformationByHandle,
    };

    use super::{Stat, Unlinked};

    /// 100 ns intervals between 1601-01-01 (FILETIME) and 1970-01-01.
    const EPOCH_DIFF: i128 = 116_444_736_000_000_000;

    /// A FILETIME-like count (100 ns since 1601) as ns since 1970; zero or less: unknown.
    fn ns(t: i64) -> Option<i128> {
        (t > 0).then(|| (i128::from(t) - EPOCH_DIFF) * 100)
    }

    /// `path` itself (a reparse point is opened, not followed), with `access`.
    fn open_own(path: &Path, access: u32) -> io::Result<File> {
        OpenOptions::new()
            .access_mode(access)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    }

    /// The handle's id, link count, size, times and attributes.
    fn info(f: &File) -> io::Result<(BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO)> {
        let h: HANDLE = f.as_raw_handle();
        // SAFETY: all-zero structs are valid values to be overwritten.
        let mut by: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is open for the call; `by` is writable.
        if unsafe { GetFileInformationByHandle(h, &mut by) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: as above.
        let mut basic: FILE_BASIC_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is open; `basic` is writable and its size is passed.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                h,
                FileBasicInfo,
                (&mut basic as *mut FILE_BASIC_INFO).cast(),
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((by, basic))
    }

    fn id(by: &BY_HANDLE_FILE_INFORMATION) -> (u64, u64) {
        (
            u64::from(by.dwVolumeSerialNumber),
            (u64::from(by.nFileIndexHigh) << 32) | u64::from(by.nFileIndexLow),
        )
    }

    fn stat_of(f: &File) -> io::Result<Stat> {
        let (by, basic) = info(f)?;
        let times = [basic.CreationTime, basic.LastWriteTime, basic.ChangeTime].map(ns);
        let since = times
            .into_iter()
            .try_fold(i128::MIN, |m, t| t.map(|t| m.max(t)));
        let attrs = by.dwFileAttributes;
        Ok(Stat {
            id: id(&by),
            size: (u64::from(by.nFileSizeHigh) << 32) | u64::from(by.nFileSizeLow),
            mtime_ns: times[1].unwrap_or(0),
            since_ns: since,
            ctime_ns: times[2].unwrap_or(0),
            nlink: u64::from(by.nNumberOfLinks),
            regular: attrs & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) == 0,
        })
    }

    /// Whether `by` is a real directory (not a reparse point).
    fn real_dir(by: &BY_HANDLE_FILE_INFORMATION) -> bool {
        by.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0
            && by.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
    }

    /// Opens `path` for appending, creating it when missing, never through a reparse point
    /// (one there is refused, as `O_NOFOLLOW` refuses a link); `true` when it was created.
    pub fn open_append(path: &Path) -> io::Result<(File, bool)> {
        let open = |create: bool| {
            OpenOptions::new()
                .append(true)
                .create_new(create)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(path)
        };
        let (f, created) = match open(false) {
            Ok(f) => (f, false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (open(true)?, true),
            Err(e) => return Err(e),
        };
        let (by, _) = info(&f)?;
        if by.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0 {
            return Err(io::Error::other("the sweep journal is not a regular file"));
        }
        Ok((f, created))
    }

    /// Marks the file of `h` (open with `DELETE` access) deleted (module docs): POSIX
    /// semantics where the file system has them, else the classic disposition.
    fn delete_by_handle(h: HANDLE) -> io::Result<()> {
        let ex = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
        };
        // SAFETY: the handle is open with DELETE access; the struct and its size are valid.
        let ok = unsafe {
            SetFileInformationByHandle(
                h,
                FileDispositionInfoEx,
                (&ex as *const FILE_DISPOSITION_INFO_EX).cast(),
                std::mem::size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        let unsupported = [
            ERROR_INVALID_PARAMETER,
            ERROR_NOT_SUPPORTED,
            ERROR_INVALID_FUNCTION,
        ]
        .iter()
        .any(|&c| e.raw_os_error() == Some(c as i32));
        if !unsupported {
            return Err(e);
        }
        let classic = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: as above.
        let ok = unsafe {
            SetFileInformationByHandle(
                h,
                FileDispositionInfo,
                (&classic as *const FILE_DISPOSITION_INFO).cast(),
                std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// `assets/`: its handle (held open for the sweep) and its id.
    pub struct Dir {
        path: PathBuf,
        _handle: File,
        id: (u64, u64),
    }

    impl Dir {
        /// `None` when `path` is missing, a reparse point or not a directory.
        pub fn open(path: &Path) -> io::Result<Option<Dir>> {
            let handle = match open_own(path, FILE_READ_ATTRIBUTES) {
                Ok(h) => h,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e),
            };
            let (by, _) = info(&handle)?;
            if !real_dir(&by) {
                return Ok(None);
            }
            Ok(Some(Dir {
                path: path.to_path_buf(),
                id: id(&by),
                _handle: handle,
            }))
        }

        /// The path still names the folder opened (module docs).
        fn check(&self) -> io::Result<()> {
            let (by, _) = info(&open_own(&self.path, FILE_READ_ATTRIBUTES)?)?;
            if real_dir(&by) && id(&by) == self.id {
                Ok(())
            } else {
                Err(io::Error::other("the assets folder was replaced"))
            }
        }

        pub fn names(&self) -> io::Result<Vec<String>> {
            self.check()?;
            let mut out = Vec::new();
            for e in fs::read_dir(&self.path)? {
                if let Ok(s) = e?.file_name().into_string() {
                    out.push(s);
                }
            }
            // Listed from the folder opened, not one swapped in meanwhile.
            self.check()?;
            Ok(out)
        }

        pub fn stat(&self, name: &str) -> io::Result<Stat> {
            self.check()?;
            stat_of(&open_own(&self.path.join(name), FILE_READ_ATTRIBUTES)?)
        }

        /// Creates `name` exclusively, answers its last-write time, removes it.
        pub fn probe(&self, name: &str) -> io::Result<i128> {
            self.check()?;
            let path = self.path.join(name);
            let f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)?;
            let t = info(&f).map(|(_, b)| ns(b.LastWriteTime));
            drop(f);
            let removed = fs::remove_file(&path);
            let t = t?.ok_or_else(|| io::Error::other("the probe has no time"))?;
            removed?;
            Ok(t)
        }

        /// Deletes `name` through its own handle if it is the file listed (module docs).
        pub fn unlink_if_same(&self, name: &str, was: &Stat) -> io::Result<Unlinked> {
            self.check()?;
            let f = match open_own(&self.path.join(name), DELETE | FILE_READ_ATTRIBUTES) {
                Ok(f) => f,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Unlinked::Changed),
                Err(e) => return Err(e),
            };
            if !super::same(was, &stat_of(&f)?) {
                return Ok(Unlinked::Changed);
            }
            self.check()?;
            delete_by_handle(f.as_raw_handle())?;
            // POSIX semantics: the name is gone now. The fallback: the name goes when the last
            // handle closes, which is this one unless a reader holds the file with
            // FILE_SHARE_DELETE (it stays, pending delete, until that reader closes it).
            drop(f);
            Ok(Unlinked::Removed)
        }

        /// Windows has no folder fsync; the delete is durable once the handle closes.
        pub fn sync(&self) -> io::Result<()> {
            Ok(())
        }
    }
}
