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
use std::io::{Read, Write};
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
    #[cfg(unix)]
    pub(super) fn is_at(&self, dir: &Path) -> bool {
        let here = std::fs::metadata(dir).ok().and_then(|m| id(&m));
        here.is_some() && here == self.handle.metadata().ok().and_then(|m| id(&m))
    }

    #[cfg(not(unix))]
    pub(super) fn is_at(&self, dir: &Path) -> bool {
        crate::identity::dir_identity(dir).as_ref() == Some(&self.id)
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
            let mut file = self.open_record(libc::O_RDONLY)?;
            uncached(&file);
            let mut out = Vec::new();
            file.read_to_end(&mut out)?;
            Ok(out)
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
                let wrote = self.open_record(libc::O_WRONLY).and_then(|mut f| {
                    f.write_all(bytes)?;
                    crate::fsio::sync_file(&f)
                });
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

/// Asks the OS not to serve `file` from its cache (as `fsio::read_uncached_once` falls back
/// to): `F_NOCACHE` on Apple platforms, dropping the cached pages elsewhere. Advice only.
#[cfg(unix)]
fn uncached(file: &File) {
    use std::os::fd::AsRawFd;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    // SAFETY: `file` owns the descriptor for the whole call; F_NOCACHE takes an int.
    unsafe {
        libc::fcntl(file.as_raw_fd(), libc::F_NOCACHE, 1);
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    // SAFETY: as above; advice only.
    unsafe {
        libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "linux",
        target_os = "android"
    )))]
    let _ = file.as_raw_fd();
}

/// Device and inode, `None` without an inode.
#[cfg(unix)]
fn id(m: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    (m.ino() != 0).then(|| (m.dev(), m.ino()))
}
