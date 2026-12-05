//! A landed commit on Windows (#942 review rounds 5-7): NTFS tunnelling gives a file moved or
//! copied into a name that was removed from the same folder within about 15 s the removed file's
//! creation time. A commit sets the moved file's own creation time back after its rename (a crash
//! before the caller records the move leaves the file provably its stage's), and answers the
//! birth time the file has once it landed, read from the handle after the move.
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
fn a_landed_commit_keeps_its_own_birth_where_the_name_tunnels() {
    let t = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(t.path()).unwrap();
    let (out, root) = (base.join("out"), base.join("project"));
    std::fs::create_dir_all(&out).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let old = Some(u128::from(OLD_S) * 1_000_000_000);
    // The control: a plain rename into a tunnelling name takes the removed file's creation time,
    // so the volume tunnels and the checks below are not vacuous.
    let control = root.join("control.vtt");
    tunnel(&control);
    let plain = output(&out, "plain.vtt");
    std::fs::rename(&plain, &control).unwrap();
    assert_eq!(
        birth_at(&control),
        old,
        "no tunnelling here (NTFS with it on is needed)"
    );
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
        // The answer is the landed file's birth, read after the move.
        assert_eq!(landed.birth, now, "copy: {copy}");
        // Its own: never the tunnelled one; a rename keeps the source's (a copy, its temporary's).
        assert_ne!(now, old, "copy: {copy}");
        if !copy {
            assert_eq!(now, own, "the rename keeps the stage's birth");
        }
    }
}
