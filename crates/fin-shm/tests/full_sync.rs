//! The durable file sync on Apple platforms: `F_FULLFSYNC`, and a plain `fsync` where the
//! volume refuses it (macOS smbfs answers `ENOTSUP`, which once failed every `fin render --out`
//! to an SMB share after the whole encode). The refusal is injected with the `test-hooks`
//! `fail_full_sync`; any other error still fails the write.
#![cfg(target_vendor = "apple")]

use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_shm::{commit_output, commit_output_copy, hooks, write_input, write_input_from};

const CAP: u64 = 1 << 20;

fn tmp() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    for d in ["out", "dest", "in"] {
        std::fs::create_dir(root.join(d)).unwrap();
    }
    (t, root)
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Runs `f` with this thread's `F_FULLFSYNC` failing with `errno`.
fn full_sync_failing<R>(errno: i32, f: impl FnOnce() -> R) -> R {
    hooks::fail_full_sync(errno);
    let r = f();
    hooks::fail_full_sync(0);
    r
}

/// Every write this crate syncs: the copy into a destination, the rename path's sync of the
/// output, a job input, a streamed job input. Each one's result.
fn every_sync(root: &Path) -> Vec<(&'static str, Result<(), CoreError>)> {
    let out = root.join("out");
    std::fs::write(out.join("copied"), b"pixels").unwrap();
    std::fs::write(out.join("renamed"), b"pixels").unwrap();
    vec![
        (
            "copy",
            commit_output_copy(&out.join("copied"), &root.join("dest").join("copied"), CAP),
        ),
        (
            "rename",
            commit_output(
                &out.join("renamed"),
                &root.join("dest").join("renamed"),
                CAP,
            ),
        ),
        ("input", write_input(&root.join("in"), "a.json", b"{}")),
        (
            "streamed input",
            write_input_from(&root.join("in"), "b.bin", 3, &mut &b"abc"[..]),
        ),
    ]
}

#[test]
fn a_refused_full_sync_falls_back_to_a_plain_fsync() {
    for errno in [libc::ENOTSUP, libc::ENOTTY, libc::EINVAL] {
        let (_t, root) = tmp();
        let before = hooks::plain_syncs();
        let results = full_sync_failing(errno, || every_sync(&root));
        for (what, r) in &results {
            assert!(r.is_ok(), "errno {errno}, {what}: {r:?}");
        }
        assert_eq!(
            hooks::plain_syncs() - before,
            results.len() as u64,
            "errno {errno}: one plain fsync per write"
        );
        assert_eq!(names(&root.join("dest")), ["copied", "renamed"]);
        assert_eq!(std::fs::read(root.join("dest/copied")).unwrap(), b"pixels");
        assert_eq!(names(&root.join("in")), ["a.json", "b.bin"]);
    }
}

#[test]
fn a_full_sync_that_works_needs_no_fallback() {
    let (_t, root) = tmp();
    let before = hooks::plain_syncs();
    for (what, r) in every_sync(&root) {
        assert!(r.is_ok(), "{what}: {r:?}");
    }
    assert_eq!(hooks::plain_syncs(), before);
}

#[test]
fn any_other_full_sync_error_still_fails_the_write() {
    for errno in [libc::EIO, libc::EBADF, libc::EPERM] {
        let (_t, root) = tmp();
        let before = hooks::plain_syncs();
        let results = full_sync_failing(errno, || every_sync(&root));
        for (what, r) in &results {
            let e = r.as_ref().expect_err(what);
            assert_eq!(e.code, "SHM_REFUSED", "{what}: {e:?}");
            assert_eq!(e.details["reason"], "io", "{what}: {e:?}");
        }
        // The copy keeps the OS error (the defect's `cause: 45`).
        let copy = results[0].1.as_ref().unwrap_err();
        assert_eq!(copy.details["cause"], errno.to_string(), "{copy:?}");
        assert_eq!(hooks::plain_syncs(), before, "errno {errno}: no fallback");
        // Nothing unsynced arrives: no destination, no copy's temporary, no input. (`write_input`
        // leaves its `.tmp`, which its next attempt unlinks first.)
        assert!(names(&root.join("dest")).is_empty(), "errno {errno}");
        assert_eq!(names(&root.join("in")), ["a.json.tmp"], "errno {errno}");
    }
}
