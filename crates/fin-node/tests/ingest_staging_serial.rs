//! The remote-ingest staging file under process-wide state (`src/ingest/staging.rs`, review of
//! plan 2026-11-28-remote-ingest Task 2, item 6): the umask and the one-shot create hook, so this
//! binary holds one test and nothing runs beside it.

// Tests build and inspect temporary staging trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]
#![allow(dead_code)]
#![cfg(unix)]

#[path = "../src/ingest/staging.rs"]
mod staging;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use staging::Sessions;

#[test]
fn modes_hold_under_any_umask_and_a_half_made_session_goes() {
    let tmp = tempfile::tempdir().unwrap();
    let mode = |p: &std::path::Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let s = Sessions::default();
    // SAFETY: umask has no preconditions; this binary runs this one test alone.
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
