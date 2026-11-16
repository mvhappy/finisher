//! A confined commit's folders on Windows (plan 6E Task 14 review: an agent's export): held so
//! they cannot be renamed while the commit runs, and the moved file's final path checked against
//! the root's after the move (`super::commit`).

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Component, Path};

use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE,
    OPEN_EXISTING,
};

use super::{create_file, delete_on_close, final_path, info, join, split, wide};
use crate::checks::{Fail, Kind, Reason};

/// Whether the file behind `file` now sits below the folder behind `root` (their final paths,
/// case-insensitively).
fn lands_under(file: &impl AsRawHandle, root: &impl AsRawHandle) -> Result<bool, Fail> {
    let lower = |w: &[u16]| OsString::from_wide(w).to_string_lossy().to_lowercase();
    let (f, r) = (lower(&final_path(file)?), lower(&final_path(root)?));
    let r = r.trim_end_matches('\\');
    Ok(f.len() > r.len() + 1 && f.starts_with(r) && f[r.len()..].starts_with('\\'))
}

/// The backstop after a confined move: the moved file must sit below the root held first; else
/// it is deleted (its handle has `DELETE` access) and the commit refused `Escapes`.
pub(super) fn backstop(file: &File, held: &[OwnedHandle]) -> Result<(), Fail> {
    let Some(root) = held.first() else {
        return Ok(());
    };
    if lands_under(file, root)? {
        return Ok(());
    }
    delete_on_close(file);
    Err(Fail::new(
        Reason::Escapes,
        "the file landed outside the folder the commit is confined to; it was removed",
    ))
}

/// A confined commit's destination folder (plan 6E Task 14 review): `root`, then each folder
/// from it to `to`'s, opened with `FILE_FLAG_OPEN_REPARSE_POINT` (a junction or a symlink is
/// seen, never followed, and is `Escapes`) with traverse and list access and held without
/// `FILE_SHARE_DELETE`. That access is share-checked (attribute access alone is not), so none of
/// the folders can be renamed or replaced while the commit runs and the move lands in the
/// folders walked; the moved file's final path is checked against the root's after the move
/// ([`backstop`]). A missing folder is made below its held parent. A destination not below
/// `root`, or a `root` that is not the folder `root_id` names, is `Escapes`.
pub(super) fn hold(
    root: &Path,
    root_id: Option<(u64, u64)>,
    to: &Path,
) -> Result<Vec<OwnedHandle>, Fail> {
    let escapes = |m: String| Fail::new(Reason::Escapes, m);
    let dir = to.parent().ok_or_else(|| {
        Fail::new(
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        )
    })?;
    let rel = dir.strip_prefix(root).map_err(|_| {
        escapes("the destination is not inside the folder the commit is confined to".into())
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
                "the destination's folder has a `.` or `..` segment".into(),
            ));
        };
        steps.push(Some(seg.encode_wide().collect::<Vec<u16>>()));
    }
    let mut held = Vec::with_capacity(steps.len());
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    // Not attribute access alone: Windows checks share modes only for data and delete access.
    let access = FILE_TRAVERSE | FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES;
    for step in steps {
        if let Some(seg) = step {
            cur = join(&cur, &seg);
        }
        let opened = match create_file(&cur, access, share, OPEN_EXISTING, flags) {
            Err(f)
                if matches!(
                    f.cause.as_ref().and_then(io::Error::raw_os_error),
                    Some(c) if c == ERROR_FILE_NOT_FOUND as i32 || c == ERROR_PATH_NOT_FOUND as i32
                ) =>
            {
                let p = wide(&cur);
                // SAFETY: a NUL-terminated wide string; default security attributes. Its parent
                // is held (walked, not a reparse point, not renameable meanwhile).
                if unsafe { CreateDirectoryW(p.as_ptr(), std::ptr::null()) } == 0 {
                    let e = io::Error::last_os_error();
                    if e.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
                        return Err(Fail::io(e));
                    }
                }
                create_file(&cur, access, share, OPEN_EXISTING, flags)?
            }
            other => other?,
        };
        let shown = OsString::from_wide(&cur).to_string_lossy().into_owned();
        let facts = info(&opened)?;
        if held.is_empty() && root_id.is_some_and(|id| id != facts.id) {
            return Err(escapes(
                "the folder the commit is confined to is not the one that was checked".into(),
            ));
        }
        match facts.kind {
            Kind::Dir => {}
            Kind::Link => {
                return Err(escapes(format!(
                    "the folder `{shown}` on the way to the destination is a reparse point"
                )));
            }
            _ => {
                return Err(Fail::new(
                    Reason::NotRegular,
                    format!("`{shown}` on the way to the destination is not a folder"),
                ));
            }
        }
        held.push(opened);
    }
    Ok(held)
}
