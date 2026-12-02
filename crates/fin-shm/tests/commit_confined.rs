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
        confine_id: None,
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

/// A walk refused after it made folders (here a `..` below two new ones) removes them again, so
/// "nothing was written" holds, and reports no failed cleanup.
#[test]
fn a_refused_walk_removes_the_folders_it_made() {
    let t = tree();
    let from = output(&t, b"frames");
    let to = t.root.join("new").join("sub").join("..").join("e.mp4");
    let e = commit(&from, &to, Some(&t.root), false).unwrap_err();
    assert_eq!(reason(&e), "escapes", "{e:?}");
    assert!(e.details.get("cleanup").is_none(), "{e:?}");
    assert!(names(&t.root).is_empty(), "{:?}", names(&t.root));
    assert!(from.exists());
}

/// A commit refused after its walk (here cancelled before its copy) removes the folders the walk
/// made too, and leaves a folder that was already there.
#[test]
fn a_commit_refused_after_its_walk_removes_the_folders_it_made() {
    let t = tree();
    let from = output(&t, b"frames");
    std::fs::create_dir(t.root.join("cuts")).unwrap();
    let cancel = CommitCancel::new();
    cancel.cancel();
    let opts = CommitOptions {
        copy: true,
        replace: false,
        public_mode: true,
        cancel: Some(&cancel),
        confine: Some(&t.root),
        confine_id: None,
    };
    let to = t.root.join("cuts").join("new").join("sub").join("e.mp4");
    let e = commit_output_with(&from, &to, CAP, &opts).unwrap_err();
    assert_eq!(reason(&e), "cancelled", "{e:?}");
    assert!(e.details.get("cleanup").is_none(), "{e:?}");
    assert_eq!(names(&t.root), ["cuts"]);
    assert!(names(&t.root.join("cuts")).is_empty());
    assert!(from.exists());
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

#[test]
fn a_swap_after_the_walk_still_lands_in_the_folder_walked() {
    // The walk has opened `cuts`; it is then renamed and a link out put in its place (the test
    // hook between the walk and the move). The move is relative to the folder handle walked, so
    // the file lands in that folder (now `cuts2`), never outside.
    for copy in [false, true] {
        let t = tree();
        let from = output(&t, b"frames");
        std::fs::create_dir(t.root.join("cuts")).unwrap();
        let (root, outside) = (t.root.clone(), t.outside.clone());
        fin_shm::hooks::after_confined_walk(move || {
            std::fs::rename(root.join("cuts"), root.join("cuts2")).unwrap();
            std::os::unix::fs::symlink(&outside, root.join("cuts")).unwrap();
        });
        commit(
            &from,
            &t.root.join("cuts").join("e.mp4"),
            Some(&t.root),
            copy,
        )
        .unwrap();
        assert!(
            names(&t.outside).is_empty(),
            "nothing outside (copy {copy})"
        );
        assert_eq!(
            std::fs::read(t.root.join("cuts2").join("e.mp4")).unwrap(),
            b"frames",
            "copy {copy}"
        );
    }
}

#[test]
fn the_root_must_be_the_folder_checked_and_no_link() {
    use std::os::unix::fs::MetadataExt;
    let t = tree();
    let from = output(&t, b"frames");
    let meta = std::fs::metadata(&t.root).unwrap();
    let run = |root: &Path, id: Option<(u64, u64)>| {
        let opts = CommitOptions {
            copy: false,
            replace: false,
            public_mode: true,
            cancel: None,
            confine: Some(root),
            confine_id: id,
        };
        commit_output_with(&from, &root.join("a.mp4"), CAP, &opts)
    };
    // Another folder's identity: the root was swapped since the checks.
    let other = std::fs::metadata(&t.outside).unwrap();
    assert_eq!(
        reason(&run(&t.root, Some((other.dev(), other.ino()))).unwrap_err()),
        "escapes"
    );
    // The root itself a link: refused, whatever it points at.
    let alias = t.out.parent().unwrap().join("alias");
    std::os::unix::fs::symlink(&t.root, &alias).unwrap();
    assert_eq!(reason(&run(&alias, None).unwrap_err()), "escapes");
    assert!(from.exists() && names(&t.root).is_empty());
    // The folder checked: committed.
    run(&t.root, Some((meta.dev(), meta.ino()))).unwrap();
    assert_eq!(names(&t.root), ["a.mp4"]);
}

#[test]
fn a_root_that_is_a_file_is_not_a_folder() {
    let t = tree();
    let from = output(&t, b"frames");
    let file = t.out.parent().unwrap().join("plain");
    std::fs::write(&file, b"x").unwrap();
    let e = commit(&from, &file.join("a.mp4"), Some(&file), false).unwrap_err();
    assert_eq!(reason(&e), "notRegular", "{e:?}");
    assert!(from.exists());
}

#[test]
fn confined_commit_refuses_missing_root_when_id_given() {
    use std::os::unix::fs::MetadataExt;
    let t = tree();
    let from = output(&t, b"frames");
    let sub = t.root.join("deliver").join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let meta = std::fs::metadata(&sub).unwrap();
    // An ancestor (`deliver`) is swapped for a link to `outside` (which has no `sub/`):
    // with `confine_id`, the missing root is `escapes`, not raw `io`.
    std::fs::remove_dir_all(t.root.join("deliver")).unwrap();
    std::os::unix::fs::symlink(&t.outside, t.root.join("deliver")).unwrap();
    let opts = CommitOptions {
        copy: false,
        replace: false,
        public_mode: true,
        cancel: None,
        confine: Some(&sub),
        confine_id: Some((meta.dev(), meta.ino())),
    };
    let e = commit_output_with(&from, &sub.join("a.mp4"), CAP, &opts).unwrap_err();
    assert_eq!(reason(&e), "escapes", "{e:?}");
    assert!(names(&t.outside).is_empty());
    assert!(from.exists());
}

#[test]
fn confined_commit_replaces_without_following_a_swap_after_walk() {
    for copy in [false, true] {
        let t = tree();
        let from = output(&t, b"new-frames");
        let cuts = t.root.join("cuts");
        std::fs::create_dir(&cuts).unwrap();
        std::fs::write(cuts.join("e.mp4"), b"old-inside").unwrap();
        std::fs::write(t.outside.join("e.mp4"), b"outside-victim").unwrap();
        let (root, outside) = (t.root.clone(), t.outside.clone());
        fin_shm::hooks::after_confined_walk(move || {
            std::fs::rename(root.join("cuts"), root.join("cuts2")).unwrap();
            std::os::unix::fs::symlink(&outside, root.join("cuts")).unwrap();
        });
        let opts = CommitOptions {
            copy,
            replace: true,
            public_mode: true,
            cancel: None,
            confine: Some(&t.root),
            confine_id: None,
        };
        commit_output_with(&from, &cuts.join("e.mp4"), CAP, &opts).unwrap();
        assert_eq!(
            std::fs::read(t.outside.join("e.mp4")).unwrap(),
            b"outside-victim",
            "outside untouched (copy {copy})"
        );
        assert_eq!(
            std::fs::read(t.root.join("cuts2").join("e.mp4")).unwrap(),
            b"new-frames",
            "replaced in walked folder (copy {copy})"
        );
    }
}

#[test]
fn confined_commit_refuses_ancestor_moved_and_linked_preserving_root_id() {
    use std::os::unix::fs::MetadataExt;
    for copy in [false, true] {
        let t = tree();
        let from = output(&t, b"frames");
        let deliver = t.root.join("deliver");
        let sub = deliver.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let meta = std::fs::metadata(&sub).unwrap();
        let id = (meta.dev(), meta.ino());
        // Move `deliver` into `outside/deliver` and link `deliver -> outside/deliver`:
        // `sub` keeps its exact `(dev, ino)` while sitting inside `outside/`.
        let moved = t.outside.join("deliver");
        std::fs::rename(&deliver, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &deliver).unwrap();
        let opts = CommitOptions {
            copy,
            replace: false,
            public_mode: true,
            cancel: None,
            confine: Some(&sub),
            confine_id: Some(id),
        };
        let e = commit_output_with(&from, &sub.join("a.mp4"), CAP, &opts).unwrap_err();
        assert_eq!(reason(&e), "escapes", "copy {copy}: {e:?}");
        assert!(
            names(&moved.join("sub")).is_empty(),
            "nothing written into moved folder (copy {copy})"
        );
        assert!(from.exists(), "source kept (copy {copy})");
    }
}

#[test]
fn confined_commit_works_through_search_only_folders() {
    use std::os::unix::fs::PermissionsExt;
    // Root bypasses mode bits; skip the permission test when running as root.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    struct Restore(Vec<PathBuf>);
    impl Drop for Restore {
        fn drop(&mut self) {
            for p in self.0.iter().rev() {
                let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755));
            }
        }
    }
    for copy in [false, true] {
        let t = tree();
        let from = output(&t, b"frames");
        let mid = t.root.join("mid");
        let deliver = mid.join("deliver");
        std::fs::create_dir_all(&deliver).unwrap();
        let _restore = Restore(vec![t.root.clone(), mid.clone()]);
        // Search-only (x, no r) on both the confining root and an intermediate directory.
        std::fs::set_permissions(&mid, std::fs::Permissions::from_mode(0o111)).unwrap();
        std::fs::set_permissions(&t.root, std::fs::Permissions::from_mode(0o111)).unwrap();
        commit(&from, &deliver.join("ok.mp4"), Some(&t.root), copy)
            .unwrap_or_else(|e| panic!("copy {copy} failed through 0o111 dirs: {e:?}"));
        assert_eq!(
            std::fs::read(deliver.join("ok.mp4")).unwrap(),
            b"frames",
            "copy {copy}"
        );
    }
}
