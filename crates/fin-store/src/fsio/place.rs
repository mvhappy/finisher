//! [`place_once`]: a finished file the host wrote moved into the project folder write-once
//! (6D Task 17: a matte job's `assets/matte-<txId>.mp4`), with [`super::write_once`]'s
//! no-replace chain, so it works where hard links do not (SMB, exFAT, sync folders).

use std::io::{self, ErrorKind};
use std::path::Path;

/// Moves the host's own finished file `from` to `to` without ever replacing it: the no-replace
/// rename chain of [`super::write_once`] (a hard link, else the kernel's no-replace rename,
/// else check then rename), then `to`'s directory is fsynced. `from` must already be synced
/// and lie on `to`'s volume.
///
/// `Ok(true)` once placed (`from` is gone); `Ok(false)` when `to` exists (both left as they
/// were). An error from the directory fsync is returned although the file is in place.
pub fn place_once(from: &Path, to: &Path) -> io::Result<bool> {
    match super::rename_noreplace(from, to) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(e),
    }
    super::sync_dir(to.parent().unwrap_or(Path::new(".")))?;
    Ok(true)
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static REFUSE_LINKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Test hook: the next `n` hard links on this thread are refused as a filesystem without
/// them refuses (`EPERM`), so [`place_once`] takes its fallbacks.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn refuse_next_links_for_test(n: u32) {
    REFUSE_LINKS.with(|c| c.set(n));
}

/// `fs::hard_link`, unless the [`refuse_next_links_for_test`] hook is armed.
#[cfg(unix)]
pub(super) fn hard_link(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    if REFUSE_LINKS.with(|c| c.replace(c.get().saturating_sub(1))) > 0 {
        return Err(io::Error::from_raw_os_error(libc::EPERM));
    }
    std::fs::hard_link(from, to)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn place_once_never_replaces() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b, c) = (
            tmp.path().join("a"),
            tmp.path().join("b"),
            tmp.path().join("c"),
        );
        fs::write(&a, b"a").unwrap();
        fs::write(&b, b"b").unwrap();
        assert!(!place_once(&a, &b).unwrap());
        assert_eq!(
            (fs::read(&a).unwrap(), fs::read(&b).unwrap()),
            (b"a".to_vec(), b"b".to_vec())
        );
        assert!(place_once(&a, &c).unwrap());
        assert_eq!(fs::read(&c).unwrap(), b"a");
        assert!(!a.exists());
    }

    /// Where hard links are refused (SMB, exFAT): the no-replace rename, never a replacement.
    #[test]
    fn place_once_without_hard_links() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b, c) = (
            tmp.path().join("a"),
            tmp.path().join("b"),
            tmp.path().join("c"),
        );
        fs::write(&a, b"a").unwrap();
        fs::write(&b, b"b").unwrap();
        refuse_next_links_for_test(1);
        assert!(!place_once(&a, &b).unwrap());
        assert_eq!(
            REFUSE_LINKS.with(std::cell::Cell::get),
            0,
            "the link was tried first"
        );
        assert_eq!(
            (fs::read(&a).unwrap(), fs::read(&b).unwrap()),
            (b"a".to_vec(), b"b".to_vec())
        );
        refuse_next_links_for_test(1);
        assert!(place_once(&a, &c).unwrap());
        assert_eq!(fs::read(&c).unwrap(), b"a");
        assert!(!a.exists());
        let meta = fs::metadata(&c).unwrap();
        assert_eq!(
            std::os::unix::fs::MetadataExt::nlink(&meta),
            1,
            "moved, not linked"
        );
    }
}
