//! An identified commit and a confined removal (plan 8L Task 6 review, a file command's export):
//! `commit_output_identified` answers the identity of the file now at the destination from the
//! handle it moved or wrote (a rename keeps the source's), holds the source to an expected
//! identity and size (`changed` otherwise), and with `keep_source` a copy leaves the source where
//! it was; `remove_confined` reaches the file's folder from the root's handle without following a
//! link or making anything, and unlinks the name only while it is the file of the given identity.

#![cfg(unix)]

use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_shm::{
    CommitOptions, Expect, birth_of, commit_output_identified, commit_output_landed,
    remove_confined, remove_matching_confined,
};

const CAP: u64 = 1 << 20;

struct Tree {
    _t: tempfile::TempDir,
    out: PathBuf,
    root: PathBuf,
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

fn output(t: &Tree, name: &str, bytes: &[u8]) -> PathBuf {
    let p = t.out.join(name);
    fin_shm::create_output(&p)
        .unwrap()
        .write_all(bytes)
        .unwrap();
    p
}

fn id(p: &Path) -> (u64, u64) {
    let m = std::fs::symlink_metadata(p).unwrap();
    (m.dev(), m.ino())
}

fn reason(e: &CoreError) -> &str {
    assert_eq!(e.code, "SHM_REFUSED", "{e:?}");
    e.details["reason"].as_str().unwrap()
}

fn opts(root: &Path, copy: bool) -> CommitOptions<'_> {
    CommitOptions {
        copy,
        replace: false,
        public_mode: false,
        cancel: None,
        confine: Some(root),
        confine_id: Some(id(root)),
    }
}

#[test]
fn identified_rename_answers_the_moved_files_identity() {
    let t = tree();
    let from = output(&t, "a.vtt", b"WEBVTT\n");
    let before = id(&from);
    let to = t.root.join("x").join("a.vtt");
    let got =
        commit_output_identified(&from, &to, CAP, &opts(&t.root, false), false, None).unwrap();
    assert_eq!(got, before);
    assert_eq!(id(&to), got);
}

#[test]
fn identified_copy_keeps_its_source_and_answers_the_copys_identity() {
    let t = tree();
    let from = output(&t, "a.vtt", b"WEBVTT\n");
    let to = t.root.join("a.vtt");
    let got = commit_output_identified(&from, &to, CAP, &opts(&t.root, true), true, None).unwrap();
    assert_eq!(id(&to), got);
    assert_ne!(got, id(&from));
    assert_eq!(std::fs::read(&from).unwrap(), b"WEBVTT\n");
    // Without `keep_source` a copy removes it, as an export's commit does.
    let b = output(&t, "b.vtt", b"WEBVTT\n");
    commit_output_identified(
        &b,
        &t.root.join("b.vtt"),
        CAP,
        &opts(&t.root, true),
        false,
        None,
    )
    .unwrap();
    assert!(!b.exists());
}

#[test]
fn identified_commit_holds_the_source_to_its_expected_identity_and_size() {
    let t = tree();
    let from = output(&t, "a.vtt", b"WEBVTT\n");
    let to = t.root.join("a.vtt");
    let other = Expect {
        id: (id(&from).0, id(&from).1 + 1),
        size: 7,
    };
    let e = commit_output_identified(&from, &to, CAP, &opts(&t.root, false), false, Some(other))
        .unwrap_err();
    assert_eq!(reason(&e), "changed");
    let short = Expect {
        id: id(&from),
        size: 6,
    };
    let e = commit_output_identified(&from, &to, CAP, &opts(&t.root, false), false, Some(short))
        .unwrap_err();
    assert_eq!(reason(&e), "changed");
    assert!(!to.exists());
    let right = Expect {
        id: id(&from),
        size: 7,
    };
    assert_eq!(
        commit_output_identified(&from, &to, CAP, &opts(&t.root, false), false, Some(right))
            .unwrap(),
        right.id
    );
}

#[test]
fn remove_confined_unlinks_only_its_own_file_and_never_through_a_link() {
    let t = tree();
    std::fs::create_dir(t.root.join("d")).unwrap();
    let mine = t.root.join("d").join(".stage");
    std::fs::write(&mine, b"x").unwrap();
    let mine_id = id(&mine);
    // Another file of that name: left alone.
    assert!(
        !remove_confined(
            &t.root,
            Some(id(&t.root)),
            &mine,
            (mine_id.0, mine_id.1 + 1)
        )
        .unwrap()
    );
    assert!(mine.exists());
    // Through a folder swapped for a link: refused, and the file the link reaches stays.
    std::fs::rename(t.root.join("d"), t.outside.join("d")).unwrap();
    std::os::unix::fs::symlink(t.outside.join("d"), t.root.join("d")).unwrap();
    let e = remove_confined(&t.root, Some(id(&t.root)), &mine, mine_id).unwrap_err();
    assert_eq!(reason(&e), "escapes");
    assert!(t.outside.join("d").join(".stage").exists());
    std::fs::remove_file(t.root.join("d")).unwrap();
    // A folder that is gone is not made.
    assert!(
        !remove_confined(
            &t.root,
            Some(id(&t.root)),
            &t.root.join("gone").join("x"),
            mine_id
        )
        .unwrap()
    );
    assert!(!t.root.join("gone").exists());
    // Its own file: removed.
    std::fs::create_dir(t.root.join("e")).unwrap();
    let own = t.root.join("e").join(".stage");
    std::fs::write(&own, b"x").unwrap();
    assert!(remove_confined(&t.root, Some(id(&t.root)), &own, id(&own)).unwrap());
    assert!(!own.exists());
}

#[test]
fn identified_copy_refuses_a_temporary_swapped_before_its_rename() {
    let t = tree();
    let from = output(&t, "a.vtt", b"WEBVTT\n");
    let to = t.root.join("a.vtt");
    // As the copy starts, another file takes the temporary's name: the name then published is
    // not the copy written, so the commit is refused rather than answer the copy's identity.
    let dir = t.root.clone();
    fin_shm::hooks::on_copy_chunk(move |at| {
        if at != 0 {
            return;
        }
        let tmp = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".a.vtt.fin-shm-")
            })
            .unwrap();
        let other = dir.join("other");
        std::fs::write(&other, b"not the copy").unwrap();
        std::fs::rename(&other, &tmp).unwrap();
    });
    let e =
        commit_output_identified(&from, &to, CAP, &opts(&t.root, true), true, None).unwrap_err();
    fin_shm::hooks::on_copy_chunk(|_| {});
    assert_eq!(reason(&e), "changed");
    // The source is kept, and nothing claims the published file as the copy.
    assert_eq!(std::fs::read(&from).unwrap(), b"WEBVTT\n");
}

#[test]
fn remove_matching_confined_removes_only_through_the_folder_walked() {
    let t = tree();
    let dir = t.root.join("w").join("drop");
    std::fs::create_dir_all(&dir).unwrap();
    for n in [".a.tmp", ".b.tmp", "keep.txt"] {
        std::fs::write(dir.join(n), b"x").unwrap();
    }
    std::fs::create_dir(dir.join(".c.tmp")).unwrap();
    let tmp = |n: &std::ffi::OsStr| n.to_string_lossy().ends_with(".tmp");
    let mut got = remove_matching_confined(&dir, &tmp).unwrap();
    got.sort();
    assert_eq!(
        got,
        vec![std::ffi::OsString::from(".a.tmp"), ".b.tmp".into()]
    );
    assert!(dir.join("keep.txt").exists() && dir.join(".c.tmp").is_dir());
    // A link on the way: refused, nothing removed where it leads.
    std::fs::write(t.outside.join(".d.tmp"), b"owner").unwrap();
    std::fs::rename(t.root.join("w"), t.root.join("w-moved")).unwrap();
    std::fs::create_dir(t.root.join("w")).unwrap();
    std::os::unix::fs::symlink(&t.outside, t.root.join("w").join("drop")).unwrap();
    let e = remove_matching_confined(&dir, &tmp).unwrap_err();
    assert_eq!(reason(&e), "escapes");
    assert!(t.outside.join(".d.tmp").exists());
    // Swapped for a link after the walk: the removals stay in the folder walked.
    std::fs::remove_file(t.root.join("w").join("drop")).unwrap();
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join(".e.tmp"), b"x").unwrap();
    let (moved, outside, d) = (
        t.root.join("w").join("drop-moved"),
        t.outside.clone(),
        dir.clone(),
    );
    fin_shm::hooks::after_confined_walk(move || {
        std::fs::rename(&d, &moved).unwrap();
        std::os::unix::fs::symlink(&outside, &d).unwrap();
    });
    let got = remove_matching_confined(&dir, &tmp).unwrap();
    assert_eq!(got, vec![std::ffi::OsString::from(".e.tmp")]);
    assert!(t.outside.join(".d.tmp").exists());
    assert!(!t.root.join("w").join("drop-moved").join(".e.tmp").exists());
    // A folder that is gone removes nothing and is not made.
    assert!(
        remove_matching_confined(&t.root.join("gone"), &tmp)
            .unwrap()
            .is_empty()
    );
    assert!(!t.root.join("gone").exists());
}

#[test]
fn confined_walk_passes_search_only_folders() {
    use std::os::unix::fs::PermissionsExt;
    let t = tree();
    // `x` may be searched but not listed (0o111): the walk passes it, as a path lookup does.
    let y = t.root.join("x").join("y");
    std::fs::create_dir_all(&y).unwrap();
    std::fs::write(y.join(".a.tmp"), b"x").unwrap();
    let x = t.root.join("x");
    std::fs::set_permissions(&x, std::fs::Permissions::from_mode(0o111)).unwrap();
    let tmp = |n: &std::ffi::OsStr| n.to_string_lossy().ends_with(".tmp");
    let swept = remove_matching_confined(&y, &tmp);
    let from = output(&t, "a.vtt", b"WEBVTT\n");
    let moved = commit_output_identified(
        &from,
        &y.join("a.vtt"),
        CAP,
        &opts(&t.root, false),
        false,
        None,
    );
    std::fs::set_permissions(&x, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(swept.unwrap(), vec![std::ffi::OsString::from(".a.tmp")]);
    assert_eq!(moved.unwrap(), id(&y.join("a.vtt")));
}

#[test]
fn a_landed_commit_answers_the_birth_of_the_file_now_at_the_destination() {
    // Read from the handle moved or written once the move is made (#942 review round 5: a rename
    // may change a creation time, NTFS tunnelling), for a rename and for a copy alike.
    let t = tree();
    for copy in [false, true] {
        let from = output(&t, &format!("a-{copy}.vtt"), b"WEBVTT\n");
        let to = t.root.join(format!("a-{copy}.vtt"));
        let landed =
            commit_output_landed(&from, &to, CAP, &opts(&t.root, copy), copy, None, None).unwrap();
        assert_eq!(landed.id, id(&to), "copy: {copy}");
        let now = birth_of(&std::fs::File::open(&to).unwrap());
        assert_eq!(landed.birth, now, "copy: {copy}");
    }
}

#[test]
fn a_removal_in_a_folder_that_cannot_be_listed_is_made() {
    use std::os::unix::fs::PermissionsExt;
    // A folder this process may write and search but not list (0o300): its sync cannot reopen it
    // for reading, which is no failure of the removal (#942 review round 5). Root reads any folder
    // whatever its mode: the case cannot be made there (round 6).
    // SAFETY: no arguments, no side effects.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skipped: running as root, a 0o300 folder can still be listed");
        return;
    }
    let t = tree();
    let x = t.root.join("x");
    std::fs::create_dir(&x).unwrap();
    let file = x.join("a.vtt");
    std::fs::write(&file, b"WEBVTT\n").unwrap();
    let mine = id(&file);
    std::fs::set_permissions(&x, std::fs::Permissions::from_mode(0o300)).unwrap();
    let removed = remove_confined(&t.root, Some(id(&t.root)), &file, mine);
    std::fs::set_permissions(&x, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(removed.unwrap());
    assert!(!file.exists());
}
