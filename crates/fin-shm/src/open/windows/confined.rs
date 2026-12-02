//! A confined commit on Windows (plan 6E Task 14 review: an agent's export). **Never run on
//! Windows yet** (compiled and linted only; plan 6E Batch G runs it on a host).
//!
//! - **The hold.** `root`, then every folder from it to the destination's, is opened with
//!   `FILE_FLAG_OPEN_REPARSE_POINT` (a junction or symlink is seen, never followed: `Escapes`)
//!   with traverse and list access and without `FILE_SHARE_DELETE`. That access is share-checked
//!   (attribute access alone is not), so while the commit runs none of those folders can be
//!   renamed or deleted. The hold must share `FILE_SHARE_WRITE` (files are made in them), so it
//!   does **not** stop another process setting a reparse point in place on an empty held folder
//!   (`FSCTL_SET_REPARSE_POINT`): nothing below relies on a path through a held folder.
//! - **Every handle is verified by its final path** (`GetFinalPathNameByHandleW`): each folder's
//!   must be its parent's plus its name, the temporary's its folder's plus its name, before
//!   anything is written (a folder or temporary made by path through a reparse point set in place
//!   is refused `Escapes` and removed). A folder the commit makes is opened, like every held
//!   folder, with exactly the hold's access and share and never with `DELETE` (a `DELETE` handle
//!   beside the hold, which does not share delete, would make the hold's and the move's own opens
//!   fail); on a refusal its handle is closed and it is removed by path (`RemoveDirectoryW`, an
//!   empty folder only; through a reparse point set in place, the empty folder made where it
//!   leads), best effort, and the error says whether it was.
//! - **Removal** of a file (the moved file, the temporary) is by its handle:
//!   `FileDispositionInfoEx` (delete, POSIX semantics, ignore read-only), falling back to
//!   `FileDispositionInfo` where the volume does not take it (FAT32, exFAT, some SMB); a removal
//!   that fails is reported with where the file may remain.
//! - **The move is relative to the held folder's handle** (`FILE_RENAME_INFO.RootDirectory`, the
//!   bare name), for the job's file and for the copy's temporary (moved by its own handle, which
//!   shares nothing), and **never replaces**: a confined commit asked to replace is refused
//!   `ReplaceUnsupported` when a file is there (fail closed until Batch G).
//! - **The backstop**: after the move the file's final path must sit below the root's; any
//!   failure to show that counts as an escape and the file is deleted
//!   (`FileDispositionInfoEx`: delete, POSIX semantics, ignoring the read-only attribute); a
//!   delete that fails is reported with where the file may remain.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Component, Path};

use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER,
    ERROR_NOT_SAME_DEVICE, ERROR_NOT_SUPPORTED, ERROR_PATH_NOT_FOUND, GENERIC_WRITE, HANDLE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateDirectoryW, DELETE, FILE_ATTRIBUTE_NORMAL, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE, FileDispositionInfo, FileDispositionInfoEx,
    OPEN_EXISTING, RemoveDirectoryW, SetFileInformationByHandle,
};

use super::{
    Opened, Plan, copy_exact, create_file, final_path, info, join, split, temp_name, wide,
};
use crate::checks::{Fail, Kind, Reason, check_file};

const SEP: u16 = b'\\' as u16;

fn escapes(m: impl Into<String>) -> Fail {
    Fail::new(Reason::Escapes, m)
}

/// `parent`'s final path plus `\` and `name`, exactly (no folding, no lossy conversion).
fn child_of(parent: &[u16], name: &[u16]) -> Vec<u16> {
    let mut v = parent.strip_suffix(&[SEP]).unwrap_or(parent).to_vec();
    v.push(SEP);
    v.extend_from_slice(name);
    v
}

/// Whether the final path `file` is below the final path `root`: `root` as an exact prefix,
/// then a separator (no folding, no lossy conversion).
fn below(file: &[u16], root: &[u16]) -> bool {
    let root = root.strip_suffix(&[SEP]).unwrap_or(root);
    file.len() > root.len() + 1 && file.starts_with(root) && file[root.len()] == SEP
}

fn shown(w: &[u16]) -> String {
    OsString::from_wide(w).to_string_lossy().into_owned()
}

/// Deletes the file behind `h` (opened with `DELETE`): at once with POSIX
/// semantics, ignoring the read-only attribute (`FileDispositionInfoEx`); where the volume does
/// not take that (`ERROR_INVALID_PARAMETER`, `ERROR_NOT_SUPPORTED`: FAT32, exFAT, some SMB), the
/// plain `FileDispositionInfo` (gone when its last handle closes), as Rust's std does. The
/// result is the OS's.
fn delete_now(h: &impl AsRawHandle) -> io::Result<()> {
    let raw = h.as_raw_handle() as HANDLE;
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE
            | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS
            | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    };
    // SAFETY: a valid handle and a FILE_DISPOSITION_INFO_EX of its size.
    let ok = unsafe {
        SetFileInformationByHandle(
            raw,
            FileDispositionInfoEx,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
        )
    };
    if ok != 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    let unsupported = matches!(
        e.raw_os_error(),
        Some(c) if c == ERROR_INVALID_PARAMETER as i32 || c == ERROR_NOT_SUPPORTED as i32
    );
    if !unsupported {
        return Err(e);
    }
    let plain = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: a valid handle and a FILE_DISPOSITION_INFO of its size.
    let ok = unsafe {
        SetFileInformationByHandle(
            raw,
            FileDispositionInfo,
            (&raw const plain).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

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

/// An escape found after something was made outside: removed, or reported where it may remain.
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

/// The backstop after the move: the file behind `file` must be shown to sit below `root`; any
/// failure to show it (a final path that cannot be read included) is an escape and the file is
/// deleted.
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

/// `root`, then each folder from it to `to`'s (module docs: the hold, the final-path checks).
/// A missing folder is made below its held parent and, if its final path is not the parent's
/// plus its name, removed and refused. A destination not below `root`, or a `root` that is not
/// the folder `root_id` names, is `Escapes`.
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
    let (volume, segments) = split(root)?;
    let mut cur = volume;
    for s in &segments {
        cur = join(&cur, s);
    }
    let mut steps = vec![None];
    for c in rel.components() {
        let Component::Normal(seg) = c else {
            return Err(escapes(
                "the destination's folder has a `.` or `..` segment",
            ));
        };
        steps.push(Some(seg.encode_wide().collect::<Vec<u16>>()));
    }
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    // Not attribute access alone: Windows checks share modes only for data and delete access.
    let access = FILE_TRAVERSE | FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES;
    let mut folders: Vec<OwnedHandle> = Vec::with_capacity(steps.len());
    let mut prev: Option<Vec<u16>> = None;
    let mut root_path = Vec::new();
    for step in steps {
        if let Some(seg) = &step {
            cur = join(&cur, seg);
        }
        let (opened, made) = open_or_make(&cur, step.is_some(), access, share, flags)?;
        let first = folders.is_empty();
        let checked = (|| -> Result<Vec<u16>, Fail> {
            let facts = info(&opened)?;
            if first && root_id.is_some_and(|id| id != facts.id) {
                return Err(escapes(
                    "the folder the commit is confined to is not the one that was checked",
                ));
            }
            match facts.kind {
                Kind::Dir => {}
                Kind::Link => {
                    return Err(escapes(format!(
                        "the folder `{}` on the way to the destination is a reparse point",
                        shown(&cur)
                    )));
                }
                _ => {
                    return Err(Fail::new(
                        Reason::NotRegular,
                        format!(
                            "`{}` on the way to the destination is not a folder",
                            shown(&cur)
                        ),
                    ));
                }
            }
            let here = final_path(&opened)?;
            if let (Some(p), Some(seg)) = (&prev, &step)
                && here != child_of(p, seg)
            {
                return Err(escapes(format!(
                    "the folder `{}` on the way to the destination is not where it was walked",
                    shown(&here)
                )));
            }
            Ok(here)
        })();
        let here = match checked {
            Ok(here) => here,
            // A folder made here and refused: its handle closed, then removed by path.
            Err(f) if made => {
                drop(opened);
                return Err(remove_made(f, &cur));
            }
            Err(f) => return Err(f),
        };
        if folders.is_empty() {
            root_path = here.clone();
        }
        prev = Some(here);
        folders.push(opened);
    }
    let last_path = prev.unwrap_or_default();
    Ok(Held {
        folders,
        root_path,
        last_path,
    })
}

/// `f` after removing the folder `cur` the commit made (no handle of the commit is open on it):
/// by path, best effort. `RemoveDirectoryW` removes only an empty folder; made through a reparse
/// point set in place, it removes the empty folder made where that leads. The error says whether
/// the folder was removed.
fn remove_made(f: Fail, cur: &[u16]) -> Fail {
    let p = wide(cur);
    // SAFETY: a NUL-terminated wide string.
    let note = if unsafe { RemoveDirectoryW(p.as_ptr()) } != 0 {
        "; the folder made there was removed".to_owned()
    } else {
        let e = io::Error::last_os_error();
        format!(
            "; the folder made there could not be removed ({e}); it may remain at {}",
            shown(cur)
        )
    };
    Fail {
        message: format!("{}{note}", f.message),
        ..f
    }
}

/// Opens the folder `cur` for the hold, with exactly the hold's access and share (never
/// `DELETE`: a handle with it beside the hold, which does not share delete, would refuse the
/// hold's own opens and the move's); when it is missing and `may_make`, makes it first (by path:
/// [`hold`] checks where it landed). Answers whether it was made; a folder made whose open fails
/// is removed by path ([`remove_made`]).
fn open_or_make(
    cur: &[u16],
    may_make: bool,
    access: u32,
    share: u32,
    flags: u32,
) -> Result<(OwnedHandle, bool), Fail> {
    let missing = |f: &Fail| {
        matches!(
            f.cause.as_ref().and_then(io::Error::raw_os_error),
            Some(c) if c == ERROR_FILE_NOT_FOUND as i32 || c == ERROR_PATH_NOT_FOUND as i32
        )
    };
    match create_file(cur, access, share, OPEN_EXISTING, flags) {
        Err(f) if may_make && missing(&f) => {}
        other => return other.map(|h| (h, false)),
    }
    let p = wide(cur);
    // SAFETY: a NUL-terminated wide string; default security attributes.
    if unsafe { CreateDirectoryW(p.as_ptr(), std::ptr::null()) } == 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
            return Err(Fail::io(e));
        }
        return create_file(cur, access, share, OPEN_EXISTING, flags).map(|h| (h, false));
    }
    create_file(cur, access, share, OPEN_EXISTING, flags)
        .map(|h| (h, true))
        .map_err(|f| remove_made(f, cur))
}

/// Moves the file behind `h` to `name` in the held folder `dir`, relative to its handle and
/// never replacing ([`move_refusal`] names an existing file).
fn move_into(h: &File, dir: &OwnedHandle, name: &[u16]) -> Result<(), io::Error> {
    super::rename_relative(h, dir.as_raw_handle() as HANDLE, name, false)
}

/// A refused move: `ReplaceUnsupported` when the commit was asked to replace and a file is there
/// (fail closed until Batch G), `Exists` when it was not, else the OS's error.
fn move_refusal(e: io::Error, plan: &Plan) -> Fail {
    let exists = matches!(
        e.raw_os_error(),
        Some(c) if c == ERROR_ALREADY_EXISTS as i32 || c == ERROR_FILE_EXISTS as i32
    );
    match (exists, plan.replace) {
        (true, true) => Fail::new(
            Reason::ReplaceUnsupported,
            "a confined export does not replace a file on Windows yet; remove the existing file or export under a new name",
        ),
        (true, false) => Fail::new(
            Reason::Exists,
            "the destination exists and the commit does not replace it",
        ),
        _ => Fail::io(e),
    }
}

pub(super) fn commit(
    src: &Opened,
    root: &Path,
    to: &Path,
    cap: u64,
    plan: &Plan,
) -> Result<(u64, u64), Fail> {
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
    if !plan.copy {
        match move_into(&src.file, dir, &name) {
            Ok(()) => {
                backstop(&src.file, &held.root_path, to)?;
                let verdict = info(&src.file).and_then(|now| check_file(&now, cap));
                if verdict.is_err() {
                    let _ = delete_now(&src.file);
                }
                return verdict.map(|()| src.facts.id);
            }
            Err(e) if e.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE as i32) => {}
            Err(e) => return Err(move_refusal(e, plan)),
        }
    }
    plan.check_cancel()?;
    // The temporary: made by path in the held folder, shared with nothing, verified by its final
    // path before a byte is written, then moved by its own handle relative to the held folder.
    let tmp_name: Vec<u16> = temp_name(to.file_name().unwrap_or_default())
        .encode_wide()
        .collect();
    let tmp_path = join(
        &split(to.parent().unwrap_or(to))
            .map(|(v, segs)| segs.iter().fold(v, |acc, s| join(&acc, s)))?,
        &tmp_name,
    );
    let flags = FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT;
    let mut out = File::from(create_file(
        &tmp_path,
        GENERIC_WRITE | DELETE,
        0,
        CREATE_NEW,
        flags,
    )?);
    match final_path(&out) {
        Ok(p) if p == child_of(&held.last_path, &tmp_name) => {}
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
                &shown(&tmp_path),
            ));
        }
    }
    let mut id = (0, 0);
    let done = copy_exact(&src.file, src.facts.size, &mut out, plan)
        .and_then(|()| crate::sync::sync_file(&out).map_err(Fail::io))
        .and_then(|()| info(&out).map(|f| id = f.id))
        .and_then(|()| move_into(&out, dir, &name).map_err(|e| move_refusal(e, plan)));
    if let Err(f) = done {
        return Err(with_removal(
            f,
            &out,
            "the copy's temporary",
            &shown(&tmp_path),
        ));
    }
    backstop(&out, &held.root_path, to)?;
    drop(out);
    // The source was opened with `DELETE` for this (`Mode::CopyOut`). A failure leaves the job's
    // output beside a committed export, which the caller's rerun removes (Decision 16): not an
    // error of the commit.
    if !plan.keep_source {
        let _ = delete_now(&src.file);
    }
    Ok(id)
}

/// `commit::remove_confined` on Windows (compiled and linted only, as the confined commit): the
/// file's folder held from `root` as a commit holds it (a missing folder: nothing to remove), the
/// file opened by its path without following a reparse point and verified by its final path as
/// the held folder's plus its name, then deleted by its handle if it is a file of identity `id`.
pub(crate) fn remove(
    root: &Path,
    root_id: Option<(u64, u64)>,
    path: &Path,
    id: (u64, u64),
) -> Result<bool, Fail> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the file needs a directory and a name",
        ));
    };
    // `hold` makes missing folders; removing from one that is gone makes nothing.
    if std::fs::symlink_metadata(dir).is_err() {
        return Ok(false);
    }
    let held = hold(root, root_id, path)?;
    let name: Vec<u16> = name.encode_wide().collect();
    let at = join(
        &split(dir).map(|(v, segs)| segs.iter().fold(v, |acc, s| join(&acc, s)))?,
        &name,
    );
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let h = match create_file(
        &at,
        DELETE | FILE_READ_ATTRIBUTES,
        share,
        OPEN_EXISTING,
        FILE_FLAG_OPEN_REPARSE_POINT,
    ) {
        Ok(h) => h,
        Err(f) if f.reason == Reason::Missing => return Ok(false),
        Err(f) => return Err(f),
    };
    if final_path(&h).ok() != Some(child_of(&held.last_path, &name)) {
        return Ok(false);
    }
    let f = info(&h)?;
    if f.kind != Kind::File || f.id != id {
        return Ok(false);
    }
    delete_now(&h).map_err(Fail::io)?;
    Ok(true)
}
