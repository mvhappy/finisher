//! Handle-relative NT file operations for confined commits, idempotence reads, existence checks
//! and restart temporary sweeps on Windows (#1057):
//! - Every path component below the volume root is opened or created strictly relative to its
//!   parent handle via `NtCreateFile(RootDirectory, OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
//!   FILE_OPEN_REPARSE_POINT)`. Nothing below the volume root is opened or created by path.
//! - Intermediate folders request `FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE` (never
//!   `FILE_LIST_DIRECTORY`, so search-only folders remain traversable). Held folders drop
//!   `FILE_SHARE_DELETE` (share-checked because `FILE_TRAVERSE` is non-attribute access).
//! - Removals operate strictly through open handles (`FileDispositionInfoEx` with POSIX
//!   semantics, falling back to `FileDispositionInfo`).
//! - A folder on the way is a link only when its reparse tag is a name surrogate
//!   ([`crate::reparse::walk_kind`], plan 5D Decision 8): a OneDrive Files On-Demand folder
//!   (`CLOUD*`) is an ordinary folder.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path, PathBuf};
use std::ptr;

use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_FOR_BACKUP_INTENT,
    FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
};
use windows_sys::Win32::Foundation::{
    ERROR_CANT_RESOLVE_FILENAME, ERROR_DIRECTORY, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER,
    ERROR_NO_MORE_FILES, ERROR_NOT_SUPPORTED, ERROR_PATH_NOT_FOUND,
    ERROR_REPARSE_POINT_ENCOUNTERED, ERROR_SHARING_VIOLATION, GENERIC_READ, HANDLE,
    OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE, RtlNtStatusToDosError, STATUS_STOPPED_ON_SYMLINK,
    UNICODE_STRING,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_TAG_INFO, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_BOTH_DIR_INFO, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE, FileAttributeTagInfo,
    FileDispositionInfo, FileDispositionInfoEx, FileIdBothDirectoryInfo,
    GetFileInformationByHandleEx, OPEN_EXISTING, SYNCHRONIZE, SetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

use super::{create_file, final_path, info, spelling, split};
use crate::checks::{Facts, Fail, Kind, Reason};
use crate::open::is_temp_name_for;

pub(super) const SEP: u16 = b'\\' as u16;
pub(super) const DIR_TRAVERSE: u32 = FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
pub(super) const DIR_HOLD_SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE;
pub(super) const DIR_ALL_SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
pub(super) const DIR_OPTS: u32 = FILE_DIRECTORY_FILE | FILE_OPEN_FOR_BACKUP_INTENT;

pub(super) fn escapes(m: impl Into<String>) -> Fail {
    Fail::new(Reason::Escapes, m)
}

/// The facts of a folder on a confined walk: [`info`]'s, its kind by [`crate::reparse::walk_kind`]
/// over `FileAttributeTagInfo` when it has a reparse point (a non-surrogate tag, as on OneDrive's
/// cloud folders, is no link).
pub(super) fn walk_facts(h: &impl AsRawHandle) -> Result<Facts, Fail> {
    let mut facts = info(h)?;
    if facts.kind == Kind::Link {
        // SAFETY: plain data, filled by the call.
        let mut t: FILE_ATTRIBUTE_TAG_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: a valid handle and an out buffer of the class's size.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                h.as_raw_handle() as HANDLE,
                FileAttributeTagInfo,
                (&raw mut t).cast(),
                std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(Fail::io(io::Error::last_os_error()));
        }
        facts.kind = crate::reparse::walk_kind(t.FileAttributes, t.ReparseTag);
    }
    Ok(facts)
}

pub(super) fn shown(w: &[u16]) -> String {
    OsString::from_wide(w).to_string_lossy().into_owned()
}

/// `parent`'s final path plus `\` and `name`, verbatim.
pub(super) fn child_of(parent: &[u16], name: &[u16]) -> Vec<u16> {
    let mut v = parent.strip_suffix(&[SEP]).unwrap_or(parent).to_vec();
    v.push(SEP);
    v.extend_from_slice(name);
    v
}

/// Whether `got` matches `want` (same path, volume part case-insensitive; exact on the rest).
pub(super) fn same_path(want: &[u16], got: &[u16]) -> bool {
    spelling::compare(want, got) == spelling::Place::Same
}

/// Whether the final path `file` is strictly below `root`.
pub(super) fn below(file: &[u16], root: &[u16]) -> bool {
    let root = root.strip_suffix(&[SEP]).unwrap_or(root);
    file.len() > root.len() + 1 && file.starts_with(root) && file[root.len()] == SEP
}

pub(super) fn is_missing(f: &Fail) -> bool {
    matches!(
        f.cause.as_ref().and_then(io::Error::raw_os_error),
        Some(c) if c == ERROR_FILE_NOT_FOUND as i32 || c == ERROR_PATH_NOT_FOUND as i32
    )
}

/// `NtCreateFile` of the single bare name `name` relative to `dir`'s handle, never following a
/// reparse point (`OBJ_DONT_REPARSE` and `FILE_OPEN_REPARSE_POINT`).
pub(super) fn nt_create_rel(
    dir: &OwnedHandle,
    name: &[u16],
    access: u32,
    share: u32,
    disposition: u32,
    options: u32,
) -> Result<OwnedHandle, Fail> {
    if name.is_empty() || name.iter().any(|&c| matches!(c, 0 | 0x5C | 0x2F | 0x3A)) {
        return Err(Fail::new(
            Reason::BadName,
            "a relative path segment must be a single name without separators or `:`",
        ));
    }
    let bytes = u16::try_from(name.len() * 2)
        .map_err(|_| Fail::new(Reason::BadName, "the relative name is too long"))?;
    let us = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: name.as_ptr().cast_mut(),
    };
    let oa = OBJECT_ATTRIBUTES {
        Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: dir.as_raw_handle() as HANDLE,
        ObjectName: &us,
        Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
        SecurityDescriptor: ptr::null(),
        SecurityQualityOfService: ptr::null(),
    };
    let mut h: HANDLE = ptr::null_mut();
    // SAFETY: zeroed IO_STATUS_BLOCK is valid and written by `NtCreateFile`.
    let mut iosb: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
    // SAFETY: `name`, `us`, `oa`, `h` and `iosb` live for the call; `dir` is a valid handle.
    let status = unsafe {
        NtCreateFile(
            &mut h,
            access | SYNCHRONIZE,
            &oa,
            &mut iosb,
            ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            share,
            disposition,
            options | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
            ptr::null(),
            0,
        )
    };
    if status < 0 {
        if status == STATUS_STOPPED_ON_SYMLINK {
            return Err(escapes(format!(
                "the path segment `{}` is a reparse point",
                shown(name)
            )));
        }
        // SAFETY: pure status conversion.
        let win = unsafe { RtlNtStatusToDosError(status) } as i32;
        if win == ERROR_CANT_RESOLVE_FILENAME as i32
            || win == ERROR_REPARSE_POINT_ENCOUNTERED as i32
        {
            return Err(escapes(format!(
                "the path segment `{}` is a reparse point",
                shown(name)
            )));
        }
        if win == ERROR_SHARING_VIOLATION as i32 {
            return Err(Fail {
                reason: Reason::Busy,
                message: "another handle has the file or a directory on its path open".into(),
                cause: Some(io::Error::from_raw_os_error(win)),
                cleanup_failed: false,
            });
        }
        if win == ERROR_DIRECTORY as i32 {
            return Err(Fail::new(
                Reason::NotRegular,
                format!(
                    "`{}` on the way to the destination is not a folder",
                    shown(name)
                ),
            ));
        }
        return Err(Fail::io(io::Error::from_raw_os_error(win)));
    }
    // SAFETY: `NtCreateFile` succeeded and returned an owned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(h as _) })
}

/// Deletes the file or empty folder behind `h` (opened with `DELETE`): at once with POSIX
/// semantics, ignoring read-only (`FileDispositionInfoEx`), falling back to `FileDispositionInfo`
/// on volumes that refuse it (FAT32, exFAT, some SMB).
pub(super) fn delete_now(h: &impl AsRawHandle) -> io::Result<()> {
    let raw = h.as_raw_handle() as HANDLE;
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE
            | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS
            | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    };
    // SAFETY: valid handle and struct of its size.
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
    // SAFETY: valid handle and struct of its size.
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

/// Walks from the volume root (`\\?\C:\` or `\\?\UNC\server\share\`) to `root` one segment at a
/// time via `NtCreateFile(OBJ_DONT_REPARSE, FILE_OPEN_REPARSE_POINT)`, verifying every segment is
/// a real folder (never a name-surrogate reparse point) and matches its parent's final path. With `root_id`,
/// verifies `root`'s low-32-bit volume serial and 64-bit file index (`Escapes` if missing or
/// changed). Intermediate segments request traverse-only access and share deletes; `root` itself
/// takes `root_access` and `root_share`.
pub(super) fn walk_root(
    root: &Path,
    root_id: Option<(u64, u64)>,
    root_access: u32,
    root_share: u32,
) -> Result<(OwnedHandle, Vec<u16>), Fail> {
    let (volume, segments) = split(root)?;
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let vol_access = if segments.is_empty() {
        root_access
    } else {
        DIR_TRAVERSE
    };
    let vol_share = if segments.is_empty() {
        root_share
    } else {
        DIR_ALL_SHARE
    };
    let mut cur = create_file(&volume, vol_access, vol_share, OPEN_EXISTING, flags)?;
    let mut cur_facts = info(&cur)?;
    match cur_facts.kind {
        Kind::Dir => {}
        Kind::Link => return Err(escapes("the volume root is a reparse point")),
        _ => {
            return Err(Fail::new(
                Reason::NotRegular,
                "the volume root is not a folder",
            ));
        }
    }
    let mut cur_path = final_path(&cur)?;
    let last_idx = segments.len().saturating_sub(1);
    for (idx, seg) in segments.iter().enumerate() {
        let is_root = idx == last_idx;
        let access = if is_root { root_access } else { DIR_TRAVERSE };
        let share = if is_root { root_share } else { DIR_ALL_SHARE };
        let opened = match nt_create_rel(&cur, seg, access, share, FILE_OPEN, DIR_OPTS) {
            Ok(h) => h,
            Err(f) if root_id.is_some() && is_missing(&f) => {
                return Err(escapes(
                    "the folder the commit is confined to is gone since its checks",
                ));
            }
            Err(f) => return Err(f),
        };
        let facts = walk_facts(&opened)?;
        match facts.kind {
            Kind::Dir => {}
            Kind::Link => {
                return Err(escapes(format!(
                    "the folder `{}` on the way to the destination is a reparse point",
                    shown(seg)
                )));
            }
            _ => {
                return Err(Fail::new(
                    Reason::NotRegular,
                    format!(
                        "`{}` on the way to the destination is not a folder",
                        shown(seg)
                    ),
                ));
            }
        }
        let here = final_path(&opened)?;
        if !same_path(&child_of(&cur_path, seg), &here) {
            return Err(escapes(format!(
                "the folder `{}` on the way to the destination is not where it was walked",
                shown(&here)
            )));
        }
        cur = opened;
        cur_facts = facts;
        cur_path = here;
    }
    if let Some((dev, ino)) = root_id
        && (dev & 0xFFFF_FFFF, ino) != cur_facts.id
    {
        return Err(escapes(
            "the folder the commit is confined to is not the one that was checked",
        ));
    }
    Ok((cur, cur_path))
}

/// Walks from the volume root through `root` (verifying `root_id`) to `target`'s parent without
/// creating any folder. Returns `Ok(None)` if a subfolder below `root` is missing; refuses links
/// (`Escapes`).
fn walk_existing_dir(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
    final_access: u32,
    final_share: u32,
) -> Result<Option<(OwnedHandle, Vec<u16>)>, Fail> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        ));
    };
    let rel = dir.strip_prefix(root).map_err(|_| {
        escapes("the destination is not inside the folder the commit is confined to")
    })?;
    let segs: Vec<Vec<u16>> = rel
        .components()
        .map(|c| match c {
            Component::Normal(s) => Ok(s.encode_wide().collect()),
            _ => Err(escapes(
                "the destination's folder has a `.` or `..` segment",
            )),
        })
        .collect::<Result<_, _>>()?;
    let at_root = segs.is_empty();
    let (mut cur, mut cur_path) = walk_root(
        root,
        root_id,
        if at_root { final_access } else { DIR_TRAVERSE },
        if at_root { final_share } else { DIR_HOLD_SHARE },
    )?;
    let last_idx = segs.len().saturating_sub(1);
    for (idx, seg) in segs.iter().enumerate() {
        let is_last = idx == last_idx;
        let access = if is_last { final_access } else { DIR_TRAVERSE };
        let share = if is_last { final_share } else { DIR_HOLD_SHARE };
        let opened = match nt_create_rel(&cur, seg, access, share, FILE_OPEN, DIR_OPTS) {
            Ok(h) => h,
            Err(f) if is_missing(&f) => return Ok(None),
            Err(f) => return Err(f),
        };
        match walk_facts(&opened)?.kind {
            Kind::Dir => {}
            Kind::Link => {
                return Err(escapes(format!(
                    "the folder `{}` on the way to the destination is a reparse point",
                    shown(seg)
                )));
            }
            _ => return Ok(None),
        }
        let here = final_path(&opened)?;
        if !same_path(&child_of(&cur_path, seg), &here) {
            return Err(escapes(format!(
                "the folder `{}` on the way to the destination is not where it was walked",
                shown(&here)
            )));
        }
        cur = opened;
        cur_path = here;
    }
    Ok(Some((cur, name.encode_wide().collect())))
}

/// Opens a regular file at `target` below the pinned `root` for reading without following any
/// reparse point (`Ok(None)` when missing or non-file; `Err(Escapes)` on swapped folders).
pub(super) fn open_for_read(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
) -> Result<Option<File>, Fail> {
    let Some((dir, name)) = walk_existing_dir(root, root_id, target, DIR_TRAVERSE, DIR_HOLD_SHARE)?
    else {
        return Ok(None);
    };
    let h = match nt_create_rel(
        &dir,
        &name,
        GENERIC_READ | FILE_READ_ATTRIBUTES,
        DIR_ALL_SHARE,
        FILE_OPEN,
        FILE_NON_DIRECTORY_FILE,
    ) {
        Ok(h) => h,
        Err(f)
            if is_missing(&f) || f.reason == Reason::Escapes || f.reason == Reason::NotRegular =>
        {
            return Ok(None);
        }
        Err(f) => return Err(f),
    };
    if info(&h)?.kind != Kind::File {
        return Ok(None);
    }
    Ok(Some(File::from(h)))
}

/// Whether any entry exists at `target` below the pinned `root` (refuses swapped parents as
/// `Escapes`; never follows a reparse point at the leaf).
pub(super) fn entry_exists(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
) -> Result<bool, Fail> {
    let Some((dir, name)) = walk_existing_dir(root, root_id, target, DIR_TRAVERSE, DIR_HOLD_SHARE)?
    else {
        return Ok(false);
    };
    match nt_create_rel(
        &dir,
        &name,
        FILE_READ_ATTRIBUTES,
        DIR_ALL_SHARE,
        FILE_OPEN,
        FILE_OPEN_FOR_BACKUP_INTENT,
    ) {
        Ok(_) => Ok(true),
        Err(f) if is_missing(&f) => Ok(false),
        Err(f) if f.reason == Reason::Escapes => Ok(true),
        Err(f) => Err(f),
    }
}

/// Lists and deletes regular commit-temporary files (`is_temp_name_for`) in `target`'s folder
/// strictly through the walked folder handle (never re-resolving by path).
pub(super) fn sweep_temps(
    target: &Path,
    pid: u32,
    root: Option<&Path>,
    root_id: Option<(u64, u64)>,
) -> Result<Vec<PathBuf>, Fail> {
    let (Some(dir), Some(file_name)) = (target.parent(), target.file_name()) else {
        return Ok(Vec::new());
    };
    let list_access = FILE_LIST_DIRECTORY | DIR_TRAVERSE;
    let dir_h = match root {
        Some(r) => match walk_existing_dir(r, root_id, target, list_access, DIR_HOLD_SHARE)? {
            Some((h, _)) => h,
            None => return Ok(Vec::new()),
        },
        None => match walk_root(dir, None, list_access, DIR_HOLD_SHARE) {
            Ok((h, _)) => h,
            Err(f) if is_missing(&f) => return Ok(Vec::new()),
            Err(f) => return Err(f),
        },
    };
    let mut buf = vec![0u64; 8192];
    let mut matches: Vec<(OsString, Vec<u16>)> = Vec::new();
    loop {
        // SAFETY: `dir_h` is a valid directory handle opened with `FILE_LIST_DIRECTORY`; `buf` is
        // aligned for `FILE_ID_BOTH_DIR_INFO` and has `buf.len() * 8` bytes.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                dir_h.as_raw_handle() as HANDLE,
                FileIdBothDirectoryInfo,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
            )
        };
        if ok == 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                break;
            }
            return Err(Fail::io(e));
        }
        let base = buf.as_ptr().cast::<u8>();
        let mut offset = 0usize;
        loop {
            // SAFETY: kernel-filled linked `FILE_ID_BOTH_DIR_INFO` records inside `buf`.
            let entry = unsafe { &*base.add(offset).cast::<FILE_ID_BOTH_DIR_INFO>() };
            let name_len = (entry.FileNameLength as usize) / 2;
            // SAFETY: `FileName` holds `name_len` UTF-16 units inside the record.
            let name_u16 = unsafe { std::slice::from_raw_parts(entry.FileName.as_ptr(), name_len) };
            let os_name = OsString::from_wide(name_u16);
            if is_temp_name_for(&os_name, file_name, pid) {
                matches.push((os_name, name_u16.to_vec()));
            }
            if entry.NextEntryOffset == 0 {
                break;
            }
            offset += entry.NextEntryOffset as usize;
        }
    }
    matches.sort_by(|a, b| a.0.cmp(&b.0));
    let mut removed = Vec::new();
    for (os_name, name_u16) in matches {
        let Ok(h) = nt_create_rel(
            &dir_h,
            &name_u16,
            DELETE | FILE_READ_ATTRIBUTES,
            DIR_ALL_SHARE,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE,
        ) else {
            continue;
        };
        if info(&h).is_ok_and(|f| f.kind == Kind::File) && delete_now(&h).is_ok() {
            removed.push(dir.join(&os_name));
        }
    }
    Ok(removed)
}
