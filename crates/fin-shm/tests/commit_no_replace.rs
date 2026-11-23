//! `commit_output_no_replace` and `commit_output_with` (plan 6E Task 13, Decision 16): the final
//! step of an export's commit refuses an existing destination atomically (`renameat2
//! (RENAME_NOREPLACE)` on Linux, `renameatx_np(RENAME_EXCL)` on macOS, `MoveFileExW` without
//! `MOVEFILE_REPLACE_EXISTING` on Windows, `link` + `unlink` where the first is unsupported: the
//! `force_link_fallback` hook), the file lands `0644 & !umask`, and a copy stops at a set
//! `CommitCancel` with its temporary removed and no rename.

use std::io::Write;
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_shm::{CommitCancel, CommitOptions, commit_output_no_replace, commit_output_with, hooks};

const CAP: u64 = 64 << 20;

fn tmp() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    std::fs::create_dir(root.join("out")).unwrap();
    std::fs::create_dir(root.join("dest")).unwrap();
    (t, root)
}

fn reason(e: &CoreError) -> &str {
    assert_eq!(e.code, "SHM_REFUSED", "{e:?}");
    e.details["reason"].as_str().unwrap()
}

/// A worker's output: made the way `create_output` makes it (0600).
fn output(path: &Path, bytes: &[u8]) {
    let mut f = fin_shm::create_output(path).unwrap();
    f.write_all(bytes).unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Runs `f` with the copy path forced (`copy`) and the `link` + `unlink` fallback (`link`).
fn with<R>(copy: bool, link: bool, f: impl FnOnce() -> R) -> R {
    hooks::force_copy(copy);
    hooks::force_link_fallback(link);
    let r = f();
    hooks::force_copy(false);
    hooks::force_link_fallback(false);
    r
}

/// Every path the commit can take: rename or copy, each with the native no-replace call and the
/// `link` + `unlink` fallback.
const PATHS: [(bool, bool); 4] = [(false, false), (true, false), (false, true), (true, true)];

/// The mode a public file gets here: `0644 & !umask` (a file `File::create` makes is
/// `0666 & !umask`).
#[cfg(unix)]
fn public_mode(dir: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    let probe = dir.join("probe");
    std::fs::File::create(&probe).unwrap();
    let mode = std::fs::metadata(&probe).unwrap().permissions().mode() & 0o777;
    std::fs::remove_file(&probe).unwrap();
    0o644 & mode
}

#[test]
fn no_replace_moves_when_absent() {
    for (copy, link) in PATHS {
        let (_t, root) = tmp();
        let (from, to) = (root.join("out/export.mp4"), root.join("dest/a.mp4"));
        output(&from, b"movie");
        with(copy, link, || {
            commit_output_no_replace(&from, &to, CAP, copy, &CommitCancel::new())
        })
        .unwrap();
        assert_eq!(
            std::fs::read(&to).unwrap(),
            b"movie",
            "copy {copy} link {link}"
        );
        assert!(
            !from.exists(),
            "copy {copy} link {link}: the source is gone"
        );
        assert_eq!(names(&root.join("dest")), ["a.mp4"], "no temporary left");
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let meta = std::fs::metadata(&to).unwrap();
            assert_eq!(meta.nlink(), 1, "copy {copy} link {link}");
            let want = public_mode(&root);
            assert_eq!(
                meta.permissions().mode() & 0o777,
                want,
                "render_commit_mode_0644: copy {copy} link {link}"
            );
        }
    }
}

#[test]
fn no_replace_refuses_existing() {
    for link in [false, true] {
        let (_t, root) = tmp();
        let (from, to) = (root.join("out/export.mp4"), root.join("dest/a.mp4"));
        output(&from, b"movie");
        std::fs::write(&to, b"a stranger's file").unwrap();
        let e = with(false, link, || {
            commit_output_no_replace(&from, &to, CAP, false, &CommitCancel::new())
        })
        .unwrap_err();
        assert_eq!(reason(&e), "exists", "link {link}");
        assert_eq!(std::fs::read(&to).unwrap(), b"a stranger's file");
        // A rename that did not happen leaves the output where it was.
        assert_eq!(std::fs::read(&from).unwrap(), b"movie");
        assert_eq!(names(&root.join("dest")), ["a.mp4"]);
    }
}

#[test]
fn no_replace_copy_refuses_existing() {
    for link in [false, true] {
        let (_t, root) = tmp();
        let (from, to) = (root.join("out/export.mp4"), root.join("dest/a.mp4"));
        output(&from, b"movie");
        std::fs::write(&to, b"a stranger's file").unwrap();
        let e = with(true, link, || {
            commit_output_no_replace(&from, &to, CAP, true, &CommitCancel::new())
        })
        .unwrap_err();
        assert_eq!(reason(&e), "exists", "link {link}");
        assert_eq!(std::fs::read(&to).unwrap(), b"a stranger's file");
        assert_eq!(
            names(&root.join("dest")),
            ["a.mp4"],
            "the temporary is removed"
        );
        assert_eq!(std::fs::read(&from).unwrap(), b"movie");
    }
}

/// `render_commit_no_replace_race`: a file that appears after the checks (after preflight) is
/// never replaced, whichever path the commit takes.
#[test]
fn no_replace_race_keeps_the_strangers_file() {
    for (copy, link) in PATHS {
        let (_t, root) = tmp();
        let (from, to) = (root.join("out/export.mp4"), root.join("dest/a.mp4"));
        output(&from, b"movie");
        let planted = to.clone();
        hooks::before_rename(move || std::fs::write(&planted, b"late stranger").unwrap());
        let e = with(copy, link, || {
            commit_output_no_replace(&from, &to, CAP, copy, &CommitCancel::new())
        })
        .unwrap_err();
        assert_eq!(reason(&e), "exists", "copy {copy} link {link}");
        assert_eq!(std::fs::read(&to).unwrap(), b"late stranger");
        assert_eq!(
            names(&root.join("dest")),
            ["a.mp4"],
            "copy {copy} link {link}"
        );
    }
}

#[test]
fn replace_with_overwrite_and_public_mode() {
    for copy in [false, true] {
        let (_t, root) = tmp();
        let (from, to) = (root.join("out/export.mp4"), root.join("dest/a.mp4"));
        output(&from, b"new movie");
        std::fs::write(&to, b"old movie").unwrap();
        let opts = CommitOptions {
            copy,
            replace: true,
            public_mode: true,
            cancel: None,
            confine: None,
            confine_id: None,
        };
        with(copy, false, || commit_output_with(&from, &to, CAP, &opts)).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new movie");
        assert_eq!(names(&root.join("dest")), ["a.mp4"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&to).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, public_mode(&root), "copy {copy}");
        }
    }
}

#[test]
fn a_cancelled_copy_removes_its_temporary_and_never_renames() {
    let (_t, root) = tmp();
    let (from, to) = (root.join("out/export.mp4"), root.join("dest/a.mp4"));
    output(&from, &vec![7u8; 24 << 20]);
    // Set before the first chunk: nothing is copied.
    let cancel = CommitCancel::new();
    cancel.cancel();
    let e = with(true, false, || {
        commit_output_no_replace(&from, &to, CAP, true, &cancel)
    })
    .unwrap_err();
    assert_eq!(reason(&e), "cancelled");
    assert_eq!(names(&root.join("dest")), Vec::<String>::new());
    // Set between chunks (after the first 8 MiB): the copy stops there.
    let cancel = CommitCancel::new();
    let seen = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let (c, s) = (cancel.clone(), seen.clone());
    hooks::on_copy_chunk(move |at| {
        s.set(at);
        if at >= 8 << 20 {
            c.cancel();
        }
    });
    let e = with(true, false, || {
        commit_output_no_replace(&from, &to, CAP, true, &cancel)
    })
    .unwrap_err();
    hooks::on_copy_chunk(|_| {});
    assert_eq!(reason(&e), "cancelled");
    assert!(
        seen.get() >= 8 << 20 && seen.get() < 24 << 20,
        "stopped at {}",
        seen.get()
    );
    assert_eq!(
        names(&root.join("dest")),
        Vec::<String>::new(),
        "the temporary is removed"
    );
    assert!(from.exists(), "the output stays for the job's own cleanup");
}

#[test]
fn a_rename_is_not_cancellable_once_it_started_but_a_set_flag_stops_it_first() {
    let (_t, root) = tmp();
    let (from, to) = (root.join("out/export.mp4"), root.join("dest/a.mp4"));
    output(&from, b"movie");
    let cancel = CommitCancel::new();
    cancel.cancel();
    let e = commit_output_no_replace(&from, &to, CAP, false, &cancel).unwrap_err();
    assert_eq!(reason(&e), "cancelled");
    assert!(!to.exists());
    assert!(from.exists());
}

/// The `link` + `unlink` fallback never gives the job's own file a second name (review 2): on the
/// rename path it copies into a temporary beside the destination and links that, so a crash
/// between the link and the unlink leaves a temporary the start-up sweep removes, never an
/// `out/export.mp4` with two links that 5C's tree check would refuse on the rerun.
#[test]
fn the_link_fallback_links_a_copy_never_the_jobs_file() {
    let (_t, root) = tmp();
    let (from, to) = (root.join("out/export.mp4"), root.join("dest/a.mp4"));
    output(&from, b"movie");
    let copied = std::rc::Rc::new(std::cell::Cell::new(false));
    let c = copied.clone();
    hooks::on_copy_chunk(move |_| c.set(true));
    with(false, true, || {
        commit_output_no_replace(&from, &to, CAP, false, &CommitCancel::new())
    })
    .unwrap();
    hooks::on_copy_chunk(|_| {});
    assert!(copied.get(), "the fallback copies");
    assert_eq!(std::fs::read(&to).unwrap(), b"movie");
    assert!(!from.exists());
    // A replacing commit keeps its plain rename (Unix; Windows copies a public-mode commit).
    let from2 = root.join("out/again.mp4");
    output(&from2, b"again");
    let flag = std::rc::Rc::new(std::cell::Cell::new(false));
    let f = flag.clone();
    hooks::on_copy_chunk(move |_| f.set(true));
    let opts = CommitOptions {
        copy: false,
        replace: true,
        public_mode: true,
        cancel: None,
        confine: None,
        confine_id: None,
    };
    with(false, true, || commit_output_with(&from2, &to, CAP, &opts)).unwrap();
    hooks::on_copy_chunk(|_| {});
    // Windows: a public-mode commit always copies, so the file takes the destination folder's
    // inherited ACL (`commit_output_with`; #489).
    assert_eq!(
        flag.get(),
        cfg!(windows),
        "a replacing rename does not copy"
    );
}

/// A file system with neither a no-replace rename nor hard links (some SMB and FAT volumes):
/// `unsupported`, on both paths, the destination untouched and no temporary left; a replacing
/// commit still works there. Never a non-atomic check-then-rename.
#[cfg(unix)]
#[test]
fn no_links_and_no_noreplace_is_unsupported() {
    for copy in [false, true] {
        let (_t, root) = tmp();
        let (from, to) = (root.join("out/export.mp4"), root.join("dest/a.mp4"));
        output(&from, b"movie");
        hooks::simulate_no_links_here(true);
        let e = commit_output_no_replace(&from, &to, CAP, copy, &CommitCancel::new()).unwrap_err();
        let opts = CommitOptions {
            copy,
            replace: true,
            public_mode: true,
            cancel: None,
            confine: None,
            confine_id: None,
        };
        let replaced = commit_output_with(&from, &to, CAP, &opts);
        hooks::simulate_no_links_here(false);
        assert_eq!(reason(&e), "unsupported", "copy {copy}");
        replaced.unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"movie");
        assert_eq!(names(&root.join("dest")), ["a.mp4"], "copy {copy}");
    }
}
