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
//! When no identity could be taken (a file system without one), the path is used, as before.

#[cfg(unix)]
use std::fs::File;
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

/// Device and inode, `None` without an inode.
#[cfg(unix)]
fn id(m: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    (m.ino() != 0).then(|| (m.dev(), m.ino()))
}
