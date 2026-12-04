//! Removals below a confined walk on Windows (#939 review round 4, on #1057's walk; compiled and
//! linted only, never run on Windows yet): the folder reached as a confined commit reaches it
//! (from the volume root, every folder relative to its parent's handle with `OBJ_DONT_REPARSE`
//! and `FILE_OPEN_REPARSE_POINT`, a name-surrogate reparse point on the way `Escapes`, nothing
//! made), then each name opened relative to that handle and deleted by its own handle.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::Path;

use windows_sys::Wdk::Storage::FileSystem::{
    FILE_NON_DIRECTORY_FILE, FILE_OPEN, FILE_SYNCHRONOUS_IO_NONALERT,
};
use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, HANDLE};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ID_BOTH_DIR_INFO, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_READ_DATA,
    FileIdBothDirectoryInfo, GetFileInformationByHandleEx, SYNCHRONIZE,
};

use super::super::confined_nt::{
    DIR_ALL_SHARE, DIR_HOLD_SHARE, DIR_TRAVERSE, delete_now, is_missing, nt_create_rel,
    walk_existing_dir, walk_root,
};
use super::super::info;
use crate::checks::{Fail, Kind, Reason};
use crate::open::Removal;

/// `commit::remove_matching_confined`: `dir` reached from its volume's root (a missing folder
/// holds nothing), then its matching regular files deleted ([`delete_matching`]).
pub(crate) fn remove_matching(
    dir: &Path,
    matches: &dyn Fn(&OsStr) -> bool,
) -> Result<Vec<OsString>, Fail> {
    let dir_h = match walk_root(
        dir,
        None,
        FILE_LIST_DIRECTORY | DIR_TRAVERSE,
        DIR_HOLD_SHARE,
    ) {
        Ok((h, _)) => h,
        Err(f) if is_missing(&f) || f.reason == Reason::Missing => return Ok(Vec::new()),
        Err(f) => return Err(f),
    };
    crate::hooks::run_after_confined_walk();
    delete_matching(&dir_h, matches)
}

/// Lists the walked folder `dir_h` (opened with `FILE_LIST_DIRECTORY`) by its handle and deletes
/// the regular files whose names `matches`, in name order, each opened relative to that handle
/// without following a reparse point and deleted by its own handle. Answers the names removed.
pub(crate) fn delete_matching(
    dir_h: &OwnedHandle,
    matches: &dyn Fn(&OsStr) -> bool,
) -> Result<Vec<OsString>, Fail> {
    // u64s: aligned for the entries' 64-bit fields.
    let mut buf = vec![0u64; 8192];
    let mut found: Vec<OsString> = Vec::new();
    loop {
        // SAFETY: a valid folder handle with `FILE_LIST_DIRECTORY`; a writable, aligned buffer of
        // `buf.len() * 8` bytes.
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
            let len = (entry.FileNameLength as usize) / 2;
            // SAFETY: `FileName` holds `len` UTF-16 units inside the record.
            let name = unsafe { std::slice::from_raw_parts(entry.FileName.as_ptr(), len) };
            let name = OsString::from_wide(name);
            if matches(&name) {
                found.push(name);
            }
            if entry.NextEntryOffset == 0 {
                break;
            }
            offset += entry.NextEntryOffset as usize;
        }
    }
    found.sort();
    let mut removed = Vec::new();
    for name in found {
        let wide: Vec<u16> = name.encode_wide().collect();
        let Ok(h) = nt_create_rel(
            dir_h,
            &wide,
            DELETE | FILE_READ_ATTRIBUTES,
            DIR_ALL_SHARE,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE,
        ) else {
            continue;
        };
        if info(&h).is_ok_and(|f| f.kind == Kind::File) && delete_now(&h).is_ok() {
            removed.push(name);
        }
    }
    Ok(removed)
}

/// `commit::remove_confined`: `path`'s folder reached from the volume root through `root`
/// (verifying `root_id`, nothing made; a missing folder holds nothing), the name opened relative
/// to it without following a reparse point, and deleted by its handle if it is a file of
/// identity `id` that `verify` accepts (it reads the same handle, opened for synchronous reads).
/// No folder sync follows (#942 review round 4): Windows has no `fsync` of a folder; NTFS logs the
/// deletion's metadata change itself, and an SMB share's is the server's.
pub(crate) fn remove(
    root: &Path,
    root_id: Option<(u64, u64)>,
    path: &Path,
    id: (u64, u64),
    verify: &dyn Fn(&std::fs::File) -> io::Result<bool>,
) -> Result<Removal, Fail> {
    let Some((dir, name)) = walk_existing_dir(root, root_id, path, DIR_TRAVERSE, DIR_HOLD_SHARE)?
    else {
        return Ok(Removal::Gone);
    };
    let h = match nt_create_rel(
        &dir,
        &name,
        DELETE | FILE_READ_ATTRIBUTES | FILE_READ_DATA | SYNCHRONIZE,
        DIR_ALL_SHARE,
        FILE_OPEN,
        FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT,
    ) {
        Ok(h) => h,
        Err(f) if is_missing(&f) => return Ok(Removal::Gone),
        Err(f) => return Err(f),
    };
    let f = info(&h)?;
    if f.kind != Kind::File || f.id != id {
        return Ok(Removal::Other);
    }
    let file = std::fs::File::from(h);
    if !verify(&file).map_err(Fail::io)? {
        return Ok(Removal::Other);
    }
    let h = OwnedHandle::from(file);
    delete_now(&h).map_err(Fail::io)?;
    Ok(Removal::Removed)
}
