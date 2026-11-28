//! The durable sync of a journal file or directory, in `<server-data>/events/` (a network
//! volume with `allow_nonlocal`).
//!
//! The same approach as `fin_shm::sync_file` (and `fin_store::fsio::sync_file`); it is not
//! shared because fin-journal links no workspace crate but fin-core (`tests/journal.rs`
//! `no_network_crates_in_tree`: the dataset builder reads the journal with nothing else).

use std::fs::File;
use std::io;

/// Makes `file`'s data and metadata durable.
///
/// On Apple platforms `File::sync_all` is `fcntl(F_FULLFSYNC)` with no fallback, which macOS
/// smbfs refuses with `ENOTSUP`. `F_FULLFSYNC` (which also flushes a local drive's write cache)
/// is tried first; a filesystem that does not implement it (`ENOTSUP`; `ENOTTY`, `EINVAL`) gets
/// a plain `fsync(2)`. Any other error is returned. Elsewhere this is `sync_all`.
///
/// The trade-off: on SMB a plain `fsync` pushes the data to the server, but it is no full
/// barrier: whether the server's own disk cache is flushed is up to the server.
pub(crate) fn sync_file(file: &File) -> io::Result<()> {
    #[cfg(target_vendor = "apple")]
    {
        use std::os::fd::AsRawFd;
        let fd = file.as_raw_fd();
        let full = fault().map_or_else(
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
                #[cfg(test)]
                PLAIN.with(|c| c.set(c.get() + 1));
                // SAFETY: as above.
                retry(&|| unsafe { libc::fsync(fd) })
            }
            result => result,
        }
    }
    #[cfg(not(target_vendor = "apple"))]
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

// The test seam: the `F_FULLFSYNC` error to inject, and the fallbacks taken, on this thread.
#[cfg(all(test, target_vendor = "apple"))]
thread_local! {
    static FAULT: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    static PLAIN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(all(test, target_vendor = "apple"))]
fn fault() -> Option<io::Error> {
    match FAULT.with(std::cell::Cell::get) {
        0 => None,
        e => Some(io::Error::from_raw_os_error(e)),
    }
}

#[cfg(all(not(test), target_vendor = "apple"))]
fn fault() -> Option<io::Error> {
    None
}

#[cfg(all(test, target_vendor = "apple"))]
mod tests {
    use super::{FAULT, PLAIN, sync_file};

    fn synced_with(errno: i32) -> (std::io::Result<()>, u32) {
        let dir = tempfile::tempdir().unwrap();
        let f = std::fs::File::create(dir.path().join("f")).unwrap();
        FAULT.with(|c| c.set(errno));
        PLAIN.with(|c| c.set(0));
        let r = sync_file(&f);
        FAULT.with(|c| c.set(0));
        (r, PLAIN.with(std::cell::Cell::get))
    }

    /// macOS smbfs answers `F_FULLFSYNC` with `ENOTSUP`: a plain `fsync` follows.
    #[test]
    fn a_refused_full_sync_falls_back_to_fsync() {
        for errno in [libc::ENOTSUP, libc::ENOTTY, libc::EINVAL] {
            let (r, plain) = synced_with(errno);
            assert!(r.is_ok(), "errno {errno}: {r:?}");
            assert_eq!(plain, 1, "errno {errno}");
        }
    }

    #[test]
    fn any_other_error_is_returned() {
        for errno in [libc::EIO, libc::EBADF] {
            let (r, plain) = synced_with(errno);
            assert_eq!(r.unwrap_err().raw_os_error(), Some(errno));
            assert_eq!(plain, 0, "errno {errno}");
        }
    }
}
