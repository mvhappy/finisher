//! A confined commit on Windows (plan 6E Task 14 re-check): the folders walked are held with
//! traverse and list access and without `FILE_SHARE_DELETE`, which Windows share-checks, so a
//! rename of one of them while the commit holds it fails with a sharing violation; a junction
//! swapped in between the walk and the move (the `after_confined_walk` hook) can therefore not
//! redirect the file, and if a swap ever succeeded the backstop (the moved file's final path
//! against the root's) refuses it `escapes` with nothing left outside.
//!
//! **Needs a Windows run**: built and linted for `x86_64-pc-windows-gnu`, never run here.

#![cfg(windows)]

use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use fin_core::CoreError;
use fin_shm::{CommitOptions, commit_output_with, hooks};

const CAP: u64 = 64 << 20;
const ERROR_SHARING_VIOLATION: i32 = 32;

struct Tree {
    _t: tempfile::TempDir,
    out: PathBuf,
    root: PathBuf,
    outside: PathBuf,
}

fn tree() -> Tree {
    let t = tempfile::tempdir().unwrap();
    let base = t.path().to_path_buf();
    for d in ["out", "project", "outside", "project/cuts"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    Tree {
        out: base.join("out"),
        root: base.join("project"),
        outside: base.join("outside"),
        _t: t,
    }
}

fn output(t: &Tree) -> PathBuf {
    let p = t.out.join("export.mp4");
    let mut f = fin_shm::create_output(&p).unwrap();
    f.write_all(b"frames").unwrap();
    p
}

fn commit(from: &Path, to: &Path, root: &Path, copy: bool) -> Result<(), CoreError> {
    let opts = CommitOptions {
        copy,
        replace: false,
        public_mode: true,
        cancel: None,
        confine: Some(root),
        confine_id: None,
    };
    commit_output_with(from, to, CAP, &opts)
}

fn empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).unwrap().next().is_none()
}

#[test]
fn a_held_folder_cannot_be_renamed_while_the_commit_holds_it() {
    for copy in [false, true] {
        let t = tree();
        let from = output(&t);
        let seen: Rc<RefCell<Option<std::io::Result<()>>>> = Rc::default();
        let (root, got) = (t.root.clone(), Rc::clone(&seen));
        hooks::after_confined_walk(move || {
            *got.borrow_mut() = Some(std::fs::rename(root.join("cuts"), root.join("cuts2")));
        });
        commit(&from, &t.root.join("cuts").join("e.mp4"), &t.root, copy).unwrap();
        let rename = seen.borrow_mut().take().expect("the hook ran");
        assert_eq!(
            rename.unwrap_err().raw_os_error(),
            Some(ERROR_SHARING_VIOLATION),
            "copy {copy}"
        );
        assert_eq!(
            std::fs::read(t.root.join("cuts").join("e.mp4")).unwrap(),
            b"frames"
        );
    }
}

#[test]
fn a_junction_swapped_in_after_the_walk_never_takes_the_file_outside() {
    for copy in [false, true] {
        let t = tree();
        let from = output(&t);
        let swapped: Rc<RefCell<bool>> = Rc::default();
        let (root, outside, done) = (t.root.clone(), t.outside.clone(), Rc::clone(&swapped));
        hooks::after_confined_walk(move || {
            if std::fs::rename(root.join("cuts"), root.join("cuts2")).is_ok() {
                let made = std::process::Command::new("cmd")
                    .args(["/C", "mklink", "/J"])
                    .arg(root.join("cuts"))
                    .arg(&outside)
                    .status()
                    .is_ok_and(|s| s.success());
                *done.borrow_mut() = made;
            }
        });
        let result = commit(&from, &t.root.join("cuts").join("e.mp4"), &t.root, copy);
        if *swapped.borrow() {
            let e = result.unwrap_err();
            assert_eq!(e.details["reason"], "escapes", "copy {copy}: {e:?}");
        } else {
            result.unwrap();
        }
        assert!(empty(&t.outside), "nothing outside (copy {copy})");
    }
}
