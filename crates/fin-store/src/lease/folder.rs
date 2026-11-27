//! [`Acquired`]: the `.finisher` folder a branch lease was acquired in, kept as that folder,
//! not its path, so every release and mend of the lease writes the record it acquired (#629,
//! spec §3.5 "The folder released is the folder acquired"; `super::branch::ours`).
//!
//! The lease reaches its record by path (spec §3.5): a beat's pass or a fence that finds
//! another folder's record there loses the lease. A release or mend instead runs at the folder
//! acquired:
//! - while the path still reaches it (the same device and inode on Unix, volume serial and
//!   file id on Windows), there;
//! - else, on Linux and macOS, at the folder's path now, read from a directory handle kept
//!   open since the acquisition (`/proc/self/fd`, `F_GETPATH`) and accepted only when it is
//!   still that folder. A Unix handle does not stop the folder being renamed or removed;
//! - else (Windows, where a handle kept open would block renaming the project folder; other
//!   Unixes; a folder removed for good) nothing is released, and the record left behind is
//!   held until it goes stale, as after a crash. Never another folder's record, even one
//!   that names our server id and epoch (a copy made while held).
//!
//! On Unix the record is read and written, and the claims listed, through the handle (`openat`
//! of `leases`, then of the record or `fdopendir`: [`Acquired::read_lease_file`],
//! [`Acquired::write_lease_file`], [`Acquired::list_claims`]), so a folder swapped in after the
//! last look is never written, nor its claims taken for ours.
//!
//! When no identity could be taken (a file system without one), the path is used.

#[cfg(unix)]
use std::fs::File;
use std::io;
#[cfg(unix)]
use std::io::Write;
use std::path::{Path, PathBuf};

/// The folder a lease was acquired in (module docs).
pub(super) struct Acquired {
    #[cfg(unix)]
    handle: File,
    #[cfg(not(unix))]
    id: String,
}

impl Acquired {
    /// The folder at `dir` now (right after acquiring it), or `None` if it has no identity.
    pub(super) fn open(dir: &Path) -> Option<Acquired> {
        #[cfg(unix)]
        {
            let handle = File::open(dir).ok()?;
            id(&handle.metadata().ok()?)?;
            Some(Acquired { handle })
        }
        #[cfg(not(unix))]
        {
            crate::identity::dir_identity(dir).map(|id| Acquired { id })
        }
    }

    /// Where the folder acquired is now: `dir` while it still reaches it, else its new path
    /// where that can be told (module docs). `Err`: not to be released.
    pub(super) fn locate(&self, dir: &Path) -> Result<PathBuf, String> {
        if self.is_at(dir) {
            return Ok(dir.to_path_buf());
        }
        let moved = self.path_now().filter(|p| self.is_at(p));
        moved.ok_or_else(|| {
            format!(
                "{} is no longer the folder this lease was acquired in, and that folder cannot be found",
                dir.display()
            )
        })
    }

    /// Whether `dir` reaches the folder acquired.
    pub(super) fn is_at(&self, dir: &Path) -> bool {
        self.reaches(dir) == Some(true)
    }

    /// Whether `dir` reaches the folder acquired: `Some(false)` when it reaches another folder
    /// or none, `None` when that cannot be told now (a failed look, a share reconnecting).
    #[cfg(unix)]
    pub(super) fn reaches(&self, dir: &Path) -> Option<bool> {
        let here = match std::fs::metadata(dir) {
            Ok(m) => id(&m),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Some(false),
            Err(_) => return None,
        };
        let acquired = self.handle.metadata().ok().and_then(|m| id(&m))?;
        Some(here == Some(acquired))
    }

    #[cfg(not(unix))]
    pub(super) fn reaches(&self, dir: &Path) -> Option<bool> {
        crate::identity::dir_identity(dir).map(|id| id == self.id)
    }

    #[cfg(target_os = "linux")]
    fn path_now(&self) -> Option<PathBuf> {
        use std::os::fd::AsRawFd;
        std::fs::read_link(format!("/proc/self/fd/{}", self.handle.as_raw_fd())).ok()
    }

    #[cfg(any(target_os = "macos", target_os = "ios"))]
    fn path_now(&self) -> Option<PathBuf> {
        use std::ffi::{CStr, OsStr};
        use std::os::fd::AsRawFd;
        use std::os::unix::ffi::OsStrExt;
        let mut buf = vec![0u8; libc::PATH_MAX as usize + 1];
        // SAFETY: `handle` owns the descriptor for the whole call; F_GETPATH writes at most
        // MAXPATHLEN (PATH_MAX) bytes, NUL included, into a buffer that large.
        if unsafe { libc::fcntl(self.handle.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } == -1
        {
            return None;
        }
        let path = CStr::from_bytes_until_nul(&buf).ok()?;
        Some(PathBuf::from(OsStr::from_bytes(path.to_bytes())))
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "ios")))]
    fn path_now(&self) -> Option<PathBuf> {
        None
    }
}

impl Acquired {
    /// `name` in `leases/` of the folder acquired, read uncached: through the handle on Unix
    /// (`openat` of `leases`, then of `name`, never through a link), else at `path`.
    pub(super) fn read_lease_file(&self, name: &str, path: &Path) -> io::Result<Vec<u8>> {
        #[cfg(unix)]
        {
            let _ = path;
            read_at(&self.open_leases().map_err(no_stale_retry)?, name)
        }
        #[cfg(not(unix))]
        {
            let _ = name;
            crate::fsio::read_uncached_once(path)
        }
    }

    /// [`crate::fsio::write_in_place`] of `name` in `leases/` of the folder acquired: through
    /// the handle on Unix (never creating it, never through a link), else at `path`.
    pub(super) fn write_lease_file(&self, name: &str, path: &Path, bytes: &[u8]) -> io::Result<()> {
        #[cfg(unix)]
        {
            let _ = path;
            write_at(&|| self.open_leases(), name, bytes)
        }
        #[cfg(not(unix))]
        {
            let _ = name;
            crate::fsio::write_in_place(path, bytes)
        }
    }

    /// `claims` in `leases/` of the folder acquired ([`super::claim::list_in`]): listed through
    /// the handle on Unix (`openat` of `leases`, `fdopendir`, each claim's mtime by `openat` on
    /// Linux, `fstatat` elsewhere, never through a link), else at `path` (`leases/` there).
    pub(super) fn list_claims(
        &self,
        path: &Path,
        claims: super::names::Claims,
    ) -> io::Result<Vec<super::claim::ClaimFile>> {
        #[cfg(unix)]
        {
            super::claim::list_by(path, claims, &|keep| {
                dir_entries(self.open_leases().map_err(no_stale_retry)?, keep)
            })
        }
        #[cfg(not(unix))]
        {
            super::claim::list_in(path, claims)
        }
    }

    /// `leases/` beside the handle (`openat`), a directory, never through a link.
    #[cfg(unix)]
    fn open_leases(&self) -> io::Result<File> {
        open_at(
            &self.handle,
            super::names::LEASES_DIR,
            libc::O_RDONLY | libc::O_DIRECTORY,
        )
    }
}

/// `name` in the directory `dir`, read uncached through `openat`.
#[cfg(unix)]
fn read_at(dir: &File, name: &str) -> io::Result<Vec<u8>> {
    crate::fsio::read_uncached_by(&|flags| open_at(dir, name, libc::O_RDONLY | flags))
        .map_err(no_stale_retry)
}

/// `bytes` written in place over the start of `name` in the directory `dir` opens (reopened
/// for each attempt), then synced, retrying transient errors as `fsio::write_in_place` does.
#[cfg(unix)]
fn write_at(dir: &dyn Fn() -> io::Result<File>, name: &str, bytes: &[u8]) -> io::Result<()> {
    let mut attempt = 0;
    loop {
        let wrote = dir()
            .and_then(|d| open_at(&d, name, libc::O_WRONLY))
            .and_then(|mut f| {
                f.write_all(bytes)?;
                crate::fsio::sync_file(&f)
            })
            .map_err(no_stale_retry);
        match wrote {
            Err(e) if attempt < crate::fsio::RETRIES && crate::fsio::is_transient(&e) => {
                attempt += 1;
                std::thread::sleep(crate::fsio::RETRY_DELAY);
            }
            other => return other,
        }
    }
}

/// The names in the directory `dir` that `keep` takes, each with its mtime (read through
/// `dir`: [`Acquired::list_claims`]), never following a link.
#[cfg(unix)]
fn dir_entries(
    dir: File,
    keep: &dyn Fn(&str) -> bool,
) -> io::Result<Vec<(String, Option<std::time::SystemTime>)>> {
    use std::os::fd::{AsRawFd, FromRawFd};
    // `readdir` goes through its own descriptor; `dir` stays for the `openat`/`fstatat` below.
    // SAFETY: `dir` owns its descriptor for the whole call.
    let fd = unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a new descriptor that nothing else owns; on success the stream owns it.
    let stream = unsafe { libc::fdopendir(fd) };
    if stream.is_null() {
        let e = io::Error::last_os_error();
        // SAFETY: `fdopendir` failed, so `fd` is still ours to close.
        drop(unsafe { File::from_raw_fd(fd) });
        return Err(e);
    }
    let stream = Stream(stream);
    let mut names = vec![];
    loop {
        clear_errno();
        // SAFETY: `stream.0` is an open directory stream used by this thread alone.
        let entry = unsafe { libc::readdir(stream.0) };
        if entry.is_null() {
            let e = io::Error::last_os_error();
            if e.raw_os_error().is_some_and(|n| n != 0) {
                return Err(no_stale_retry(e));
            }
            break;
        }
        // SAFETY: a non-null `readdir` entry holds a NUL-terminated name, valid until the
        // next `readdir` on the stream; it is copied out at once.
        let name = unsafe { std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()) };
        if let Some(n) = name.to_str().ok().filter(|n| keep(n)) {
            names.push(n.to_owned());
        }
    }
    drop(stream);
    Ok(names
        .into_iter()
        .map(|n| {
            let mtime = mtime_at(&dir, &n);
            (n, mtime)
        })
        .collect())
}

/// An open `DIR` stream, closed on drop.
#[cfg(unix)]
struct Stream(*mut libc::DIR);

#[cfg(unix)]
impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the stream is open and closed only here.
        unsafe { libc::closedir(self.0) };
    }
}

/// `errno` set to 0, so `readdir`'s end of the directory tells from its failure. Where it
/// cannot be set, an end may read as a failure (a release then retries: never a wrong yes).
#[cfg(unix)]
fn clear_errno() {
    #[cfg(target_os = "linux")]
    // SAFETY: the thread's own `errno`.
    unsafe {
        *libc::__errno_location() = 0;
    }
    // Bionic names it `__errno` (it has no `__errno_location`).
    #[cfg(target_os = "android")]
    // SAFETY: the thread's own `errno`.
    unsafe {
        *libc::__errno() = 0;
    }
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    // SAFETY: the thread's own `errno`.
    unsafe {
        *libc::__error() = 0;
    }
}

/// `name`'s mtime in the directory `dir` (`None`: not read), never through a link: on Linux
/// asked of the server (`openat`, [`crate::fsio::modified_on_server`]), elsewhere `fstatat`.
#[cfg(unix)]
fn mtime_at(dir: &File, name: &str) -> Option<std::time::SystemTime> {
    #[cfg(target_os = "linux")]
    {
        let f = open_at(dir, name, libc::O_RDONLY | libc::O_NONBLOCK).ok()?;
        crate::fsio::modified_on_server(&f).ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        use std::os::fd::AsRawFd;
        let c = std::ffi::CString::new(name).ok()?;
        // SAFETY: an all-zero `stat` is a valid value for `fstatat` to fill.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: `dir` owns its descriptor for the call; `c` is a C string; `st` is writable.
        let r = unsafe {
            libc::fstatat(
                dir.as_raw_fd(),
                c.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if r != 0 {
            return None;
        }
        let secs = u64::try_from(st.st_mtime).ok()?;
        let nanos = u32::try_from(st.st_mtime_nsec).ok()?;
        std::time::UNIX_EPOCH.checked_add(std::time::Duration::new(secs, nanos))
    }
}

/// `name` beside the directory `dir` (`openat`), never through a link and never created.
#[cfg(unix)]
fn open_at(dir: &File, name: &str, flags: libc::c_int) -> io::Result<File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    let name = std::ffi::CString::new(name).map_err(io::Error::other)?;
    let flags = flags | libc::O_CLOEXEC | libc::O_NOFOLLOW;
    // SAFETY: `dir` owns its descriptor for the whole call and `name` is a C string.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `openat` returned a new descriptor that nothing else owns.
    Ok(unsafe { File::from_raw_fd(fd) })
}

impl Acquired {
    /// The folder's identity for the in-process registry, from the handle: the same value
    /// [`identity_at`] gives for the path while the path still reaches this folder.
    pub(super) fn identity(&self) -> Option<String> {
        #[cfg(unix)]
        {
            key_id(&self.handle.metadata().ok()?)
        }
        #[cfg(not(unix))]
        {
            Some(self.id.clone())
        }
    }
}

/// The identity of the folder at `dir` now, for the in-process registry: on Unix device and
/// inode, with the birth time on Linux where the file system records one, all from one look;
/// elsewhere [`crate::identity::dir_identity`]. `None` without one.
pub(super) fn identity_at(dir: &Path) -> Option<String> {
    #[cfg(unix)]
    {
        key_id(&std::fs::metadata(dir).ok()?)
    }
    #[cfg(not(unix))]
    {
        crate::identity::dir_identity(dir)
    }
}

/// [`identity_at`] from one `stat` (std takes it with `statx` on Linux, birth time included).
#[cfg(unix)]
fn key_id(m: &std::fs::Metadata) -> Option<String> {
    let (dev, ino) = id(m)?;
    #[cfg(target_os = "linux")]
    {
        let born = m.created().ok();
        let ns = born.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        if let Some(ns) = ns.map(|d| d.as_nanos()).filter(|&n| n != 0) {
            return Some(format!("{dev}:{ino}:{ns}"));
        }
    }
    Some(format!("{dev}:{ino}"))
}

/// A stale NFS handle (`ESTALE`) stays stale through a held directory handle, unlike a
/// reopen by path: not retried (`fsio::is_transient` sees no OS error), so the release fails
/// closed at once.
#[cfg(unix)]
fn no_stale_retry(e: io::Error) -> io::Error {
    if e.raw_os_error() == Some(libc::ESTALE) {
        io::Error::other(e)
    } else {
        e
    }
}

/// Device and inode, `None` without an inode.
#[cfg(unix)]
fn id(m: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    (m.ino() != 0).then(|| (m.dev(), m.ino()))
}
