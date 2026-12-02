//! A confined commit on Windows (plan 6E Task 14 review; #1057):
//!
//! - **The hold.** `root` is reached from the volume root one segment at a time via
//!   `NtCreateFile(RootDirectory, OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
//!   FILE_OPEN_REPARSE_POINT)` (so neither `root` nor any moved-and-linked ancestor of `root` is
//!   followed), then every folder below `root` to `to`'s parent is opened or created strictly
//!   relative to its parent handle (`FILE_OPEN` / `FILE_CREATE`, never by-path `CreateDirectoryW`).
//!   Each held folder requests `FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE` (no
//!   `FILE_LIST_DIRECTORY`, so search-only folders stay traversable) and shares
//!   `FILE_SHARE_READ | FILE_SHARE_WRITE` without `FILE_SHARE_DELETE`: `FILE_TRAVERSE` is
//!   share-checked by Windows, so no held folder can be renamed or deleted while the commit runs.
//! - **No by-path creation or cleanup.** Even if an empty held folder has a mount point set in
//!   place (`FSCTL_SET_REPARSE_POINT`), subfolder creation and temporary creation use
//!   `NtCreateFile` relative to the held handle with `OBJ_DONT_REPARSE` and never create entries
//!   in the mount point's target. Every handle is also checked against `GetFinalPathNameByHandleW`
//!   as a defense-in-depth backstop; any cleanup deletes strictly through open handles
//!   (`FileDispositionInfoEx` / `FileDispositionInfo`), never by path.
//! - **The move is relative to the held folder's handle** (`FILE_RENAME_INFORMATION.RootDirectory`
//!   via `NtSetInformationFile`, bare name). Replacing commits (`plan.replace`) always take the
//!   copy path so the temporary is created and verified inside the held folder (making it
//!   non-empty before `NtSetInformationFile` runs); agent exports on Windows keep `noReplace: true`
//!   at the `finisherd` layer until Batch G validates agent replacement on a host.

use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Component, Path};

use windows_sys::Wdk::Storage::FileSystem::{FILE_CREATE, FILE_NON_DIRECTORY_FILE, FILE_OPEN};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, ERROR_NOT_SAME_DEVICE, GENERIC_WRITE, HANDLE,
};
use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_READ_ATTRIBUTES};

use super::confined_nt::{
    DIR_ALL_SHARE, DIR_HOLD_SHARE, DIR_OPTS, DIR_TRAVERSE, below, child_of, delete_now, escapes,
    is_missing, nt_create_rel, same_path, shown, walk_root,
};
use super::{Opened, Plan, copy_exact, final_path, info, temp_name};
use crate::checks::{Fail, Kind, Reason, check_file};

/// `f` with what became of something the commit made: removed, or where it may remain.
fn with_removal(f: Fail, h: &impl AsRawHandle, what: &str, at: &str) -> Fail {
    let note = match delete_now(h) {
        Ok(()) => format!("; {what} was removed"),
        Err(e) => format!("; {what} could not be removed ({e}); it may remain at {at}"),
    };
    Fail {
        message: format!("{}{note}", f.message),
        ..f
    }
}

/// An escape found after something was made outside: removed by handle, or reported where it may
/// remain.
fn escaped_and_removed(h: &impl AsRawHandle, what: &str, at: &str) -> Fail {
    match delete_now(h) {
        Ok(()) => escapes(format!(
            "{what} landed outside the folder the commit is confined to ({at}); it was removed"
        )),
        Err(e) => escapes(format!(
            "{what} landed outside the folder the commit is confined to and could not be removed ({e}); it may remain at {at}"
        )),
    }
}

/// Removes an empty folder newly created below `parent` strictly relative to `parent`'s handle
/// (never by path).
fn remove_made_rel(f: Fail, parent: &OwnedHandle, seg: &[u16]) -> Fail {
    let note = match nt_create_rel(
        parent,
        seg,
        DELETE | FILE_READ_ATTRIBUTES,
        DIR_ALL_SHARE,
        FILE_OPEN,
        DIR_OPTS,
    )
    .and_then(|h| delete_now(&h).map_err(Fail::io))
    {
        Ok(()) => "; the folder made there was removed".to_owned(),
        Err(e) => format!(
            "; the folder made there could not be removed ({}); it may remain at {}",
            e.message,
            shown(seg)
        ),
    };
    Fail {
        message: format!("{}{note}", f.message),
        ..f
    }
}

/// The backstop after the move: the file behind `file` must sit below `root`; any failure to show
/// it is an escape and the file is deleted through its handle.
fn backstop(file: &File, root: &[u16], to: &Path) -> Result<(), Fail> {
    match final_path(file) {
        Ok(f) if below(&f, root) => Ok(()),
        Ok(f) => Err(escaped_and_removed(file, "the file", &shown(&f))),
        Err(_) => Err(escaped_and_removed(
            file,
            "the file",
            &to.display().to_string(),
        )),
    }
}

/// The held folders, root first, with the root's and the last folder's final paths.
struct Held {
    folders: Vec<OwnedHandle>,
    root_path: Vec<u16>,
    last_path: Vec<u16>,
}

/// Opens `seg` relative to `parent` with the hold's access and share; when missing, creates it
/// relative to `parent` (`FILE_CREATE`, never by path). Answers `(handle, made)`.
fn open_or_make_rel(parent: &OwnedHandle, seg: &[u16]) -> Result<(OwnedHandle, bool), Fail> {
    match nt_create_rel(
        parent,
        seg,
        DIR_TRAVERSE,
        DIR_HOLD_SHARE,
        FILE_OPEN,
        DIR_OPTS,
    ) {
        Err(f) if is_missing(&f) => {}
        other => return other.map(|h| (h, false)),
    }
    match nt_create_rel(
        parent,
        seg,
        DIR_TRAVERSE,
        DIR_HOLD_SHARE,
        FILE_CREATE,
        DIR_OPTS,
    ) {
        Ok(h) => Ok((h, true)),
        Err(f)
            if matches!(
                f.cause.as_ref().and_then(io::Error::raw_os_error),
                Some(c) if c == ERROR_ALREADY_EXISTS as i32 || c == ERROR_FILE_EXISTS as i32
            ) =>
        {
            nt_create_rel(
                parent,
                seg,
                DIR_TRAVERSE,
                DIR_HOLD_SHARE,
                FILE_OPEN,
                DIR_OPTS,
            )
            .map(|h| (h, false))
        }
        Err(f) => Err(f),
    }
}

/// Walks from the volume root to `root` (verifying `root_id` and refusing any link on the way),
/// then opens or makes each subfolder from `root` to `to`'s parent relative to its parent handle.
fn hold(root: &Path, root_id: Option<(u64, u64)>, to: &Path) -> Result<Held, Fail> {
    let dir = to.parent().ok_or_else(|| {
        Fail::new(
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        )
    })?;
    let rel = dir.strip_prefix(root).map_err(|_| {
        escapes("the destination is not inside the folder the commit is confined to")
    })?;
    let mut segs: Vec<Vec<u16>> = Vec::new();
    for c in rel.components() {
        let Component::Normal(seg) = c else {
            return Err(escapes(
                "the destination's folder has a `.` or `..` segment",
            ));
        };
        segs.push(seg.encode_wide().collect());
    }
    let (root_h, root_path) = walk_root(root, root_id, DIR_TRAVERSE, DIR_HOLD_SHARE)?;
    let mut folders: Vec<OwnedHandle> = Vec::with_capacity(1 + segs.len());
    let mut prev = root_path.clone();
    folders.push(root_h);
    for seg in segs {
        let parent = folders
            .last()
            .ok_or_else(|| escapes("no parent folder was held"))?;
        let (opened, made) = open_or_make_rel(parent, &seg)?;
        let checked = (|| -> Result<Vec<u16>, Fail> {
            match info(&opened)?.kind {
                Kind::Dir => {}
                Kind::Link => {
                    return Err(escapes(format!(
                        "the folder `{}` on the way to the destination is a reparse point",
                        shown(&seg)
                    )));
                }
                _ => {
                    return Err(Fail::new(
                        Reason::NotRegular,
                        format!(
                            "`{}` on the way to the destination is not a folder",
                            shown(&seg)
                        ),
                    ));
                }
            }
            let here = final_path(&opened)?;
            if !same_path(&child_of(&prev, &seg), &here) {
                return Err(escapes(format!(
                    "the folder `{}` on the way to the destination is not where it was walked",
                    shown(&here)
                )));
            }
            Ok(here)
        })();
        let here = match checked {
            Ok(here) => here,
            Err(f) if made => {
                drop(opened);
                return Err(remove_made_rel(f, parent, &seg));
            }
            Err(f) => return Err(f),
        };
        prev = here;
        folders.push(opened);
    }
    Ok(Held {
        folders,
        root_path,
        last_path: prev,
    })
}

/// Moves the file behind `h` to `name` in the held folder `dir`, relative to its handle.
fn move_into(h: &File, dir: &OwnedHandle, name: &[u16], replace: bool) -> Result<(), io::Error> {
    super::rename_relative(h, dir.as_raw_handle() as HANDLE, name, replace)
}

/// A refused move: `Exists` when the commit does not replace and a file is there, else the OS's.
fn move_refusal(e: io::Error, plan: &Plan) -> Fail {
    let exists = matches!(
        e.raw_os_error(),
        Some(c) if c == ERROR_ALREADY_EXISTS as i32 || c == ERROR_FILE_EXISTS as i32
    );
    if exists && !plan.replace {
        Fail::new(
            Reason::Exists,
            "the destination exists and the commit does not replace it",
        )
    } else {
        Fail::io(e)
    }
}

pub(super) fn commit(
    src: &Opened,
    root: &Path,
    to: &Path,
    cap: u64,
    plan: &Plan,
) -> Result<(), Fail> {
    let held = hold(root, plan.confine_id, to)?;
    crate::hooks::run_after_confined_walk();
    let dir = held
        .folders
        .last()
        .ok_or_else(|| escapes("no folder was held"))?;
    let name: Vec<u16> = to
        .file_name()
        .ok_or_else(|| Fail::new(Reason::NotAbsolute, "the destination needs a name"))?
        .encode_wide()
        .collect();
    if !plan.copy && !plan.replace {
        match move_into(&src.file, dir, &name, false) {
            Ok(()) => {
                backstop(&src.file, &held.root_path, to)?;
                let verdict = info(&src.file).and_then(|now| check_file(&now, cap));
                if verdict.is_err() {
                    let _ = delete_now(&src.file);
                }
                return verdict;
            }
            Err(e) if e.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE as i32) => {}
            Err(e) => return Err(move_refusal(e, plan)),
        }
    }
    plan.check_cancel()?;
    // Create the temporary strictly relative to the held folder's handle (`OBJ_DONT_REPARSE`,
    // `FILE_OPEN_REPARSE_POINT`, sharing nothing), never by path.
    let tmp_name: Vec<u16> = temp_name(to.file_name().unwrap_or_default())
        .encode_wide()
        .collect();
    let mut out = File::from(nt_create_rel(
        dir,
        &tmp_name,
        GENERIC_WRITE | DELETE | FILE_READ_ATTRIBUTES,
        0,
        FILE_CREATE,
        FILE_NON_DIRECTORY_FILE,
    )?);
    let expected_tmp = child_of(&held.last_path, &tmp_name);
    match final_path(&out) {
        Ok(p) if same_path(&expected_tmp, &p) => {}
        Ok(p) => {
            return Err(escaped_and_removed(
                &out,
                "the copy's temporary",
                &shown(&p),
            ));
        }
        Err(_) => {
            return Err(escaped_and_removed(
                &out,
                "the copy's temporary",
                &shown(&expected_tmp),
            ));
        }
    }
    let done = copy_exact(&src.file, src.facts.size, &mut out, plan)
        .and_then(|()| crate::sync::sync_file(&out).map_err(Fail::io))
        .and_then(|()| {
            move_into(&out, dir, &name, plan.replace).map_err(|e| move_refusal(e, plan))
        });
    if let Err(f) = done {
        return Err(with_removal(
            f,
            &out,
            "the copy's temporary",
            &shown(&expected_tmp),
        ));
    }
    backstop(&out, &held.root_path, to)?;
    drop(out);
    // The source was opened with `DELETE` for this (`Mode::CopyOut`). A failure leaves the job's
    // output beside a committed export, which the caller's rerun removes (Decision 16): not an
    // error of the commit.
    let _ = delete_now(&src.file);
    Ok(())
}
