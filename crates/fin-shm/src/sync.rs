//! The durable sync of a file this crate wrote (a copy into a destination, a job input, an
//! output before its rename), shared with the crates that write files a network volume can
//! hold: fin-workers (`out/`), fin-registry (registry folders, the plugin store), fin-fetch and
//! fin-fonts (server-data caches) and fin-probe (staged copies).
//! `fin render --out` can name an SMB share, and server data can be on one with
//! `allow_nonlocal`.
//!
//! The same approach as `fin_store::fsio::sync_file`, which project folders on SMB shares use.
//! It is not shared with fin-store because neither crate may link the other
//! (`scripts/check-crate-deps.mjs`: `fin` links fin-store but no media crate, fin-shm among
//! them; the plugin SDK links fin-shm but nothing of the server). Two crates keep their own
//! copy: the plugin SDK (`fin-plugin-sdk/src/durable.rs`: a command-only plugin does not link
//! fin-shm) and fin-journal (`fin-journal/src/durable.rs`: it links only fin-core).

use std::fs::File;
use std::io;

/// Makes `file`'s data and metadata durable (Windows: `FlushFileBuffers`, so `file` must be
/// open for writing there; elsewhere but Apple: `fsync`).
///
/// On Apple platforms `File::sync_all` is `fcntl(F_FULLFSYNC)` with no fallback, which macOS
/// smbfs refuses with `ENOTSUP`: every copy onto an SMB share failed after it was written.
/// `F_FULLFSYNC` (which also flushes the drive's write cache on a local disk) is tried first;
/// a filesystem that does not implement it (`ENOTSUP`; `ENOTTY` and `EINVAL`, which other
/// filesystems answer for an fcntl they lack) gets a plain `fsync(2)`. Any other error is
/// returned.
///
/// The trade-off: on SMB a plain `fsync` pushes the data to the server (the client sends its
/// cached writes and a flush), but it is no full barrier: whether the server's own disk cache
/// is flushed is up to the server, so a power loss there can still lose the tail of a file
/// this call reported durable. `F_FULLFSYNC` would give no more; the share cannot take it.
#[cfg(target_vendor = "apple")]
pub fn sync_file(file: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let fd = file.as_raw_fd();
    let full = crate::hooks::full_sync_fault().map_or_else(
        // SAFETY: `file` owns `fd` for the whole call; F_FULLFSYNC takes no argument.
        || retry(&|| unsafe { libc::fcntl(fd, libc::F_FULLFSYNC) }),
        Err,
    );
    match full {
        Err(e)
            if matches!(
                e.raw_os_error(),
                Some(libc::ENOTSUP | libc::ENOTTY | libc::EINVAL)
            ) =>
        {
            crate::hooks::count_plain_sync();
            // SAFETY: as above.
            retry(&|| unsafe { libc::fsync(fd) })
        }
        result => result,
    }
}

#[cfg(not(target_vendor = "apple"))]
pub fn sync_file(file: &File) -> io::Result<()> {
    file.sync_all()
}

/// `f` until it is not `-1` with `EINTR`; `-1` is the OS error.
#[cfg(target_vendor = "apple")]
fn retry(f: &dyn Fn() -> libc::c_int) -> io::Result<()> {
    loop {
        if f() != -1 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}
