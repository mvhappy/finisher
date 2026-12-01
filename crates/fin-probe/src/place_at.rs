//! The handle-relative no-replace place of [`crate::ingest_place`] (plan 2026-11-28-remote-ingest
//! Task 3): the name `from` in the open folder `from_dir` becomes `to` in the open folder
//! `to_dir`, never replacing a name already there (`AlreadyExists`) and never through a joined
//! path, so a folder swapped for a link after its handle was opened cannot redirect the file.
//!
//! - Linux: `renameat2(RENAME_NOREPLACE)` on the two descriptors; where the kernel or file
//!   system lacks it, `linkat` + `unlinkat` on them (neither replaces a name); where hard links
//!   are refused too (SMB, NFS, exFAT), only for a **content-named** `to`
//!   ([`Name::Content`]), a checked rename: `fstatat(AT_SYMLINK_NOFOLLOW)` shows `to` free,
//!   then `renameat`. Any other name gets `Unsupported` there, for the caller to copy into a
//!   file it creates exclusively instead (review H2: the temporary's ULID name is not derived
//!   from the bytes, so the checked rename's window could replace another writer's file).
//! - macOS: `renameatx_np(RENAME_EXCL)`, then the same fallbacks.
//! - Other Unix: the fallbacks.
//! - Windows: the file opened as itself relative to `from_dir` with `DELETE` access, renamed by
//!   `NtSetInformationFile(FileRenameInformation)` with `RootDirectory` = `to_dir`'s handle and
//!   `ReplaceIfExists = false` (every Windows file system takes a no-replace rename).
//!
//! The checked rename replaces a name that appears between its check and its rename; that stays
//! write-once only because every final name placed is a function of the file's bytes
//! (`fin_store::fsio::place`'s argument), and its caller compares the whole hash of a name it
//! finds. Moving across volumes is `ErrorKind::CrossesDevices` (Unix `EXDEV`, Windows
//! `ERROR_NOT_SAME_DEVICE`), for the caller to copy instead.
//!
//! The classifiers of a refused link and a refused no-replace rename are
//! `fin_store::fsio::place`'s (`links_unsupported`, `exclusive_unsupported`), kept here in step
//! with them: fin-probe does not depend on fin-store.

use std::ffi::OsStr;
use std::fs::File;
use std::io;

use crate::create::FolderId;

/// What a placed name is, for the last fallback (module docs).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Name {
    /// A function of the file's bytes: the checked rename may be the last fallback.
    Content,
    /// Anything else (the temporary's ULID name): never the checked rename.
    Other,
}

/// Moves `from` (in `from_dir`) to `to` (in `to_dir`) without replacing (module docs).
pub(crate) fn place_at(
    from_dir: &File,
    from: &OsStr,
    to_dir: &File,
    to: &OsStr,
    name: Name,
) -> io::Result<()> {
    sys::place_at(from_dir, from, to_dir, to, name)
}

/// What [`lookup`] found at a name.
pub(crate) enum Found {
    Absent,
    /// A regular file, opened for reading as itself, and its name as the folder holds it (on a
    /// case-insensitive volume it may differ from the name looked up in case only).
    File(File, String),
    /// A link, reparse point, folder or anything else that is not a regular file.
    Other,
}

/// The name `name` in the folder `dir`, opened relative to its handle without following a link
/// (on a case-insensitive volume a name differing only in case is found).
pub(crate) fn lookup(dir: &File, name: &OsStr) -> io::Result<Found> {
    sys::lookup(dir, name)
}

/// Removes `name` in `dir` only while it is the file `ours`; `true` when removed, `false` when
/// another file is there now; gone already is `Ok(false)`.
pub(crate) fn remove_if(dir: &File, name: &OsStr, ours: FolderId) -> io::Result<bool> {
    match sys::remove_if(dir, name, ours) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        r => r,
    }
}

/// A new file `name` in `dir`, created exclusively relative to its handle (owner-only on Unix),
/// open for writing; on Windows the handle also holds `DELETE`, for [`discard_new`].
pub(crate) fn create_new(dir: &File, name: &OsStr) -> io::Result<File> {
    sys::create_new(dir, name)
}

/// Removes `file`, just made by [`create_new`] as `name` in `dir` and whose identity could not
/// be read: on Windows through its own handle, so only this file goes; on Unix by name.
pub(crate) fn discard_new(dir: &File, name: &OsStr, file: File) -> io::Result<()> {
    match sys::discard_new(dir, name, file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// Test hooks of the chain, per thread (the place runs on its caller's thread).
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) mod hooks {
    use std::cell::{Cell, RefCell};

    type Hook = RefCell<Option<Box<dyn FnOnce()>>>;

    thread_local! {
        pub(crate) static BETWEEN: Hook = const { RefCell::new(None) };
        pub(crate) static REFUSE_NOREPLACE: Cell<u32> = const { Cell::new(0) };
        pub(crate) static REFUSE_LINKS: Cell<u32> = const { Cell::new(0) };
        pub(crate) static REFUSE_LINKS_WITH: Cell<i32> = const { Cell::new(0) };
        pub(crate) static CROSS_DEVICE: Cell<u32> = const { Cell::new(0) };
        pub(crate) static CHECKED: Cell<u32> = const { Cell::new(0) };
        /// Windows: the next `n` deletions skip POSIX semantics (the classic disposition).
        pub(crate) static CLASSIC_DELETE: Cell<u32> = const { Cell::new(0) };
        pub(crate) static FOLD_CASE: Cell<bool> = const { Cell::new(false) };
    }

    /// Takes one armed count of `hook`.
    pub(crate) fn take(hook: &'static std::thread::LocalKey<Cell<u32>>) -> bool {
        hook.with(|c| c.replace(c.get().saturating_sub(1))) > 0
    }
}

#[cfg(unix)]
mod sys {
    use std::ffi::{CString, OsStr};
    use std::fs::File;
    use std::io::{self, ErrorKind};
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;

    #[cfg(any(test, feature = "test-hooks"))]
    use super::hooks;
    use super::{FolderId, Found, Name};

    fn c(name: &OsStr) -> io::Result<CString> {
        CString::new(name.as_bytes()).map_err(|_| io::Error::from(ErrorKind::InvalidInput))
    }

    fn check(rc: libc::c_int) -> io::Result<()> {
        if rc < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    /// `fin_store::fsio::place::links_unsupported`.
    fn links_unsupported(e: &io::Error) -> bool {
        e.kind() == ErrorKind::Unsupported
            || e.raw_os_error().is_some_and(|code| {
                [
                    libc::EPERM,
                    libc::EACCES,
                    libc::ENOTSUP,
                    libc::EOPNOTSUPP,
                    libc::ENOSYS,
                    libc::EINVAL,
                ]
                .contains(&code)
            })
    }

    /// `fin_store::fsio::place::exclusive_unsupported`.
    fn exclusive_unsupported(e: &io::Error) -> bool {
        e.kind() == ErrorKind::Unsupported
            || e.raw_os_error().is_some_and(|code| {
                [
                    libc::EPERM,
                    libc::ENOTSUP,
                    libc::EOPNOTSUPP,
                    libc::ENOSYS,
                    libc::EINVAL,
                ]
                .contains(&code)
            })
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn noreplace(fd: (&File, &CString), td: (&File, &CString)) -> io::Result<()> {
        const RENAME_NOREPLACE: libc::c_uint = 1;
        // SAFETY: valid descriptors and NUL-terminated names that outlive the call. The raw
        // syscall works whatever the libc version; a kernel or file system without it fails
        // with ENOSYS/EINVAL, read as unsupported.
        let rc = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                fd.0.as_raw_fd(),
                fd.1.as_ptr(),
                td.0.as_raw_fd(),
                td.1.as_ptr(),
                RENAME_NOREPLACE,
            )
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    /// macOS and iOS.
    #[cfg(target_vendor = "apple")]
    fn noreplace(fd: (&File, &CString), td: (&File, &CString)) -> io::Result<()> {
        // SAFETY: valid descriptors and NUL-terminated names that outlive the call.
        check(unsafe {
            libc::renameatx_np(
                fd.0.as_raw_fd(),
                fd.1.as_ptr(),
                td.0.as_raw_fd(),
                td.1.as_ptr(),
                libc::RENAME_EXCL,
            )
        })
    }

    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    fn noreplace(_fd: (&File, &CString), _td: (&File, &CString)) -> io::Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    fn exclusive(fd: (&File, &CString), td: (&File, &CString)) -> io::Result<()> {
        #[cfg(any(test, feature = "test-hooks"))]
        if hooks::take(&hooks::REFUSE_NOREPLACE) {
            return Err(ErrorKind::Unsupported.into());
        }
        noreplace(fd, td)
    }

    fn link(fd: (&File, &CString), td: (&File, &CString)) -> io::Result<()> {
        #[cfg(any(test, feature = "test-hooks"))]
        if hooks::take(&hooks::REFUSE_LINKS) {
            return Err(io::Error::from_raw_os_error(
                hooks::REFUSE_LINKS_WITH.with(std::cell::Cell::get),
            ));
        }
        // SAFETY: valid descriptors and NUL-terminated names; flags 0 never follows `from`.
        check(unsafe {
            libc::linkat(
                fd.0.as_raw_fd(),
                fd.1.as_ptr(),
                td.0.as_raw_fd(),
                td.1.as_ptr(),
                0,
            )
        })
    }

    fn unlink(dir: &File, name: &CString) -> io::Result<()> {
        // SAFETY: valid descriptor and NUL-terminated name.
        check(unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) })
    }

    /// `to` free (`fstatat` without following), then `renameat`, which replaces a name that
    /// appears between the two. Taken only for [`Name::Content`] and only where both the
    /// no-replace rename and `linkat` are unsupported (SMB, NFS, exFAT), as the plan has it: a
    /// competing Finisher writer of a content name almost always holds the same bytes, so the
    /// replace swaps identical files. Two cases could lose other bytes in that window (review
    /// H2, accepted residual): two uploads whose sanitised stem and extension match and whose
    /// different hashes share their first 16 hex digits (a 64-bit prefix collision) racing for
    /// the short name, and a non-Finisher writer putting other bytes under that exact name in
    /// `sources/`; both only on a file system with neither no-replace primitive.
    fn checked(fd: (&File, &CString), td: (&File, &CString)) -> io::Result<()> {
        // SAFETY: an all-zero `stat` is valid; it is only written by the call.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: valid descriptor, NUL-terminated name and a `stat` to fill.
        let at = unsafe {
            libc::fstatat(
                td.0.as_raw_fd(),
                td.1.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if at == 0 {
            return Err(ErrorKind::AlreadyExists.into());
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::ENOENT) {
            return Err(e);
        }
        #[cfg(any(test, feature = "test-hooks"))]
        {
            hooks::CHECKED.with(|c| c.set(c.get() + 1));
            if let Some(f) = hooks::BETWEEN.with(|h| h.borrow_mut().take()) {
                f();
            }
        }
        // SAFETY: valid descriptors and NUL-terminated names.
        check(unsafe {
            libc::renameat(
                fd.0.as_raw_fd(),
                fd.1.as_ptr(),
                td.0.as_raw_fd(),
                td.1.as_ptr(),
            )
        })
    }

    pub(super) fn place_at(
        from_dir: &File,
        from: &OsStr,
        to_dir: &File,
        to: &OsStr,
        name: Name,
    ) -> io::Result<()> {
        let (from, to) = (c(from)?, c(to)?);
        let (fd, td) = ((from_dir, &from), (to_dir, &to));
        #[cfg(any(test, feature = "test-hooks"))]
        if hooks::take(&hooks::CROSS_DEVICE) {
            return Err(io::Error::from_raw_os_error(libc::EXDEV));
        }
        match exclusive(fd, td) {
            Err(e) if exclusive_unsupported(&e) => {}
            r => return r,
        }
        match link(fd, td) {
            Ok(()) => {
                // The target is complete; a source left by a failed unlink is the caller's
                // temporary, swept as a stale one later.
                let _ = unlink(from_dir, &from);
                return Ok(());
            }
            Err(e) if e.raw_os_error() == Some(libc::EEXIST) => {
                return Err(ErrorKind::AlreadyExists.into());
            }
            Err(e) if !links_unsupported(&e) => return Err(e),
            Err(_) => {}
        }
        if name != Name::Content {
            return Err(ErrorKind::Unsupported.into());
        }
        checked(fd, td)
    }

    pub(super) fn create_new(dir: &File, name: &OsStr) -> io::Result<File> {
        crate::open::create_in(dir, std::path::Path::new(name)).map_err(io::Error::from)
    }

    /// POSIX has no unlink-by-handle: the file is closed and its name unlinked. As for
    /// [`remove_if`], the name is a fresh `.~fin-<ulid>.tmp` that no writer renames onto, so
    /// only a file planted under it in that window can be lost, and nothing outside the folder.
    pub(super) fn discard_new(dir: &File, name: &OsStr, file: File) -> io::Result<()> {
        drop(file);
        unlink(dir, &c(name)?)
    }

    /// The identity is checked through a handle opened at the name, then the name is unlinked:
    /// POSIX has no unlink-by-handle. A file renamed onto the name between the two would go
    /// unchecked; as for the sweep (`ingest_place::sweep_temps`), the name is a fresh
    /// `.~fin-<ulid>.tmp` that no writer renames onto, so only a file planted under it can be
    /// lost, and nothing outside the folder.
    pub(super) fn remove_if(dir: &File, name: &OsStr, ours: FolderId) -> io::Result<bool> {
        match lookup(dir, name)? {
            Found::File(f, _) if crate::create::folder_id(&f)? == ours => {}
            Found::Absent => return Err(ErrorKind::NotFound.into()),
            _ => return Ok(false),
        }
        unlink(dir, &c(name)?)?;
        Ok(true)
    }

    pub(super) fn lookup(dir: &File, name: &OsStr) -> io::Result<Found> {
        #[cfg(all(target_os = "linux", any(test, feature = "test-hooks")))]
        if hooks::FOLD_CASE.with(std::cell::Cell::get) {
            return match folded(dir, name)? {
                Some(n) => open_found(dir, &n, name),
                None => Ok(Found::Absent),
            };
        }
        open_found(dir, name, name)
    }

    /// `name` opened in `dir`; `asked` is the name the caller looked up.
    fn open_found(dir: &File, name: &OsStr, asked: &OsStr) -> io::Result<Found> {
        let cn = c(name)?;
        let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
        // SAFETY: valid descriptor and NUL-terminated name.
        let fd = unsafe { libc::openat(dir.as_raw_fd(), cn.as_ptr(), flags) };
        if fd < 0 {
            let e = io::Error::last_os_error();
            return match e.raw_os_error() {
                Some(libc::ENOENT) => Ok(Found::Absent),
                // A link at the name (`O_NOFOLLOW`).
                Some(libc::ELOOP) => Ok(Found::Other),
                _ => Err(e),
            };
        }
        // SAFETY: a descriptor the call just opened, owned by nobody else.
        let file = unsafe { <File as std::os::fd::FromRawFd>::from_raw_fd(fd) };
        if !file.metadata()?.is_file() {
            return Ok(Found::Other);
        }
        let disk =
            on_disk_name(dir, &file, asked).unwrap_or_else(|| asked.to_string_lossy().into_owned());
        Ok(Found::File(file, disk))
    }

    /// The name as the folder holds it, from the handle (`F_GETPATH`).
    #[cfg(target_vendor = "apple")]
    fn on_disk_name(_dir: &File, file: &File, _asked: &OsStr) -> Option<String> {
        let mut buf = vec![0u8; libc::PATH_MAX as usize];
        // SAFETY: a live descriptor and a buffer of PATH_MAX bytes, as F_GETPATH requires.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } < 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0)?;
        let path = std::path::Path::new(OsStr::from_bytes(&buf[..end]));
        Some(path.file_name()?.to_string_lossy().into_owned())
    }

    /// The name as the folder holds it (review Low: a case-insensitive volume on Linux, e.g.
    /// exFAT, VFAT, SMB or an ext4 casefold folder, opens a name that differs in case): the
    /// folder's own entries, read from a duplicate of its handle, the one spelled as `asked` if
    /// there is one, else the one equal to it ignoring ASCII case (placed names are ASCII).
    #[cfg(not(target_vendor = "apple"))]
    fn on_disk_name(dir: &File, _file: &File, asked: &OsStr) -> Option<String> {
        // SAFETY: a live descriptor; the duplicate is owned by the stream below.
        let dup = unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
        if dup < 0 {
            return None;
        }
        // SAFETY: `dup` is ours; `fdopendir` takes it over (closed by `closedir`).
        let stream = unsafe { libc::fdopendir(dup) };
        if stream.is_null() {
            // SAFETY: `dup` is still ours when `fdopendir` failed.
            unsafe { libc::close(dup) };
            return None;
        }
        // SAFETY: a fresh stream; its position is the descriptor's, which a duplicate shares.
        unsafe { libc::rewinddir(stream) };
        let mut folded = None;
        loop {
            // SAFETY: a live stream; the entry stays valid until the next call.
            let entry = unsafe { libc::readdir(stream) };
            if entry.is_null() {
                break;
            }
            // SAFETY: `d_name` is a NUL-terminated name in the live entry.
            let n = unsafe { std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()) }.to_bytes();
            if n == asked.as_bytes() {
                folded = Some(n.to_vec());
                break;
            }
            if folded.is_none() && n.eq_ignore_ascii_case(asked.as_bytes()) {
                folded = Some(n.to_vec());
            }
        }
        // SAFETY: the stream opened above, closed once.
        unsafe { libc::closedir(stream) };
        folded.map(|n| String::from_utf8_lossy(&n).into_owned())
    }

    /// Test hook: the entry of `dir` equal to `name` ignoring ASCII case, as a case-insensitive
    /// volume finds it.
    #[cfg(all(target_os = "linux", any(test, feature = "test-hooks")))]
    fn folded(dir: &File, name: &OsStr) -> io::Result<Option<std::ffi::OsString>> {
        let listed = std::fs::read_dir(format!("/proc/self/fd/{}", dir.as_raw_fd()))?;
        for e in listed {
            let n = e?.file_name();
            if n.as_bytes().eq_ignore_ascii_case(name.as_bytes()) {
                return Ok(Some(n));
            }
        }
        Ok(None)
    }
}

#[cfg(windows)]
#[path = "place_at_windows.rs"]
mod sys;
