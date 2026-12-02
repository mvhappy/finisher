//! A confined commit on Windows (plan 6E Task 14 review: an agent's export). **Never run on
//! Windows yet** (compiled and linted only; plan 6E Batch G runs it on a host).
//!
//! - **The hold.** `root` is opened by its path, then every folder from it to the destination's
//!   relative to its parent's handle (`NtCreateFile` with `RootDirectory`, `OBJ_DONT_REPARSE` and
//!   `FILE_OPEN_REPARSE_POINT`; #939 review round 3), made there (`FILE_CREATE`) when missing:
//!   nothing below `root` is ever opened or made by path, so an empty held folder turned into a
//!   junction (`FSCTL_SET_REPARSE_POINT`, which the hold cannot stop: it must share
//!   `FILE_SHARE_WRITE`, files are made in them) redirects nothing below it. A junction or symlink
//!   at a name is opened itself, never followed (`Escapes`). Each folder is held with traverse and
//!   list access and without `FILE_SHARE_DELETE`: that access is share-checked (attribute access
//!   alone is not), so while the commit runs none of them can be renamed or deleted.
//! - **Every handle is also verified by its final path** (`GetFinalPathNameByHandleW`, a
//!   backstop): each folder's must be its parent's plus its name, the temporary's its folder's
//!   plus its name, before anything is written (`Escapes`). A folder the commit makes is opened,
//!   like every held folder, with exactly the hold's access and share and never with `DELETE` (a
//!   `DELETE` handle beside the hold, which does not share delete, would make the hold's and the
//!   move's own opens fail); on a refusal its handle is closed and it is removed relative to its
//!   parent's handle (an empty folder only), best effort, and the error says whether it was.
//!   The copy's temporary is created relative to the held folder's handle too.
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
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path};

use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_REPARSE_POINT,
    FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER,
    ERROR_NOT_SAME_DEVICE, ERROR_NOT_SUPPORTED, ERROR_PATH_NOT_FOUND, GENERIC_WRITE, HANDLE,
    OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE, RtlNtStatusToDosError, UNICODE_STRING,
};
use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_NORMAL, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE, FileDispositionInfo, FileDispositionInfoEx,
    OPEN_EXISTING, SYNCHRONIZE, SetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

use super::{Opened, Plan, copy_exact, create_file, final_path, info, join, split, temp_name};
use crate::checks::{Fail, Kind, Reason, check_file};

mod sweep;
pub(crate) use sweep::remove_matching;

const SEP: u16 = b'\\' as u16;

fn escapes(m: impl Into<String>) -> Fail {
    Fail::new(Reason::Escapes, m)
}

/// `parent`'s final path plus `\` and `name`, exactly (no folding, no lossy conversion).
/// Whether two final paths are the same name on NTFS: compared ordinally, ignoring case
/// (`CompareStringOrdinal`, as the file system compares names), so a name requested in another
/// case than the folder's own still matches without a lookup that could follow a junction
/// (#939 review round 8).
fn same_path(a: &[u16], b: &[u16]) -> bool {
    let (Ok(la), Ok(lb)) = (i32::try_from(a.len()), i32::try_from(b.len())) else {
        return false;
    };
    // SAFETY: two valid buffers of the lengths given.
    unsafe { CompareStringOrdinal(a.as_ptr(), la, b.as_ptr(), lb, 1) == CSTR_EQUAL }
}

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

/// Opens or creates `name` (one component) relative to the folder `parent`'s handle with
/// `NtCreateFile` (#939 review round 3): `RootDirectory` the parent's handle, `OBJ_DONT_REPARSE`
/// (no reparse point is followed while the name is parsed) and `FILE_OPEN_REPARSE_POINT` (a reparse
/// point at `name` is opened itself, never followed), synchronous I/O. Nothing is reached by path,
/// so a folder swapped for a junction after its parent was held cannot redirect it.
fn nt_open(
    parent: &impl AsRawHandle,
    name: &[u16],
    access: u32,
    share: u32,
    disposition: u32,
    options: u32,
) -> io::Result<OwnedHandle> {
    let Ok(bytes) = u16::try_from(name.len() * 2) else {
        return Err(io::Error::from_raw_os_error(ERROR_INVALID_PARAMETER as i32));
    };
    let unicode = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: name.as_ptr().cast_mut(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle() as HANDLE,
        ObjectName: &raw const unicode,
        Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
        SecurityDescriptor: std::ptr::null(),
        SecurityQualityOfService: std::ptr::null(),
    };
    let mut h: HANDLE = std::ptr::null_mut();
    // SAFETY: plain data, filled by the call.
    let mut status_block: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
    // SAFETY: valid out pointers, a valid parent handle and name for the call's duration.
    let status = unsafe {
        NtCreateFile(
            &mut h,
            access | SYNCHRONIZE,
            &raw const attributes,
            &mut status_block,
            std::ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            share,
            disposition,
            options | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_REPARSE_POINT,
            std::ptr::null(),
            0,
        )
    };
    if status < 0 {
        // SAFETY: a plain conversion of a status code.
        let code = unsafe { RtlNtStatusToDosError(status) };
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    // SAFETY: `NtCreateFile` returned a new handle that we own.
    Ok(unsafe { OwnedHandle::from_raw_handle(h as _) })
}

/// Whether `e` says nothing is at the name.
fn not_found(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(c) if c == ERROR_FILE_NOT_FOUND as i32 || c == ERROR_PATH_NOT_FOUND as i32)
}

/// `root`, then each folder from it to `to`'s (module docs: the hold, the final-path checks).
/// Nothing below `root` is made unless `make`.
/// A missing folder is made below its held parent and, if its final path is not the parent's
/// plus its name, removed and refused. A destination not below `root`, or a `root` that is not
/// the folder `root_id` names, is `Escapes`.
fn hold(root: &Path, root_id: Option<(u64, u64)>, to: &Path, make: bool) -> Result<Held, Fail> {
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
        // The root by its path; every folder below it relative to its parent's handle.
        let (opened, made) = match (&step, folders.last()) {
            (Some(seg), Some(parent)) => open_or_make_in(parent, seg, make, access, share)?,
            _ => (
                create_file(&cur, access, share, OPEN_EXISTING, flags)?,
                false,
            ),
        };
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
                && !same_path(&here, &child_of(p, seg))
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
            // A folder made here and refused: its handle closed, then removed relative to its parent's.
            Err(f) if made => {
                drop(opened);
                let (Some(parent), Some(seg)) = (folders.last(), &step) else {
                    return Err(f);
                };
                return Err(remove_made(f, parent, seg, &cur));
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

/// `f` after removing the folder `seg` the commit made in `parent` (no handle of the commit is
/// open on it): opened relative to the parent's handle with `DELETE` and deleted by its handle,
/// best effort, never by path. The error says whether the folder was removed.
fn remove_made(f: Fail, parent: &OwnedHandle, seg: &[u16], cur: &[u16]) -> Fail {
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let removed = nt_open(parent, seg, DELETE, share, FILE_OPEN, FILE_DIRECTORY_FILE)
        .and_then(|h| delete_now(&h));
    let note = match removed {
        Ok(()) => "; the folder made there was removed".to_owned(),
        Err(e) => format!(
            "; the folder made there could not be removed ({e}); it may remain at {}",
            shown(cur)
        ),
    };
    Fail {
        message: format!("{}{note}", f.message),
        ..f
    }
}

/// Opens the folder `seg` of the held `parent` for the hold, relative to the parent's handle
/// ([`nt_open`]), with exactly the hold's access and share (never `DELETE`: a handle with it
/// beside the hold, which does not share delete, would refuse the hold's own opens and the
/// move's); when it is missing and `may_make`, creates it there (`FILE_CREATE`, never by path:
/// [`hold`] checks what it got). Answers whether it was made.
fn open_or_make_in(
    parent: &OwnedHandle,
    seg: &[u16],
    may_make: bool,
    access: u32,
    share: u32,
) -> Result<(OwnedHandle, bool), Fail> {
    // `FILE_OPEN_REPARSE_POINT` with `FILE_DIRECTORY_FILE` is undocumented for user mode: its
    // runtime compatibility is unverified (never run here); the final-path check backstops it.
    match nt_open(parent, seg, access, share, FILE_OPEN, FILE_DIRECTORY_FILE) {
        Err(e) if may_make && not_found(&e) => {}
        other => return other.map(|h| (h, false)).map_err(Fail::io),
    }
    match nt_open(parent, seg, access, share, FILE_CREATE, FILE_DIRECTORY_FILE) {
        Ok(h) => Ok((h, true)),
        // Made meanwhile by someone else: opened as it is, and checked as any other.
        Err(e) if matches!(e.raw_os_error(), Some(c) if c == ERROR_ALREADY_EXISTS as i32 || c == ERROR_FILE_EXISTS as i32) => {
            nt_open(parent, seg, access, share, FILE_OPEN, FILE_DIRECTORY_FILE)
                .map(|h| (h, false))
                .map_err(Fail::io)
        }
        Err(e) => Err(Fail::io(e)),
    }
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
    let held = hold(root, plan.confine_id, to, true)?;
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
    // Created relative to the held folder's handle (never by path), shared with nothing.
    let mut out = File::from(
        nt_open(
            dir,
            &tmp_name,
            GENERIC_WRITE | DELETE,
            0,
            FILE_CREATE,
            FILE_NON_DIRECTORY_FILE,
        )
        .map_err(Fail::io)?,
    );
    match final_path(&out) {
        Ok(p) if same_path(&p, &child_of(&held.last_path, &tmp_name)) => {}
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
    let (Some(_), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the file needs a directory and a name",
        ));
    };
    // Walked without making anything: a folder that is gone holds nothing to remove.
    let held = match hold(root, root_id, path, false) {
        Ok(held) => held,
        Err(f) if f.reason == Reason::Missing => return Ok(false),
        Err(f) => return Err(f),
    };
    let folder = held
        .folders
        .last()
        .ok_or_else(|| escapes("no folder was held"))?;
    let name: Vec<u16> = name.encode_wide().collect();
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let access = DELETE | FILE_READ_ATTRIBUTES;
    let h = match nt_open(
        folder,
        &name,
        access,
        share,
        FILE_OPEN,
        FILE_NON_DIRECTORY_FILE,
    ) {
        Ok(h) => h,
        Err(e) if not_found(&e) => return Ok(false),
        Err(e) => return Err(Fail::io(e)),
    };
    if !final_path(&h).is_ok_and(|p| same_path(&p, &child_of(&held.last_path, &name))) {
        return Ok(false);
    }
    let f = info(&h)?;
    if f.kind != Kind::File || f.id != id {
        return Ok(false);
    }
    delete_now(&h).map_err(Fail::io)?;
    Ok(true)
}
