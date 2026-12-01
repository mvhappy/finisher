//! A confined Windows worker's read of a file outside its job directory (#870): a cache entry,
//! a plugin call's `in/`. The container is refused the walk from the volume root and no anchor
//! is on the path, so the file is opened by its full path, with the walk's leaf checks and its
//! final path the whole requested one. The container is pretended (`hooks::pretend_contained`:
//! a walk with no anchor is refused as the container's is); the real one is `fin-workers`'
//! `media_sandbox_windows`. `#[cfg(windows)]`: needs a Windows run.
#![cfg(windows)]

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use fin_core::CoreError;
use fin_shm::hooks::pretend_contained;
use fin_shm::{checked_open, create_output};

const CAP: u64 = 1 << 20;

fn tmp() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    (t, root)
}

fn reason(e: &CoreError) -> &str {
    assert_eq!(e.code, "SHM_REFUSED", "{e:?}");
    e.details["reason"].as_str().unwrap()
}

fn write(path: &Path, bytes: &[u8]) {
    File::create_new(path).unwrap().write_all(bytes).unwrap();
}

/// `mklink /J` takes the drive form.
fn junction(at: &Path, to: &Path) {
    let plain = |p: &Path| {
        let s = p.to_string_lossy().into_owned();
        s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s)
    };
    let ok = Command::new("cmd")
        .args(["/C", "mklink", "/J", &plain(at), &plain(to)])
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "mklink /J {} {}", at.display(), to.display());
}

/// `checked_open` as a contained worker runs it.
fn contained(path: &Path) -> Result<File, CoreError> {
    pretend_contained(true);
    let r = checked_open(path, CAP);
    pretend_contained(false);
    r
}

#[test]
fn a_plain_file_outside_the_job_directory_opens() {
    let (_t, root) = tmp();
    std::fs::create_dir_all(root.join("cache").join("ab")).unwrap();
    let f = root.join("cache").join("ab").join("entry");
    write(&f, b"cached");
    let mut s = String::new();
    contained(&f).unwrap().read_to_string(&mut s).unwrap();
    assert_eq!(s, "cached");
}

#[test]
fn a_file_behind_a_junction_above_it_is_refused() {
    let (_t, root) = tmp();
    let real = root.join("real");
    std::fs::create_dir_all(real.join("deep")).unwrap();
    write(&real.join("deep").join("f"), b"x");
    junction(&root.join("via"), &real);
    let through = root.join("via").join("deep").join("f");
    // Unconfined, the walk refuses it at the segment; contained, the final path does.
    assert_eq!(reason(&checked_open(&through, CAP).unwrap_err()), "link");
    assert_eq!(reason(&contained(&through).unwrap_err()), "link");
}

#[test]
fn a_file_that_is_itself_a_link_is_refused() {
    let (_t, root) = tmp();
    write(&root.join("real"), b"x");
    std::fs::create_dir(root.join("dir")).unwrap();
    junction(&root.join("j"), &root.join("dir"));
    assert_eq!(reason(&contained(&root.join("j")).unwrap_err()), "link");
    match std::os::windows::fs::symlink_file(root.join("real"), root.join("l")) {
        Ok(()) => assert_eq!(reason(&contained(&root.join("l")).unwrap_err()), "link"),
        Err(_) => eprintln!("SKIP a file symlink: needs Developer Mode or the privilege"),
    }
}

#[test]
fn a_hard_linked_file_is_refused_as_the_walk_refuses_it() {
    let (_t, root) = tmp();
    write(&root.join("f"), b"x");
    std::fs::hard_link(root.join("f"), root.join("g")).unwrap();
    assert_eq!(
        reason(&contained(&root.join("f")).unwrap_err()),
        "hardLinked"
    );
}

#[test]
fn only_a_read_opens_by_its_full_path() {
    // A write still needs the walk (its folders held): refused in the container, never made.
    let (_t, root) = tmp();
    pretend_contained(true);
    let made = create_output(&root.join("new"));
    pretend_contained(false);
    assert!(made.is_err());
    assert!(!root.join("new").exists());
}

/// Makes `dir` (new, empty) case-sensitive; `false` where this Windows cannot.
fn case_sensitive(dir: &Path) -> bool {
    std::fs::create_dir(dir).unwrap();
    Command::new("fsutil.exe")
        .args(["file", "setCaseSensitiveInfo"])
        .arg(dir)
        .arg("enable")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn a_junction_to_a_sibling_of_another_case_is_refused() {
    let (_t, root) = tmp();
    let cs = root.join("cs");
    if !case_sensitive(&cs) {
        eprintln!("SKIP a case-sensitive folder: fsutil setCaseSensitiveInfo is not available");
        return;
    }
    std::fs::create_dir(cs.join("a")).unwrap();
    write(&cs.join("a").join("f"), b"lower");
    junction(&cs.join("A"), &cs.join("a"));
    let through = cs.join("A").join("f");
    // The final path matches only without case: refused. Unconfined, the walk refuses the
    // segment itself.
    assert_eq!(reason(&contained(&through).unwrap_err()), "link");
    assert_eq!(reason(&checked_open(&through, CAP).unwrap_err()), "link");
    assert!(contained(&cs.join("a").join("f")).is_ok());
}

#[test]
fn a_path_spelled_otherwise_than_on_disk_is_refused() {
    // Its final path differs only in case, which a junction to a sibling in a case-sensitive
    // folder gives too; the host hands out on-disk spellings, so neither is let through.
    let (_t, root) = tmp();
    std::fs::create_dir(root.join("Sub")).unwrap();
    write(&root.join("Sub").join("F"), b"x");
    let other = root.join("sub").join("f");
    for got in [contained(&other), checked_open(&other, CAP)] {
        let e = got.unwrap_err();
        assert_eq!(reason(&e), "link", "{e:?}");
        assert!(
            e.message.contains("spelled otherwise than on disk"),
            "{e:?}"
        );
    }
    // The on-disk spelling opens, and so does a lower-case drive letter (`\\?\c:\…`): the
    // volume part is compared without case.
    let exact = root.join("Sub").join("F");
    assert!(contained(&exact).is_ok());
    let s = exact.to_string_lossy().into_owned();
    let at = s.find(':').unwrap() - 1;
    let lower = PathBuf::from(format!(
        "{}{}{}",
        &s[..at],
        s[at..=at].to_lowercase(),
        &s[at + 1..]
    ));
    assert!(contained(&lower).is_ok());
    assert!(checked_open(&lower, CAP).is_ok());
}
