//! `tree.rs`: the listing and the handle-relative removal of plan 7G Task 11.

use super::*;

fn root() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let r = dunce::canonicalize(t.path()).unwrap();
    (t, r)
}

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

fn scan_with(
    root: &Path,
    dir: &Path,
    hash: &Hash,
    max: usize,
    depth: usize,
) -> Result<Scan, CoreError> {
    scan_beneath_with(root, None, dir, hash, max, depth)
}

fn scan(root: &Path, dir: &str) -> Scan {
    scan_beneath(root, None, Path::new(dir), &BTreeSet::new(), 100).unwrap()
}

fn mtime_ns(m: &std::fs::Metadata) -> i128 {
    let t = m.modified().unwrap();
    match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    }
}

fn paths(s: &Scan) -> Vec<&str> {
    s.files.iter().map(|f| f.id.path.as_str()).collect()
}

#[test]
fn scan_lists_regular_files_with_their_identity() {
    let (_t, r) = root();
    write(&r, "ws/s1/a.png", b"aaaa");
    write(&r, "ws/s1/deep/b.txt", b"bb");
    write(&r, "ws/shared/c", b"c");
    let s = scan(&r, "ws");
    assert_eq!(
        paths(&s),
        ["ws/s1/a.png", "ws/s1/deep/b.txt", "ws/shared/c"]
    );
    assert!(!s.truncated);
    let a = &s.files[0];
    assert_eq!(a.id.size, 4);
    assert!(a.blake3.is_none(), "only the sizes asked for are hashed");
    let m = std::fs::metadata(r.join("ws/s1/a.png")).unwrap();
    assert_eq!(a.id.mtime_ns, mtime_ns(&m).to_string());
    // Hashing the sizes asked for, and a cap.
    let sized = scan_beneath(&r, None, Path::new("ws"), &BTreeSet::from([2]), 2).unwrap();
    assert!(sized.truncated);
    assert_eq!(sized.files.len(), 2);
    assert_eq!(
        sized.files[1].blake3.as_deref(),
        Some(blake3::hash(b"bb").to_hex().as_str())
    );
    // A folder that is not there lists nothing; `..` is refused.
    assert_eq!(scan(&r, "none"), Scan::default());
    let up = scan_beneath(&r, None, Path::new("ws/.."), &BTreeSet::new(), 9);
    assert_eq!(up.unwrap_err().code, "PATH_NOT_ALLOWED");
}

#[cfg(unix)]
#[test]
fn scan_neither_lists_nor_enters_a_link() {
    use std::os::unix::fs::symlink;
    let (_t, r) = root();
    let (_o, outside) = root();
    write(&outside, "secret/x", b"x");
    write(&r, "ws/s1/own", b"o");
    symlink(outside.join("secret"), r.join("ws/s1/dir")).unwrap();
    symlink(outside.join("secret/x"), r.join("ws/s1/file")).unwrap();
    assert_eq!(paths(&scan(&r, "ws")), ["ws/s1/own"]);
    // The listed folder itself a link: refused, not followed.
    symlink(outside.join("secret"), r.join("linked")).unwrap();
    let got = scan_beneath(&r, None, Path::new("linked"), &BTreeSet::new(), 9);
    assert_eq!(got.unwrap_err().details["reason"], "symlink");
}

#[test]
fn remove_takes_only_what_still_has_its_identity() {
    let (_t, r) = root();
    write(&r, "ws/s1/a", b"a");
    write(&r, "ws/s1/b", b"b");
    write(&r, "ws/s1/c", b"c");
    let listed = scan(&r, "ws");
    // `b` rewritten with another size since; `c` gone; `a` as listed.
    write(&r, "ws/s1/b", b"bigger");
    std::fs::remove_file(r.join("ws/s1/c")).unwrap();
    let ids: Vec<Identity> = listed.files.iter().map(|f| f.id.clone()).collect();
    let got = remove_beneath(&r, None, &ids).unwrap();
    assert_eq!(got, [Removed::Removed, Removed::Changed, Removed::Changed]);
    assert!(!r.join("ws/s1/a").exists());
    assert_eq!(std::fs::read(r.join("ws/s1/b")).unwrap(), b"bigger");
    // A path that is not plain, or an identity that does not parse, is never removed.
    write(&r, "ws/s1/d", b"d");
    let d = scan(&r, "ws").files[1].id.clone();
    let bad = [
        Identity {
            path: "ws/s1/../s1/d".into(),
            ..d.clone()
        },
        Identity {
            dev: "x".into(),
            ..d.clone()
        },
    ];
    assert_eq!(
        remove_beneath(&r, None, &bad).unwrap(),
        [Removed::Changed, Removed::Changed]
    );
    assert!(r.join("ws/s1/d").exists());
}

/// 7G Task 11 review 14: a change of the inode alone (a `chmod`, a new hard link) is a change.
#[cfg(unix)]
#[test]
fn remove_skips_a_file_whose_inode_changed() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, r) = root();
    write(&r, "ws/a", b"a");
    let id = scan(&r, "ws").files[0].id.clone();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::set_permissions(r.join("ws/a"), std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(remove_beneath(&r, None, &[id]).unwrap(), [Removed::Changed]);
    assert!(r.join("ws/a").exists());
}

/// 7G Task 11 review 4 (and re-review 9): an I/O error on one file is that file's `Failed`; the
/// others still go. A name too long for the system fails `fstatat` (`ENAMETOOLONG`) for any user,
/// root included; a folder the user cannot write fails `unlinkat` (`EACCES`) for anyone but root.
#[cfg(unix)]
#[test]
fn a_failed_removal_is_that_files_only() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, r) = root();
    write(&r, "ws/locked/a", b"a");
    write(&r, "ws/open/b", b"b");
    let mut ids: Vec<Identity> = scan(&r, "ws").files.into_iter().map(|f| f.id).collect();
    let long = Identity {
        path: format!("ws/open/{}", "n".repeat(300)),
        ..ids[1].clone()
    };
    ids.insert(1, long);
    let locked = r.join("ws/locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let as_root = std::fs::write(locked.join("probe"), b"x").is_ok();
    let got = remove_beneath(&r, None, &ids).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(got[1..], [Removed::Failed, Removed::Removed]);
    assert!(!r.join("ws/open/b").exists());
    if as_root {
        eprintln!(
            "a_failed_removal_is_that_files_only: running as root, the EACCES case is not shown (root unlinks anyway)"
        );
    } else {
        assert_eq!(got[0], Removed::Failed);
        assert!(locked.join("a").exists());
    }
}

/// 7G Task 11 re-review 3: a scan one level deep lists a folder's own files, never a subfolder's.
#[test]
fn a_shallow_scan_does_not_enter_subfolders() {
    let (_t, r) = root();
    write(&r, "assets/top-0123456789abcdef.png", b"t");
    write(&r, "assets/seq/frame-0001.png", b"f");
    let got = scan_with(
        &r,
        Path::new("assets"),
        &Hash::Sizes(BTreeSet::from([1])),
        9,
        1,
    )
    .unwrap();
    assert_eq!(
        got.files
            .iter()
            .map(|f| f.id.path.as_str())
            .collect::<Vec<_>>(),
        ["assets/top-0123456789abcdef.png"]
    );
    // Hashing the paths asked for only.
    let only = Hash::Paths(BTreeSet::from([
        "assets/top-0123456789abcdef.png".to_string()
    ]));
    let got = scan_with(&r, Path::new("assets"), &only, 9, MAX_DEPTH).unwrap();
    let hashed: Vec<_> = got
        .files
        .iter()
        .filter(|f| f.blake3.is_some())
        .map(|f| f.id.path.as_str())
        .collect();
    assert_eq!(hashed, ["assets/top-0123456789abcdef.png"]);
}

/// A file replaced by another with the same size (a new inode) is not the listed one.
#[test]
fn remove_skips_a_replaced_file() {
    let (_t, r) = root();
    write(&r, "ws/s1/a", b"a");
    let id = scan(&r, "ws").files[0].id.clone();
    std::fs::rename(r.join("ws/s1/a"), r.join("ws/s1/kept")).unwrap();
    write(&r, "ws/s1/a", b"z");
    assert_eq!(remove_beneath(&r, None, &[id]).unwrap(), [Removed::Changed]);
    assert!(r.join("ws/s1/a").exists() && r.join("ws/s1/kept").exists());
}

/// Plan 7G Review Focus 3 (`gc_directory_swap_deletes_nothing_outside`, native half): a listed
/// folder moved outside the project and replaced by a link to it. The files there keep their
/// identity, so a deletion by path would remove them through the link; reached one folder handle
/// at a time from the root, the link is refused and nothing outside is touched.
#[cfg(unix)]
#[test]
fn a_folder_swapped_for_a_link_deletes_nothing_outside() {
    use std::os::unix::fs::symlink;
    let (_t, r) = root();
    let (_o, outside) = root();
    write(&r, "ws/s1/a", b"a");
    write(&r, "ws/s1/sub/b", b"b");
    let ids: Vec<Identity> = scan(&r, "ws").files.into_iter().map(|f| f.id).collect();
    std::fs::rename(r.join("ws/s1"), outside.join("s1")).unwrap();
    symlink(outside.join("s1"), r.join("ws/s1")).unwrap();
    let got = remove_beneath(&r, None, &ids).unwrap();
    assert_eq!(got, [Removed::Changed, Removed::Changed]);
    assert!(outside.join("s1/a").exists() && outside.join("s1/sub/b").exists());
    // `ws` itself swapped: the same.
    std::fs::remove_file(r.join("ws/s1")).unwrap();
    std::fs::rename(r.join("ws"), outside.join("ws")).unwrap();
    std::fs::rename(outside.join("s1"), outside.join("ws/s1")).unwrap();
    symlink(outside.join("ws"), r.join("ws")).unwrap();
    assert_eq!(
        remove_beneath(&r, None, &ids).unwrap(),
        [Removed::Changed, Removed::Changed]
    );
    assert!(outside.join("ws/s1/a").exists());
}

/// A file replaced by a link to itself (same target identity) is a link at the name: not removed.
#[cfg(unix)]
#[test]
fn a_link_at_the_name_is_not_removed() {
    use std::os::unix::fs::symlink;
    let (_t, r) = root();
    let (_o, outside) = root();
    write(&r, "ws/a", b"a");
    let id = scan(&r, "ws").files[0].id.clone();
    std::fs::rename(r.join("ws/a"), outside.join("a")).unwrap();
    symlink(outside.join("a"), r.join("ws/a")).unwrap();
    assert_eq!(remove_beneath(&r, None, &[id]).unwrap(), [Removed::Changed]);
    assert!(outside.join("a").exists());
}

/// The root replaced since its identity was taken: nothing is removed.
#[test]
fn a_replaced_root_removes_nothing() {
    let (_t, base) = root();
    let r = base.join("p");
    write(&r, "ws/a", b"a");
    let id = crate::create::folder_id(&open::open_root(&r).unwrap()).unwrap();
    let listed = scan(&r, "ws").files[0].id.clone();
    std::fs::rename(&r, base.join("moved")).unwrap();
    std::fs::create_dir_all(r.join("ws")).unwrap();
    std::fs::hard_link(base.join("moved/ws/a"), r.join("ws/a")).unwrap();
    let got = remove_beneath(&r, Some(id), &[listed]);
    assert_eq!(got.unwrap_err().details["reason"], "projectReplaced");
    assert!(r.join("ws/a").exists());
}

/// Plan 7G Task 11's Windows test `gc_reparse_point_not_followed`: a listed folder replaced by
/// a junction to a folder outside (with the same files, hard-linked, so their identity holds):
/// nothing there is removed. Compile-checked on Linux (`--target x86_64-pc-windows-gnu`); run on
/// Windows by plan 7G Task 17.
#[cfg(windows)]
#[test]
fn gc_reparse_point_not_followed() {
    let (_t, r) = root();
    let (_o, outside) = root();
    write(&r, "ws/s1/a", b"a");
    let ids: Vec<Identity> = scan(&r, "ws").files.into_iter().map(|f| f.id).collect();
    std::fs::rename(r.join("ws").join("s1"), outside.join("s1")).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(r.join("ws").join("s1"))
        .arg(outside.join("s1"))
        .output()
        .unwrap();
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    assert!(
        scan(&r, "ws").files.is_empty(),
        "a junction is neither listed nor entered"
    );
    assert_eq!(remove_beneath(&r, None, &ids).unwrap(), [Removed::Changed]);
    assert!(outside.join("s1").join("a").exists());
}

type Hook = Box<dyn FnMut(&Path)>;

thread_local! {
    /// Run with each folder's path once it is reached and before its names are read (#668).
    static BEFORE_READ: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn before_read(rel: &Path) {
    BEFORE_READ.with(|h| {
        if let Some(f) = h.borrow_mut().as_mut() {
            f(rel);
        }
    });
}

/// #668: a folder swapped for a link to a folder outside once the scan has reached it (before its
/// names are read, and before its subfolder is entered): nothing of the outside folder is listed.
/// Read relative to the folder's handle, the scan lists what the folder held when it was reached.
#[cfg(unix)]
#[test]
fn a_folder_swapped_for_a_link_mid_scan_lists_nothing_outside() {
    use std::os::unix::fs::symlink;
    let (_t, r) = root();
    let (_o, outside) = root();
    write(&r, "ws/s1/a", b"a");
    write(&r, "ws/s1/sub/b", b"bb");
    write(&outside, "secret/x", b"xxx");
    write(&outside, "secret/sub/y", b"yyyy");
    let (rr, out) = (r.clone(), outside.clone());
    BEFORE_READ.with(|h| {
        *h.borrow_mut() = Some(Box::new(move |rel: &Path| {
            if rel == Path::new("ws/s1") {
                std::fs::rename(rr.join("ws/s1"), out.join("held")).unwrap();
                symlink(out.join("secret"), rr.join("ws/s1")).unwrap();
            }
        }));
    });
    let got = scan_beneath(&r, None, Path::new("ws"), &BTreeSet::from([1, 3]), 100);
    BEFORE_READ.with(|h| *h.borrow_mut() = None);
    let got = got.unwrap();
    assert_eq!(paths(&got), ["ws/s1/a", "ws/s1/sub/b"]);
    assert_eq!(
        got.files[0].blake3.as_deref(),
        Some(blake3::hash(b"a").to_hex().as_str()),
        "hashed through the folder's handle, never the link"
    );
    assert_eq!(got.files[1].id.size, 2);
}

fn removed_folders(r: &Path, folders: &[&str]) -> Vec<Removed> {
    let folders: Vec<String> = folders.iter().map(|f| f.to_string()).collect();
    remove_folders_beneath(r, None, &folders).unwrap()
}

/// #668: emptied folders go, deepest first, relative to their parent's handle; a folder that is
/// not empty is refused by the system (and its parents are not tried), a path not plain is never
/// removed, and a gone folder is `Changed`.
#[test]
fn remove_folders_takes_only_empty_folders_deepest_first() {
    let (_t, r) = root();
    std::fs::create_dir_all(r.join("ws/s1/a/b")).unwrap();
    write(&r, "ws/s1/kept/x", b"x");
    std::fs::create_dir_all(r.join("ws/s1/kept/empty")).unwrap();
    let got = removed_folders(
        &r,
        &[
            "ws/s1/a/b",
            "ws/s1/a",
            "ws/s1/kept/empty",
            "ws/s1/kept",
            "ws/s1",
            "ws/s1/../s1/a",
            "ws/none",
        ],
    );
    assert_eq!(
        got,
        [
            Removed::Removed,
            Removed::Removed,
            Removed::Removed,
            Removed::Changed,
            Removed::Changed,
            Removed::Changed,
            Removed::Changed
        ]
    );
    assert!(!r.join("ws/s1/a").exists());
    assert!(r.join("ws/s1/kept/x").exists());
    // A file is no folder: never removed as one.
    assert_eq!(removed_folders(&r, &["ws/s1/kept/x"]), [Removed::Changed]);
    assert!(r.join("ws/s1/kept/x").exists());
}

/// #668: a folder swapped for a link between the file removal and the folder's, or a folder on
/// the way swapped for one: nothing outside is removed, and the link stays.
#[cfg(unix)]
#[test]
fn a_folder_swapped_for_a_link_before_its_removal_removes_nothing_outside() {
    use std::os::unix::fs::symlink;
    let (_t, r) = root();
    let (_o, outside) = root();
    std::fs::create_dir_all(r.join("ws/s1/sub")).unwrap();
    std::fs::create_dir_all(outside.join("empty")).unwrap();
    // The folder itself a link to an empty folder outside.
    std::fs::remove_dir(r.join("ws/s1/sub")).unwrap();
    symlink(outside.join("empty"), r.join("ws/s1/sub")).unwrap();
    assert_eq!(removed_folders(&r, &["ws/s1/sub"]), [Removed::Changed]);
    assert!(outside.join("empty").is_dir());
    assert!(
        std::fs::symlink_metadata(r.join("ws/s1/sub"))
            .unwrap()
            .is_symlink()
    );
    // A folder on the way a link: its empty subfolder outside stays.
    std::fs::remove_file(r.join("ws/s1/sub")).unwrap();
    std::fs::create_dir_all(outside.join("s1/sub")).unwrap();
    std::fs::remove_dir_all(r.join("ws/s1")).unwrap();
    symlink(outside.join("s1"), r.join("ws/s1")).unwrap();
    assert_eq!(removed_folders(&r, &["ws/s1/sub"]), [Removed::Changed]);
    assert!(outside.join("s1/sub").is_dir());
}

/// The Windows half of `a_folder_swapped_for_a_link_before_its_removal_removes_nothing_outside`
/// (#668): a folder, or a folder on the way, replaced by a junction to an empty folder outside is
/// never removed through it. Compile-checked on Linux; owed a Windows run (#689).
#[cfg(windows)]
#[test]
fn a_folder_swapped_for_a_junction_before_its_removal_removes_nothing_outside() {
    let junction = |at: &Path, to: &Path| {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(at)
            .arg(to)
            .output()
            .unwrap();
        assert!(
            made.status.success(),
            "{}",
            String::from_utf8_lossy(&made.stderr)
        );
    };
    let (_t, r) = root();
    let (_o, outside) = root();
    std::fs::create_dir_all(r.join("ws").join("s1")).unwrap();
    std::fs::create_dir_all(outside.join("empty")).unwrap();
    junction(&r.join("ws").join("s1").join("sub"), &outside.join("empty"));
    assert_eq!(removed_folders(&r, &["ws/s1/sub"]), [Removed::Changed]);
    assert!(outside.join("empty").is_dir());
    // A folder on the way a junction: its empty subfolder outside stays.
    std::fs::create_dir_all(outside.join("s1").join("sub")).unwrap();
    std::fs::remove_dir(r.join("ws").join("s1").join("sub")).unwrap();
    std::fs::remove_dir(r.join("ws").join("s1")).unwrap();
    junction(&r.join("ws").join("s1"), &outside.join("s1"));
    assert_eq!(removed_folders(&r, &["ws/s1/sub"]), [Removed::Changed]);
    assert!(outside.join("s1").join("sub").is_dir());
}

#[test]
fn remove_name_in_removes_only_beneath_its_folder_handle() {
    use std::ffi::OsStr;
    let (_t, r) = root();
    let at = |rel: &str, name: &str| remove_name_in(&r, Path::new(rel), OsStr::new(name));
    write(&r, "job/in/a.srt", b"a");
    assert!(at("job/in", "a.srt").unwrap());
    assert!(!r.join("job/in/a.srt").exists());
    // Nothing of that name: `false`; a name or folder that is not plain: refused.
    assert!(!at("job/in", "a.srt").unwrap());
    write(&r, "job/keep.srt", b"keep");
    assert_eq!(
        at("job/in", "../keep.srt").unwrap_err().code,
        "PATH_NOT_ALLOWED"
    );
    assert_eq!(
        at("job/in/..", "keep.srt").unwrap_err().code,
        "PATH_NOT_ALLOWED"
    );
    assert!(r.join("job/keep.srt").exists());
    // A folder of that name is refused, never removed.
    std::fs::create_dir(r.join("job/in/sub")).unwrap();
    assert!(at("job/in", "sub").is_err());
    assert!(r.join("job/in/sub").is_dir());
    #[cfg(unix)]
    {
        // A link to a file at the name is removed itself, its target kept.
        write(&r, "other/in/t.srt", b"t");
        std::os::unix::fs::symlink(r.join("other/in/t.srt"), r.join("job/in/l.srt")).unwrap();
        assert!(at("job/in", "l.srt").unwrap());
        assert!(r.join("other/in/t.srt").exists());
        // A link to a folder at the name is unlinked itself: its target and what it holds stay.
        std::os::unix::fs::symlink(r.join("other"), r.join("job/in/d")).unwrap();
        assert!(at("job/in", "d").unwrap());
        assert!(std::fs::symlink_metadata(r.join("job/in/d")).is_err());
        assert!(r.join("other/in/t.srt").exists());
        // A FIFO at the name is refused and kept (never opened, so never waited on).
        let fifo = r.join("job/in/f.srt");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        assert!(at("job/in", "f.srt").is_err());
        assert!(
            std::fs::symlink_metadata(&fifo)
                .is_ok_and(|m| std::os::unix::fs::FileTypeExt::is_fifo(&m.file_type()))
        );
        // A link at any component on the way, the folder or an ancestor, is refused: the file
        // behind it stays.
        std::os::unix::fs::symlink(r.join("other/in"), r.join("linked")).unwrap();
        assert_eq!(at("linked", "t.srt").unwrap_err().code, "PATH_NOT_ALLOWED");
        std::os::unix::fs::symlink(r.join("other"), r.join("swapped")).unwrap();
        assert_eq!(
            at("swapped/in", "t.srt").unwrap_err().code,
            "PATH_NOT_ALLOWED"
        );
        assert!(r.join("other/in/t.srt").exists());
    }
}
