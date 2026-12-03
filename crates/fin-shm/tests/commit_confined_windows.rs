//! A confined commit on Windows (plan 6E Task 14 re-checks): the folders walked are held with
//! share-checked access and without `FILE_SHARE_DELETE`, so renaming one while the commit holds
//! it fails with a sharing violation; a reparse point set in place on an empty held folder (which
//! the hold cannot stop) never takes the file outside, because the move is relative to the held
//! folder's handle and every handle is verified by its final path; a confined commit never
//! replaces a file (fail closed until plan 6E Batch G); the root must be the folder of the
//! `confine_id` given.
//!
//! **Needs a Windows run**: built and linted for `x86_64-pc-windows-gnu`, never run here (plan
//! 6E Batch G runs it on a host).

#![cfg(windows)]

use std::cell::RefCell;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use fin_core::CoreError;
use fin_shm::{CommitOptions, commit_output_with, hooks};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

const CAP: u64 = 64 << 20;
const ERROR_SHARING_VIOLATION: i32 = 32;
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
const FSCTL_DELETE_REPARSE_POINT: u32 = 0x0009_00AC;
const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;

struct Tree {
    _t: tempfile::TempDir,
    out: PathBuf,
    root: PathBuf,
    outside: PathBuf,
}

fn tree() -> Tree {
    let t = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(t.path()).unwrap();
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

fn commit(
    from: &Path,
    to: &Path,
    root: &Path,
    copy: bool,
    replace: bool,
    id: Option<(u64, u64)>,
) -> Result<(), CoreError> {
    commit_mode(from, to, root, copy, replace, id, true)
}

/// [`commit`] with the public mode named: without it, and without `copy`, the job's own file is
/// moved by its handle (`move_into`), not a copy's temporary.
fn commit_mode(
    from: &Path,
    to: &Path,
    root: &Path,
    copy: bool,
    replace: bool,
    id: Option<(u64, u64)>,
    public_mode: bool,
) -> Result<(), CoreError> {
    let opts = CommitOptions {
        copy,
        replace,
        public_mode,
        cancel: None,
        confine: Some(root),
        confine_id: id,
    };
    commit_output_with(from, to, CAP, &opts)
}

fn reason(e: &CoreError) -> &str {
    assert_eq!(e.code, "SHM_REFUSED", "{e:?}");
    e.details["reason"].as_str().unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// The folder's `(volume serial, file index)`.
fn id_of(dir: &Path) -> (u64, u64) {
    let f = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)
        .unwrap();
    // SAFETY: plain data, filled by the call.
    let mut i: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid handle and out pointer.
    assert_ne!(
        unsafe { GetFileInformationByHandle(f.as_raw_handle() as HANDLE, &mut i) },
        0
    );
    (
        u64::from(i.dwVolumeSerialNumber),
        (u64::from(i.nFileIndexHigh) << 32) | u64::from(i.nFileIndexLow),
    )
}

/// Sets a mount point to `target` in place on the empty folder `dir` (`FSCTL_SET_REPARSE_POINT`,
/// the folder opened for writing through the hold's `FILE_SHARE_WRITE`); `false` when refused.
fn mount_in_place(dir: &Path, target: &Path) -> bool {
    let Ok(f) = std::fs::OpenOptions::new()
        .write(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)
    else {
        return false;
    };
    // A canonical path is verbatim (`\\?\C:\…`); a mount point names `\??\C:\…`.
    let plain = target.to_string_lossy();
    let plain = plain.strip_prefix(r"\\?\").unwrap_or(&plain).to_owned();
    let sub: Vec<u16> = std::ffi::OsString::from(format!(r"\??\{plain}"))
        .encode_wide()
        .collect();
    let print: Vec<u16> = std::ffi::OsString::from(plain).encode_wide().collect();
    // REPARSE_DATA_BUFFER (mount point): tag, length, reserved, then the path buffer header and
    // the substitute and print names, each NUL-terminated.
    let (sl, pl) = (sub.len() * 2, print.len() * 2);
    let path_bytes = sl + 2 + pl + 2;
    let mut data: Vec<u8> = Vec::new();
    data.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    data.extend_from_slice(&((8 + path_bytes) as u16).to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    for v in [0u16, sl as u16, (sl + 2) as u16, pl as u16] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    for w in sub
        .iter()
        .chain([0u16].iter())
        .chain(print.iter())
        .chain([0u16].iter())
    {
        data.extend_from_slice(&w.to_le_bytes());
    }
    let mut ret = 0u32;
    // SAFETY: a valid handle; `data` is a REPARSE_DATA_BUFFER of its length.
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle() as HANDLE,
            FSCTL_SET_REPARSE_POINT,
            data.as_ptr().cast(),
            data.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        )
    };
    ok != 0
}

/// Removes the mount point `mount_in_place` set (`FSCTL_DELETE_REPARSE_POINT`), so the folder's
/// own contents can be read again.
fn unmount(dir: &Path) {
    let f = std::fs::OpenOptions::new()
        .write(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)
        .unwrap();
    let mut data: Vec<u8> = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    data.extend_from_slice(&[0, 0, 0, 0]);
    let mut ret = 0u32;
    // SAFETY: a valid handle; `data` is a REPARSE_DATA_BUFFER header of its length.
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle() as HANDLE,
            FSCTL_DELETE_REPARSE_POINT,
            data.as_ptr().cast(),
            data.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(ok, 0, "the mount point is removed");
}

#[test]
fn a_commit_into_missing_folders_makes_them_and_moves_into_them() {
    // The folders made are held without `DELETE` by the move, so its own open of them succeeds.
    for copy in [false, true] {
        let t = tree();
        let from = output(&t);
        let to = t.root.join("cuts").join("new").join("deeper").join("e.mp4");
        commit(&from, &to, &t.root, copy, false, None).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"frames", "copy {copy}");
        assert_eq!(
            names(to.parent().unwrap()),
            ["e.mp4"],
            "no temporary left (copy {copy})"
        );
        assert!(!from.exists(), "the job's output is gone (copy {copy})");
    }
}

/// Without the public mode or `copy`, the job's own file moves by its handle relative to the held
/// folder (`move_into`, the call that failed with error 87 on Windows 11 build 26300, #489).
#[test]
fn a_private_commit_moves_the_jobs_file_by_its_handle() {
    let t = tree();
    let from = output(&t);
    let to = t.root.join("cuts").join("own.mp4");
    commit_mode(&from, &to, &t.root, false, false, None, false).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"frames");
    assert_eq!(names(to.parent().unwrap()), ["own.mp4"], "no temporary");
    assert!(!from.exists(), "the job's output moved");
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
        commit(
            &from,
            &t.root.join("cuts").join("e.mp4"),
            &t.root,
            copy,
            false,
            None,
        )
        .unwrap();
        let rename = seen.borrow_mut().take().expect("the hook ran");
        match rename {
            // The hold stops it: the file lands where it was walked.
            Err(e) => {
                assert_eq!(
                    e.raw_os_error(),
                    Some(ERROR_SHARING_VIOLATION),
                    "copy {copy}"
                );
                assert_eq!(
                    std::fs::read(t.root.join("cuts").join("e.mp4")).unwrap(),
                    b"frames"
                );
            }
            // Had it not: the move is relative to the held folder, now `cuts2`, still inside.
            Ok(()) => {
                assert_eq!(
                    std::fs::read(t.root.join("cuts2").join("e.mp4")).unwrap(),
                    b"frames",
                    "copy {copy}"
                );
            }
        }
        assert!(
            names(&t.outside).is_empty(),
            "nothing outside (copy {copy})"
        );
    }
}

#[test]
fn a_mount_point_set_in_place_on_a_held_folder_never_takes_the_file_outside() {
    for (copy, replace) in [(false, false), (true, false), (false, true), (true, true)] {
        let t = tree();
        let from = output(&t);
        // A file of the same name outside, which a replace through the mount point would destroy.
        std::fs::write(t.outside.join("e.mp4"), b"someone else's").unwrap();
        let mounted: Rc<RefCell<bool>> = Rc::default();
        let (cuts, outside, done) = (t.root.join("cuts"), t.outside.clone(), Rc::clone(&mounted));
        hooks::after_confined_walk(move || *done.borrow_mut() = mount_in_place(&cuts, &outside));
        let result = commit(
            &from,
            &t.root.join("cuts").join("e.mp4"),
            &t.root,
            copy,
            replace,
            None,
        );
        let what = format!(
            "copy {copy}, replace {replace}, mounted {}",
            mounted.borrow()
        );
        assert!(
            *mounted.borrow(),
            "mount point must be installed on cuts ({what})"
        );
        assert_eq!(names(&t.outside), ["e.mp4"], "{what}");
        assert_eq!(
            std::fs::read(t.outside.join("e.mp4")).unwrap(),
            b"someone else's",
            "{what}"
        );
        match &result {
            Err(e) => assert!(
                ["escapes", "replaceUnsupported", "exists", "io"].contains(&reason(e)),
                "{what}: {e:?}"
            ),
            // Committed: the file is in the held folder itself, under `cuts`, not where the mount
            // point leads.
            Ok(()) => {
                unmount(&t.root.join("cuts"));
                assert_eq!(
                    std::fs::read(t.root.join("cuts").join("e.mp4")).unwrap(),
                    b"frames",
                    "{what}"
                );
            }
        }
    }
}

#[test]
fn a_mount_point_set_in_place_never_creates_subfolder_or_temp_outside() {
    let t = tree();
    let from = output(&t);
    let mounted: Rc<RefCell<bool>> = Rc::default();
    let (cuts, outside, done) = (t.root.join("cuts"), t.outside.clone(), Rc::clone(&mounted));
    // `cuts` (depth 1) is held and still empty: the mount point goes on it before the walk makes
    // `newsub` in it, relative to the held handle.
    hooks::after_confined_hold(1, move || {
        *done.borrow_mut() = mount_in_place(&cuts, &outside);
    });
    let result = commit(
        &from,
        &t.root.join("cuts").join("newsub").join("e.mp4"),
        &t.root,
        true,
        false,
        None,
    );
    assert!(
        *mounted.borrow(),
        "mount point must be installed on cuts for subfolder test"
    );
    assert!(
        names(&t.outside).is_empty(),
        "no subfolder or temp created in outside: {:?}",
        names(&t.outside)
    );
    if result.is_ok() {
        unmount(&t.root.join("cuts"));
        assert_eq!(
            std::fs::read(t.root.join("cuts").join("newsub").join("e.mp4")).unwrap(),
            b"frames"
        );
    }
}

#[test]
fn ancestor_moved_and_linked_preserving_root_id_is_refused() {
    let t = tree();
    let from = output(&t);
    let deliver = t.root.join("deliver");
    let sub = deliver.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let sub_id = id_of(&sub);
    let moved = t.outside.join("deliver");
    std::fs::rename(&deliver, &moved).unwrap();
    std::fs::create_dir(&deliver).unwrap();
    assert!(
        mount_in_place(&deliver, &moved),
        "junction must be installed at deliver"
    );
    let e = commit(&from, &sub.join("e.mp4"), &sub, true, false, Some(sub_id)).unwrap_err();
    assert_eq!(reason(&e), "escapes", "{e:?}");
    assert!(names(&moved.join("sub")).is_empty());
    assert!(from.exists());
    unmount(&deliver);
}

#[test]
fn a_confined_commit_never_replaces_on_windows() {
    for copy in [false, true] {
        let t = tree();
        let from = output(&t);
        std::fs::write(t.root.join("cuts").join("e.mp4"), b"old").unwrap();
        // Without replace: refused `exists`; asked to replace: refused `replaceUnsupported`
        // (fail closed until plan 6E Batch G). The existing file and the job's output stay.
        for (replace, want) in [(false, "exists"), (true, "replaceUnsupported")] {
            let e = commit(
                &from,
                &t.root.join("cuts").join("e.mp4"),
                &t.root,
                copy,
                replace,
                None,
            )
            .unwrap_err();
            assert_eq!(reason(&e), want, "copy {copy}, replace {replace}");
            assert_eq!(
                std::fs::read(t.root.join("cuts").join("e.mp4")).unwrap(),
                b"old"
            );
            assert_eq!(
                names(&t.root.join("cuts")),
                ["e.mp4"],
                "no temporary left (copy {copy}, replace {replace})"
            );
            assert!(from.exists(), "copy {copy}, replace {replace}");
        }
    }
    // Asked to replace with nothing there: committed.
    let t = tree();
    let from = output(&t);
    commit(
        &from,
        &t.root.join("cuts").join("new.mp4"),
        &t.root,
        false,
        true,
        None,
    )
    .unwrap();
    assert_eq!(
        std::fs::read(t.root.join("cuts").join("new.mp4")).unwrap(),
        b"frames"
    );
}

#[test]
fn the_root_must_be_the_folder_of_the_id_given() {
    let t = tree();
    let from = output(&t);
    let wrong = id_of(&t.outside);
    let e = commit(
        &from,
        &t.root.join("cuts").join("e.mp4"),
        &t.root,
        false,
        false,
        Some(wrong),
    )
    .unwrap_err();
    assert_eq!(reason(&e), "escapes");
    assert!(from.exists());
    // A missing root when `confine_id` was recorded at check time is `escapes`, not `missing`.
    let gone = t.root.join("gone");
    let e = commit(
        &from,
        &gone.join("e.mp4"),
        &gone,
        false,
        false,
        Some(id_of(&t.root)),
    )
    .unwrap_err();
    assert_eq!(reason(&e), "escapes");
    assert!(from.exists());
    // Node's bigint stat may report 64-bit volume serials: the low 32 bits match Windows'.
    let (dev, ino) = id_of(&t.root);
    let dev64 = dev | (0x1234_5678u64 << 32);
    commit(
        &from,
        &t.root.join("cuts").join("e.mp4"),
        &t.root,
        false,
        false,
        Some((dev64, ino)),
    )
    .unwrap();
    assert_eq!(
        std::fs::read(t.root.join("cuts").join("e.mp4")).unwrap(),
        b"frames"
    );
}

/// A person's export as `media.render` commits it (#1057): a plain file the caller wrote (not one
/// `create_output` made) committed confined into a plain folder that exists, with the root's
/// recorded identity; the source and the destination each in the temporary folder or outside it
/// (the build's own scratch folder, on the checkout's volume), by a move and by a copy, with the
/// root the destination's folder or its parent. Every case must land; the failures are listed
/// together, each with its error, so one run shows which combinations a host refuses.
#[test]
fn a_plain_file_commits_confined_into_existing_plain_folders() {
    let temp = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let bases = [
        ("temp", std::fs::canonicalize(temp.path()).unwrap()),
        ("outside", std::fs::canonicalize(scratch.path()).unwrap()),
    ];
    let mut failed: Vec<String> = Vec::new();
    let mut n = 0;
    for (src_at, src_base) in &bases {
        for (dest_at, dest_base) in &bases {
            for copy in [false, true] {
                for public_mode in [false, true] {
                    for root_is_parent in [false, true] {
                        n += 1;
                        let case = format!(
                            "source {src_at}, destination {dest_at}, copy {copy}, public {public_mode}, root {}",
                            if root_is_parent { "parent" } else { "folder" }
                        );
                        let from = src_base.join(format!("src-{n}.bin"));
                        std::fs::write(&from, b"frames").unwrap();
                        let parent = dest_base.join(format!("dest-{n}"));
                        let dir = parent.join("exports");
                        std::fs::create_dir_all(&dir).unwrap();
                        let root = if root_is_parent { &parent } else { &dir };
                        let to = dir.join("a.bin");
                        let opts = CommitOptions {
                            copy,
                            replace: false,
                            public_mode,
                            cancel: None,
                            confine: Some(root),
                            confine_id: Some(id_of(root)),
                        };
                        match commit_output_with(&from, &to, CAP, &opts) {
                            Ok(()) => match std::fs::read(&to) {
                                Ok(b) if b == b"frames" => {}
                                other => failed.push(format!("{case}: landed as {other:?}")),
                            },
                            Err(e) => failed.push(format!("{case}: {e:?}")),
                        }
                        if names(&dir).len() > 1 {
                            failed.push(format!("{case}: left {:?}", names(&dir)));
                        }
                    }
                }
            }
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {n} cases failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}
