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

/// Removes the file `name` in `dir`, relative to its handle and never through a link (a link at
/// the name is removed itself); gone already counts as done.
pub(crate) fn remove_at(dir: &File, name: &OsStr) -> io::Result<()> {
    match sys::remove_at(dir, name) {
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
    use super::{Found, Name};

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

    /// `to` free (`fstatat` without following), then `renameat`.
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

    pub(super) fn remove_at(dir: &File, name: &OsStr) -> io::Result<()> {
        unlink(dir, &c(name)?)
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
mod sys {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io::{self, ErrorKind};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Wdk::Storage::FileSystem::{
        FILE_NON_DIRECTORY_FILE, FILE_RENAME_INFORMATION, FileRenameInformation,
        NtSetInformationFile,
    };
    #[cfg(any(test, feature = "test-hooks"))]
    use windows_sys::Win32::Foundation::ERROR_NOT_SAME_DEVICE;
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HANDLE, RtlNtStatusToDosError,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO,
        FILE_DISPOSITION_INFO_EX, FILE_READ_ATTRIBUTES, FileDispositionInfo, FileDispositionInfoEx,
        SYNCHRONIZE, SetFileInformationByHandle,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    #[cfg(any(test, feature = "test-hooks"))]
    use super::hooks;
    use super::{Found, Name};

    /// `name` in `dir` opened as itself with `DELETE` access (never through a reparse point);
    /// a folder is refused.
    fn for_delete(dir: &File, name: &OsStr) -> io::Result<File> {
        let access = DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
        crate::open::entry_in(dir, name, access, FILE_NON_DIRECTORY_FILE)
    }

    /// Every Windows file system takes the no-replace rename: `name` needs no fallback.
    pub(super) fn place_at(
        from_dir: &File,
        from: &OsStr,
        to_dir: &File,
        to: &OsStr,
        _name: Name,
    ) -> io::Result<()> {
        #[cfg(any(test, feature = "test-hooks"))]
        if hooks::take(&hooks::CROSS_DEVICE) {
            return Err(io::Error::from_raw_os_error(ERROR_NOT_SAME_DEVICE as i32));
        }
        let file = for_delete(from_dir, from)?;
        let name: Vec<u16> = to.encode_wide().collect();
        if name.is_empty() || name.iter().any(|&c| matches!(c, 0 | 0x5C | 0x2F | 0x3A)) {
            return Err(ErrorKind::InvalidInput.into());
        }
        // FILE_RENAME_INFORMATION ends in a variable-length name: a buffer of u64s keeps it
        // aligned.
        let head = std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName);
        let len = head + name.len() * 2;
        let mut buf = vec![0u64; len.div_ceil(8)];
        let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
        // SAFETY: `buf` holds `len` bytes, aligned for the struct; the name is copied into its
        // tail, which the buffer covers.
        unsafe {
            (*info).Anonymous.ReplaceIfExists = false;
            (*info).RootDirectory = to_dir.as_raw_handle() as HANDLE;
            (*info).FileNameLength = (name.len() * 2) as u32;
            std::ptr::copy_nonoverlapping(
                name.as_ptr(),
                (&raw mut (*info).FileName).cast::<u16>(),
                name.len(),
            );
        }
        // SAFETY: an all-zero IO_STATUS_BLOCK is valid; it is only written by the call.
        let mut iosb: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
        // SAFETY: a live handle with DELETE access and a buffer of `len` bytes.
        let st = unsafe {
            NtSetInformationFile(
                file.as_raw_handle() as HANDLE,
                &mut iosb,
                info.cast(),
                len as u32,
                FileRenameInformation,
            )
        };
        if st < 0 {
            // SAFETY: a pure mapping function. STATUS_OBJECT_NAME_COLLISION maps to
            // ERROR_ALREADY_EXISTS (`AlreadyExists`), STATUS_NOT_SAME_DEVICE to
            // ERROR_NOT_SAME_DEVICE (`CrossesDevices`).
            return Err(io::Error::from_raw_os_error(
                unsafe { RtlNtStatusToDosError(st) } as i32,
            ));
        }
        Ok(())
    }

    pub(super) fn remove_at(dir: &File, name: &OsStr) -> io::Result<()> {
        let file = match for_delete(dir, name) {
            Err(e)
                if matches!(e.raw_os_error(), Some(c) if c == ERROR_FILE_NOT_FOUND as i32
                    || c == ERROR_PATH_NOT_FOUND as i32) =>
            {
                return Err(ErrorKind::NotFound.into());
            }
            r => r?,
        };
        let attrs = std::os::windows::fs::MetadataExt::file_attributes(&file.metadata()?);
        if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 && attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
            return Err(ErrorKind::IsADirectory.into());
        }
        // POSIX semantics (NTFS, Windows 10 1709 and later): the name goes at once, even while
        // another handle holds the file open (a poisoned session's staging handle after a
        // same-volume move); elsewhere the classic delete-on-last-close.
        let ex = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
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
            return Ok(());
        }
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: as above.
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

    pub(super) fn lookup(dir: &File, name: &OsStr) -> io::Result<Found> {
        use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
        use windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_READ;
        let file =
            match crate::open::entry_in(dir, name, FILE_GENERIC_READ, FILE_NON_DIRECTORY_FILE) {
                Ok(f) => f,
                Err(e) => {
                    return match e.raw_os_error() {
                        Some(c)
                            if c == ERROR_FILE_NOT_FOUND as i32
                                || c == ERROR_PATH_NOT_FOUND as i32 =>
                        {
                            Ok(Found::Absent)
                        }
                        // A folder at the name, or one this process may not read.
                        Some(c) if c == ERROR_ACCESS_DENIED as i32 => Ok(Found::Other),
                        _ => Err(e),
                    };
                }
            };
        let attrs = std::os::windows::fs::MetadataExt::file_attributes(&file.metadata()?);
        if attrs & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0 {
            return Ok(Found::Other);
        }
        let disk = on_disk_name(&file).unwrap_or_else(|| name.to_string_lossy().into_owned());
        Ok(Found::File(file, disk))
    }

    /// The name as the folder holds it (`FileNameInfo`: the path from the volume's root, in
    /// the case it was created in).
    fn on_disk_name(file: &File) -> Option<String> {
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_NAME_INFO, FileNameInfo, GetFileInformationByHandleEx,
        };
        let mut buf = vec![0u64; 8 * 1024 / 8 + 1];
        let len = (buf.len() * 8) as u32;
        // SAFETY: a live handle and an aligned buffer of `len` bytes.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileNameInfo,
                buf.as_mut_ptr().cast(),
                len,
            )
        };
        if ok == 0 {
            return None;
        }
        let info = buf.as_ptr().cast::<FILE_NAME_INFO>();
        // SAFETY: the call filled the struct; its name (FileNameLength bytes) lies in `buf`.
        let wide = unsafe {
            let n = ((*info).FileNameLength as usize / 2).min((len as usize - 4) / 2);
            std::slice::from_raw_parts((&raw const (*info).FileName).cast::<u16>(), n)
        };
        let full = String::from_utf16(wide).ok()?;
        full.rsplit('\\').next().map(str::to_owned)
    }
}
