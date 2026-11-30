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
use std::path::Path;

use staging::{Sessions, Stage};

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
/// the open fails, leaving the link's target alone (Linux; elsewhere such a umask fails closed).
#[cfg(any(target_os = "linux", target_os = "android"))]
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
    staging::at_stage_for_test(Stage::Chmod, move || {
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

/// Runs `f` under `mask`, the old umask restored after.
fn with_umask<T>(mask: libc::mode_t, f: impl FnOnce() -> T) -> T {
    // SAFETY: umask has no preconditions; `SERIAL` keeps the other tests out.
    let old = unsafe { libc::umask(mask) };
    let out = f();
    // SAFETY: as above.
    unsafe { libc::umask(old) };
    out
}

fn entries(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// `root/s1` renamed to `root/away` and a folder of ours put at the name.
fn rename_away(root: &Path) -> impl FnOnce() + Send + 'static {
    let root = root.to_path_buf();
    move || {
        fs::rename(root.join("s1"), root.join("away")).unwrap();
        fs::create_dir(root.join("s1")).unwrap();
        fs::set_permissions(root.join("s1"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(root.join("s1").join("keep"), b"theirs").unwrap();
    }
}

/// Re-review 3, item 2: the folder pinned for the umask fallback, renamed away and replaced
/// before its chmod, is refused: no `data` lands in it, the replacement is left alone.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn umask_fallback_refuses_a_folder_renamed_away() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    staging::at_stage_for_test(Stage::Chmod, rename_away(tmp.path()));
    let made = with_umask(0o777, || Sessions::default().open(tmp.path(), "s1", 10));
    assert_eq!(made.unwrap_err().code, "SERVER_DATA_UNSAFE");
    assert!(entries(&tmp.path().join("away")).is_empty());
    assert_eq!(entries(&tmp.path().join("s1")), ["keep"]);
}

/// Re-review 3, item 2: a session folder renamed away and replaced before its `data` is made is
/// refused, and the `data` made in it through our handle goes again.
#[test]
fn create_refuses_a_folder_renamed_away_before_its_data() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    staging::at_stage_for_test(Stage::Data, rename_away(tmp.path()));
    let made = with_umask(0o022, || Sessions::default().open(tmp.path(), "s1", 10));
    assert_eq!(made.unwrap_err().code, "SERVER_DATA_UNSAFE");
    assert!(entries(&tmp.path().join("away")).is_empty());
    assert_eq!(entries(&tmp.path().join("s1")), ["keep"]);
}

/// Re-review 3, item 3: off Linux (no `O_PATH`) a umask that strips the owner's bits fails
/// closed, nothing chmodded by name and nothing left behind.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
#[test]
fn owner_stripping_umask_fails_closed_off_linux() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let e = with_umask(0o777, || Sessions::default().open(tmp.path(), "s1", 10)).unwrap_err();
    assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
    assert_eq!(e.details["problems"], serde_json::json!(["umask"]));
    assert!(entries(tmp.path()).is_empty());
}

/// Re-review 3, item 4: a `data` swapped after the discard checked it is not deleted: the
/// discard is refused and the other file stays.
#[test]
fn discard_leaves_a_data_swapped_after_its_check() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    Sessions::default().open(tmp.path(), "s1", 10).unwrap();
    let folder = tmp.path().join("s1");
    let at = folder.clone();
    staging::at_stage_for_test(Stage::RemoveData, move || {
        fs::remove_file(at.join("data")).unwrap();
        fs::write(at.join("data"), b"theirs").unwrap();
    });
    let e = Sessions::default().discard(tmp.path(), "s1").unwrap_err();
    assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
    let kept = entries(&folder);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(fs::read(folder.join(&kept[0])).unwrap(), b"theirs");
}

/// Re-review 3, item 4: a session folder swapped after the discard checked it is not deleted:
/// the discard is refused and the other folder keeps what it holds.
#[test]
fn discard_leaves_a_folder_swapped_after_its_check() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    Sessions::default().open(tmp.path(), "s1", 10).unwrap();
    staging::at_stage_for_test(Stage::RemoveFolder, rename_away(tmp.path()));
    let e = Sessions::default().discard(tmp.path(), "s1").unwrap_err();
    assert_eq!(e.code, "SERVER_DATA_UNSAFE", "{e:?}");
    let keep: Vec<_> = entries(tmp.path())
        .into_iter()
        .filter(|n| tmp.path().join(n).join("keep").is_file())
        .collect();
    assert_eq!(keep.len(), 1, "{:?}", entries(tmp.path()));
}
