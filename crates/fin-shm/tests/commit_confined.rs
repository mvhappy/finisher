//! A confined commit (plan 6E Task 14 review, an agent's export): `CommitOptions::confine` names
//! the project's root; the destination's folder is reached from that root's handle one component
//! at a time, never following a link (each folder opened `O_NOFOLLOW | O_DIRECTORY`, a missing
//! one made with `mkdirat`), and the final no-replace rename or the copy happens relative to the
//! folder handle walked. A folder swapped for a link (live or dangling) after the export's checks
//! is refused `escapes` and nothing lands outside the root, on the rename and the copy path. An
//! unconfined commit keeps following links (a person's export, Decision 17).

#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_shm::{CommitCancel, CommitOptions, commit_output_with};

const CAP: u64 = 64 << 20;

struct Tree {
    _t: tempfile::TempDir,
    /// The job's `out/`.
    out: PathBuf,
    /// The project's root (the confinement).
    root: PathBuf,
    /// A folder outside the root.
    outside: PathBuf,
}

fn tree() -> Tree {
    let t = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(t.path()).unwrap();
    for d in ["out", "project", "outside"] {
        std::fs::create_dir(base.join(d)).unwrap();
    }
    Tree {
        out: base.join("out"),
        root: base.join("project"),
        outside: base.join("outside"),
        _t: t,
    }
}

fn output(t: &Tree, bytes: &[u8]) -> PathBuf {
    let p = t.out.join("export.mp4");
    let mut f = fin_shm::create_output(&p).unwrap();
    f.write_all(bytes).unwrap();
    p
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn commit(from: &Path, to: &Path, root: Option<&Path>, copy: bool) -> Result<(), CoreError> {
    let cancel = CommitCancel::new();
    let opts = CommitOptions {
        copy,
        replace: false,
        public_mode: true,
        cancel: Some(&cancel),
        confine: root,
    };
    commit_output_with(from, to, CAP, &opts)
}

fn reason(e: &CoreError) -> &str {
    assert_eq!(e.code, "SHM_REFUSED", "{e:?}");
    e.details["reason"].as_str().unwrap()
}

#[test]
fn confined_commit_walks_and_makes_folders_inside_the_root() {
    for copy in [false, true] {
        let t = tree();
        let from = output(&t, b"frames");
        let to = t
            .root
            .join("workspace")
            .join("shared")
            .join("exports")
            .join("a.mp4");
        commit(&from, &to, Some(&t.root), copy).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"frames", "copy {copy}");
        assert!(!from.exists(), "copy {copy}");
        assert_eq!(
            names(to.parent().unwrap()),
            ["a.mp4"],
            "no temporary left (copy {copy})"
        );
    }
}

#[test]
fn confined_commit_refuses_a_folder_swapped_for_a_link() {
    for copy in [false, true] {
        let t = tree();
        let from = output(&t, b"frames");
        // `cuts` was a real folder when the export was checked; now it is a link out.
        std::fs::create_dir(t.root.join("cuts")).unwrap();
        std::fs::remove_dir(t.root.join("cuts")).unwrap();
        std::os::unix::fs::symlink(&t.outside, t.root.join("cuts")).unwrap();
        let e = commit(
            &from,
            &t.root.join("cuts").join("escape.mp4"),
            Some(&t.root),
            copy,
        )
        .unwrap_err();
        assert_eq!(reason(&e), "escapes", "copy {copy}");
        assert!(
            names(&t.outside).is_empty(),
            "nothing outside (copy {copy})"
        );
        assert!(from.exists(), "the job's output is kept (copy {copy})");
        // Deeper too: a link below a real folder.
        std::fs::create_dir(t.root.join("deep")).unwrap();
        std::os::unix::fs::symlink(&t.outside, t.root.join("deep").join("in")).unwrap();
        let e = commit(
            &from,
            &t.root.join("deep").join("in").join("x").join("e.mp4"),
            Some(&t.root),
            copy,
        )
        .unwrap_err();
        assert_eq!(reason(&e), "escapes", "deep, copy {copy}");
        assert!(
            names(&t.outside).is_empty(),
            "nothing made outside (copy {copy})"
        );
    }
}

#[test]
fn confined_commit_refuses_a_dangling_link_and_a_path_outside_the_root() {
    let t = tree();
    let from = output(&t, b"frames");
    let missing = t.outside.join("missing");
    std::os::unix::fs::symlink(&missing, t.root.join("cuts")).unwrap();
    let e = commit(
        &from,
        &t.root.join("cuts").join("e.mp4"),
        Some(&t.root),
        false,
    )
    .unwrap_err();
    assert_eq!(reason(&e), "escapes");
    assert!(!missing.exists(), "the link's target is never made");
    let e = commit(&from, &t.outside.join("e.mp4"), Some(&t.root), false).unwrap_err();
    assert_eq!(reason(&e), "escapes");
    assert!(names(&t.outside).is_empty());
    // A link at the destination's own name is never replaced or followed either.
    std::os::unix::fs::symlink(t.outside.join("target.mp4"), t.root.join("named.mp4")).unwrap();
    let e = commit(&from, &t.root.join("named.mp4"), Some(&t.root), true).unwrap_err();
    assert_eq!(reason(&e), "exists");
    assert!(names(&t.outside).is_empty());
}

#[test]
fn unconfined_commit_still_follows_links() {
    // A person's export (Decision 17): the folder is resolved through links, as today.
    let t = tree();
    let from = output(&t, b"frames");
    std::os::unix::fs::symlink(&t.outside, t.root.join("cuts")).unwrap();
    commit(&from, &t.root.join("cuts").join("ok.mp4"), None, false).unwrap();
    assert_eq!(names(&t.outside), ["ok.mp4"]);
}
