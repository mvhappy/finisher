//! [`Acquired`]: the `.finisher` folder a lease was acquired in, kept as that folder, not its
//! path, so a clean close releases the record it acquired (#629).
//!
//! The lease reaches `lease.json` by path (spec §3.5): a heartbeat or fence that finds
//! another folder's record there (the project folder renamed away and another put at its
//! path) loses the lease, as before (marked `moved`, so that loss alone does not stop a
//! release). The release alone goes through the folder acquired:
//! - while the path still reaches it (the same device and inode on Unix, volume serial and
//!   file id on Windows), the path, as before;
//! - else, on Linux and macOS, the folder's path now, read from a directory handle kept
//!   open since the acquisition (`/proc/self/fd`, `F_GETPATH`) and accepted only when it is
//!   still that folder; the release then runs its usual looks there (our record, no newer
//!   claim). A Unix handle does not stop the folder being renamed or removed;
//! - else (Windows, where a handle kept open would block renaming the project folder; other
//!   Unixes; a folder removed for good) nothing is released, and the record left behind is
//!   held until it goes stale, as after a crash. Never another folder's record, even one
//!   that names our server id and epoch (a copy made while held).
//!
//! The release's own write and read-back of `lease.json` go through the handle on Unix
//! (`openat`), so a folder swapped in after its last look is never written.
//!
//! When no identity could be taken (a file system without one), the path is used, as before.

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
    /// `lease.json` of the folder acquired, read uncached: through the handle on Unix (the
    /// path cannot reach another folder put there), else at `path`.
    pub(super) fn read_record(&self, path: &Path) -> io::Result<Vec<u8>> {
        #[cfg(unix)]
        {
            let _ = path;
            crate::fsio::read_uncached_by(&|flags| self.open_record(libc::O_RDONLY | flags))
                .map_err(no_stale_retry)
        }
        #[cfg(not(unix))]
        {
            crate::fsio::read_uncached_once(path)
        }
    }

    /// [`crate::fsio::write_in_place`] of `lease.json` in the folder acquired: through the
    /// handle on Unix (never creating it), else at `path`.
    pub(super) fn write_record(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        #[cfg(unix)]
        {
            let _ = path;
            let mut attempt = 0;
            loop {
                let wrote = self
                    .open_record(libc::O_WRONLY)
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
        #[cfg(not(unix))]
        {
            crate::fsio::write_in_place(path, bytes)
        }
    }

    /// `lease.json` beside the handle (`openat`), never through a link.
    #[cfg(unix)]
    fn open_record(&self, flags: libc::c_int) -> io::Result<File> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let name = std::ffi::CString::new(super::record::FILE).map_err(io::Error::other)?;
        let flags = flags | libc::O_CLOEXEC | libc::O_NOFOLLOW;
        // SAFETY: `handle` owns its descriptor for the whole call and `name` is a C string.
        let fd = unsafe { libc::openat(self.handle.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `openat` returned a new descriptor that nothing else owns.
        Ok(unsafe { File::from_raw_fd(fd) })
    }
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
