//! The remote-ingest staging file under process-wide state (`src/ingest/staging.rs`): the umask
//! (Unix) and the one-shot create hooks, so the tests here take `SERIAL` and nothing runs beside
//! them. Only the umask tests are Unix-only; the rest run on Windows too.

// Tests build and inspect temporary staging trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]
#![allow(dead_code)]

#[path = "../src/ingest/staging.rs"]
mod staging;

use std::fs;
use std::path::{Path, PathBuf};

use staging::Sessions;

/// A staging root: an owner-only folder (fin-registry's private folder, owner-only from creation
/// on every OS) in a fresh temp folder, whatever the temp folder's own permissions.
struct Root(#[allow(dead_code)] tempfile::TempDir, PathBuf);

impl Root {
    fn path(&self) -> &Path {
        &self.1
    }
}

fn root() -> Root {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("root");
    fin_registry::private::create_dir(&dir).unwrap();
    Root(tmp, dir)
}

/// The umask and the hooks are process-wide: one test at a time.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A create that fails after its folder was made leaves nothing behind, and the id can be
/// opened again.
#[test]
fn a_half_made_session_goes() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tmp = root();
    let s = Sessions::default();
    staging::fail_next_data_create_for_test();
    assert_eq!(s.open(tmp.path(), "s2", 10).unwrap_err().code, "IO_ERROR");
    assert!(fs::symlink_metadata(tmp.path().join("s2")).is_err());
    s.open(tmp.path(), "s2", 10).unwrap();
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    use super::staging;
    use super::{SERIAL, Sessions};

    /// Runs `f` under `mask`, the old umask restored after.
    fn with_umask<T>(mask: libc::mode_t, f: impl FnOnce() -> T) -> T {
        // SAFETY: umask has no preconditions; `SERIAL` keeps the other tests out.
        let old = unsafe { libc::umask(mask) };
        let out = f();
        // SAFETY: as above.
        unsafe { libc::umask(old) };
        out
    }

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    /// The modes are set on the handles whatever the umask (Linux: through the `O_PATH`
    /// fallback when the umask leaves the folder unreadable).
    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn modes_hold_under_any_umask() {
        let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let tmp = super::root();
        let s = Sessions::default();
        with_umask(0o777, || s.open(tmp.path(), "s1", 10)).unwrap();
        with_umask(0o077, || s.open(tmp.path(), "s2", 10)).unwrap();
        for id in ["s1", "s2"] {
            assert_eq!(mode(&tmp.path().join(id)), 0o700);
            assert_eq!(mode(&tmp.path().join(id).join("data")), 0o600);
        }
    }

    /// A session folder the umask left unopenable is given its mode through a handle pinned to
    /// it: swapped for a link to another folder before the chmod, the other folder keeps its
    /// mode and the open fails, leaving the link's target alone (a pre-planted link is in the
    /// threat model; Linux only, as elsewhere such a umask fails closed).
    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn umask_fallback_never_chmods_through_a_swapped_link() {
        let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let tmp = super::root();
        let root = tmp.path().join("root");
        let victim = tmp.path().join("victim");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        fs::create_dir(&victim).unwrap();
        fs::set_permissions(&victim, fs::Permissions::from_mode(0o755)).unwrap();
        let (at, to) = (root.join("s1"), victim.clone());
        staging::before_folder_chmod_for_test(move || {
            fs::remove_dir(&at).unwrap();
            std::os::unix::fs::symlink(&to, &at).unwrap();
        });
        let made = with_umask(0o777, || Sessions::default().open(&root, "s1", 10));
        assert_eq!(mode(&victim), 0o755, "the link's target was chmodded");
        assert!(made.is_err(), "a swapped session folder was used");
        assert!(fs::read_dir(&victim).unwrap().next().is_none());
    }

    /// Off Linux (no `O_PATH`) a umask that strips the owner's bits fails closed, nothing
    /// chmodded by name and nothing left behind.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    #[test]
    fn owner_stripping_umask_fails_closed_off_linux() {
        let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let tmp = super::root();
        let e = with_umask(0o777, || Sessions::default().open(tmp.path(), "s1", 10)).unwrap_err();
        assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
        assert_eq!(e.details["problems"], serde_json::json!(["umask"]));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
}
