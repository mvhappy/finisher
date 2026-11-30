//! The remote-ingest staging file under process-wide state (`src/ingest/staging.rs`, review of
//! plan 2026-11-28-remote-ingest Task 2, item 6, and its re-review, item 2): the umask and the
//! one-shot create hooks, so the tests here take `SERIAL` and nothing runs beside them.

// Tests build and inspect temporary staging trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]
#![allow(dead_code)]
#![cfg(unix)]

#[path = "../src/ingest/staging.rs"]
mod staging;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use staging::Sessions;

/// The umask and the hooks are process-wide: one test at a time.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn modes_hold_under_any_umask_and_a_half_made_session_goes() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let mode = |p: &std::path::Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let s = Sessions::default();
    // SAFETY: umask has no preconditions; `SERIAL` keeps the other tests out.
    let old = unsafe { libc::umask(0o777) };
    let made = s.open(tmp.path(), "s1", 10);
    // A create that fails after its folder was made leaves nothing behind.
    staging::fail_next_data_create_for_test();
    let failed = s.open(tmp.path(), "s2", 10);
    // SAFETY: as above.
    unsafe { libc::umask(old) };
    made.unwrap();
    assert_eq!(mode(&tmp.path().join("s1")), 0o700);
    assert_eq!(mode(&tmp.path().join("s1").join("data")), 0o600);
    assert_eq!(failed.unwrap_err().code, "IO_ERROR");
    assert!(fs::symlink_metadata(tmp.path().join("s2")).is_err());
    s.open(tmp.path(), "s2", 10).unwrap();
}

/// A session folder the umask left unopenable is given its mode through a handle pinned to it:
/// swapped for a link to another folder before the chmod, the other folder keeps its mode and
/// the open fails, leaving the link's target alone.
#[test]
fn umask_fallback_never_chmods_through_a_swapped_link() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let victim = tmp.path().join("victim");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&victim).unwrap();
    fs::set_permissions(&victim, fs::Permissions::from_mode(0o755)).unwrap();
    let (at, to) = (root.join("s1"), victim.clone());
    staging::before_folder_chmod_for_test(move || {
        fs::remove_dir(&at).unwrap();
        std::os::unix::fs::symlink(&to, &at).unwrap();
    });
    let s = Sessions::default();
    // SAFETY: umask has no preconditions; `SERIAL` keeps the other tests out.
    let old = unsafe { libc::umask(0o777) };
    let made = s.open(&root, "s1", 10);
    // SAFETY: as above.
    unsafe { libc::umask(old) };
    let mode = fs::metadata(&victim).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755, "the link's target was chmodded");
    assert!(made.is_err(), "a swapped session folder was used");
    assert!(fs::read_dir(&victim).unwrap().next().is_none());
}
