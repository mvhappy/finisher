//! Durable, atomic file writes: a temp file in the same directory, `fsync`, rename, then
//! `fsync` of the directory (Unix). `tough`'s own datastore writes are neither (8A Task 1,
//! gap 1), so nothing trusted is written through it.

use std::cell::Cell;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Set by [`without_sync`] on this thread only: writes stay atomic, but nothing is synced.
    static NO_SYNC: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` with this thread's registry writes not synced (#556): for test fixtures that build
/// and publish a registry to test against, which need no crash safety and whose syncs
/// (`F_FULLFSYNC` on macOS) were most of their cost, and slower still on a loaded disk. Other
/// threads, a server under test among them, keep syncing.
#[cfg(feature = "test-hooks")]
pub fn without_sync<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            NO_SYNC.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(NO_SYNC.with(|c| c.replace(true)));
    f()
}

/// [`fin_shm::sync_file`] (`F_FULLFSYNC` on Apple, with a plain `fsync` where the volume
/// refuses it), unless [`without_sync`] is running on this thread.
pub(crate) fn sync_file(f: &fs::File) -> std::io::Result<()> {
    if NO_SYNC.with(Cell::get) {
        return Ok(());
    }
    fin_shm::sync_file(f)
}

/// A name for a temp file or directory next to `path`, unique within this process.
pub(crate) fn temp_sibling(path: &Path) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{name}.tmp-{}-{n}", std::process::id()))
}

/// Writes `bytes` to `path` atomically and durably.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_with(path, bytes, |tmp| {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(tmp)
    })
}

/// [`write`] for secrets: the temp file is created owner-only ([`crate::private`]: mode 0600
/// on Unix, a protected owner-only DACL on Windows), so the bytes are never readable by
/// others, not even before the rename, and the file keeps that once renamed.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_with(path, bytes, crate::private::create_new)
}

fn write_with(
    path: &Path,
    bytes: &[u8],
    create: impl FnOnce(&Path) -> std::io::Result<fs::File>,
) -> std::io::Result<()> {
    let tmp = temp_sibling(path);
    let r = (|| {
        let mut f = create(&tmp)?;
        f.write_all(bytes)?;
        sync_file(&f)?;
        drop(f);
        fs::rename(&tmp, path)?;
        sync_dir(path.parent().unwrap_or(Path::new(".")))
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}

/// `fsync` of a directory, so a rename inside it survives a crash (a no-op on Windows,
/// where renames are durable once `MoveFileEx` returns and directories cannot be opened).
pub(crate) fn sync_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        sync_file(&fs::File::open(dir)?)?;
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn private_files_are_owner_only_from_creation() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("k.pem");
        super::write_private(&p, b"secret").unwrap();
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // Replacing a key keeps it owner-only too.
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        super::write_private(&p, b"other").unwrap();
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read(&p).unwrap(), b"other");
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_SHARE_READ: u32 = 1;

    fn listing(dir: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// A reader that opened the file the way `std` does (sharing delete) does not stop the
    /// replace: it keeps reading the old bytes, a new open reads the new ones.
    #[test]
    fn replaces_a_file_open_for_reading() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("current");
        super::write(&p, b"1").unwrap();
        let mut held = std::fs::File::open(&p).unwrap();
        super::write(&p, b"2").unwrap();
        super::write_private(&p, b"3").unwrap();
        let mut old = String::new();
        held.read_to_string(&mut old).unwrap();
        assert_eq!(old, "1");
        assert_eq!(std::fs::read(&p).unwrap(), b"3");
        drop(held);
        assert_eq!(listing(tmp.path()), ["current"]);
    }

    /// A program that opened the file without sharing delete makes the rename fail: the write
    /// is refused, the old bytes stay and no temp file is left.
    #[test]
    fn a_file_held_without_share_delete_is_left_intact() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("current");
        super::write(&p, b"1").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&p)
            .unwrap();
        let e = super::write(&p, b"2").unwrap_err();
        assert!(
            matches!(e.raw_os_error(), Some(5 | 32)),
            "access denied or sharing violation, got {e:?}"
        );
        drop(held);
        assert_eq!(std::fs::read(&p).unwrap(), b"1");
        assert_eq!(listing(tmp.path()), ["current"]);
        super::write(&p, b"2").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"2");
    }
}

#[cfg(all(test, feature = "test-hooks"))]
mod no_sync_tests {
    use super::{NO_SYNC, without_sync};

    fn off() -> bool {
        NO_SYNC.with(std::cell::Cell::get)
    }

    #[test]
    fn without_sync_is_this_threads_and_restored() {
        assert!(!off());
        without_sync(|| {
            assert!(off());
            // Another thread keeps syncing.
            assert!(!std::thread::spawn(off).join().unwrap());
            without_sync(|| assert!(off()));
            assert!(off(), "a nested call restores what it found");
        });
        assert!(!off());
        let _ = std::panic::catch_unwind(|| without_sync(|| panic!("restored on unwind")));
        assert!(!off());
    }
}

/// macOS smbfs refuses `F_FULLFSYNC` (`ENOTSUP`), so a registry folder or plugin store on an
/// SMB share needs the plain `fsync` fallback; any other sync error still fails the write.
#[cfg(all(test, target_vendor = "apple"))]
mod full_sync_tests {
    use fin_shm::hooks;

    fn written_with(errno: i32) -> (std::io::Result<()>, u64, Vec<std::ffi::OsString>) {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("root.json");
        let before = hooks::plain_syncs();
        hooks::fail_full_sync(errno);
        let r = super::write(&p, b"{}");
        hooks::fail_full_sync(0);
        let names = std::fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        (r, hooks::plain_syncs() - before, names)
    }

    #[test]
    fn a_refused_full_sync_falls_back_to_a_plain_fsync() {
        let (r, plain, names) = written_with(libc::ENOTSUP);
        assert!(r.is_ok(), "{r:?}");
        // The file, then its directory.
        assert_eq!(plain, 2);
        assert_eq!(names, ["root.json"]);
    }

    #[test]
    fn any_other_sync_error_fails_the_write() {
        let (r, plain, names) = written_with(libc::EIO);
        assert_eq!(r.unwrap_err().raw_os_error(), Some(libc::EIO));
        assert_eq!(plain, 0);
        assert!(names.is_empty(), "{names:?}");
    }
}
