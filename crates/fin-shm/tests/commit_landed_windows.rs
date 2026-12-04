//! A landed commit on Windows (#942 review rounds 5-6): NTFS tunnelling gives a file moved or
//! copied into a name that was removed from the same folder within about 15 s the removed file's
//! creation time. `commit_output_landed` answers the birth time the file has once it landed, read
//! from the handle moved or written after the move, never the source's own from before it.
//!
//! **Needs a Windows run** on NTFS with tunnelling on (the default): built and linted for
//! `x86_64-pc-windows-msvc` here, never run. On a Windows host:
//! `cargo test -p fin-shm --test commit_landed_windows -- --nocapture`.

#![cfg(windows)]

use std::io::Write;
use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use fin_shm::{CommitOptions, birth_of, commit_output_landed, identity_of};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

const CAP: u64 = 1 << 20;

/// A creation time far from now: the one tunnelling hands on.
const OLD_S: u64 = 1_000_000_000;

fn dir_id(dir: &Path) -> (u64, u64) {
    let f = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)
        .unwrap();
    identity_of(&f).unwrap()
}

fn birth_at(path: &Path) -> Option<u128> {
    birth_of(&std::fs::File::open(path).unwrap())
}

/// A file at `path` created, given the old creation time, then deleted: its name now tunnels.
fn tunnel(path: &Path) {
    let f = std::fs::File::create(path).unwrap();
    f.set_times(std::fs::FileTimes::new().set_created(UNIX_EPOCH + Duration::from_secs(OLD_S)))
        .unwrap();
    drop(f);
    assert_eq!(
        birth_at(path),
        Some(u128::from(OLD_S) * 1_000_000_000),
        "set_created took"
    );
    std::fs::remove_file(path).unwrap();
}

fn output(out: &Path, name: &str) -> PathBuf {
    let p = out.join(name);
    fin_shm::create_output(&p)
        .unwrap()
        .write_all(b"WEBVTT\n")
        .unwrap();
    p
}

#[test]
fn a_landed_commit_answers_the_tunnelled_birth_of_the_file_now_at_the_destination() {
    let t = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(t.path()).unwrap();
    let (out, root) = (base.join("out"), base.join("project"));
    std::fs::create_dir_all(&out).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let old = Some(u128::from(OLD_S) * 1_000_000_000);
    for copy in [false, true] {
        let from = output(&out, &format!("from-{copy}.vtt"));
        let own = birth_at(&from);
        assert_ne!(own, old, "copy: {copy}");
        let to = root.join(format!("subs-{copy}.vtt"));
        tunnel(&to);
        let opts = CommitOptions {
            copy,
            replace: false,
            public_mode: false,
            cancel: None,
            confine: Some(&root),
            confine_id: Some(dir_id(&root)),
        };
        let landed = commit_output_landed(&from, &to, CAP, &opts, copy, None, None).unwrap();
        let now = birth_at(&to);
        // The answer is the landed file's birth, whatever tunnelling made it.
        assert_eq!(landed.birth, now, "copy: {copy}");
        // And tunnelling did make it the removed file's: the case the answer exists for.
        assert_eq!(
            now, old,
            "copy: {copy}: no tunnelling here (NTFS with it on is needed)"
        );
    }
}
