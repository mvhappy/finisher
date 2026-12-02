//! `commit::remove_matching_confined` on Windows (#939 review round 4; compiled and linted only,
//! never run on Windows): the folder held from its volume's root as a confined commit holds it
//! (every folder below the root opened relative to its parent's handle, nothing made), listed by
//! its handle (`GetFileInformationByHandleEx`, `FileFullDirectoryInfo`), each matching name opened
//! relative to that handle without following a reparse point and deleted by its own handle when it
//! is a regular file.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Wdk::Storage::FileSystem::{FILE_NON_DIRECTORY_FILE, FILE_OPEN};
use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, HANDLE};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FULL_DIR_INFO,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FileFullDirectoryInfo, FileFullDirectoryRestartInfo, GetFileInformationByHandleEx,
};

use super::{delete_now, hold, info, nt_open};
use crate::checks::{Fail, Kind, Reason};

pub(crate) fn remove_matching(
    dir: &Path,
    matches: &dyn Fn(&OsStr) -> bool,
) -> Result<Vec<OsString>, Fail> {
    let root = dir.ancestors().last().unwrap_or(dir);
    let held = match hold(root, None, &dir.join("_"), false) {
        Ok(held) => held,
        Err(f) if f.reason == Reason::Missing => return Ok(Vec::new()),
        Err(f) => return Err(f),
    };
    crate::hooks::run_after_confined_walk();
    let folder = held
        .folders
        .last()
        .ok_or_else(|| Fail::new(Reason::Escapes, "no folder was held"))?;
    let mut names: Vec<Vec<u16>> = Vec::new();
    // u64s: aligned for the entries' 64-bit fields.
    let mut buf = vec![0u64; 8192];
    let mut class = FileFullDirectoryRestartInfo;
    loop {
        // SAFETY: a valid folder handle and a writable buffer of the size given.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                folder.as_raw_handle() as HANDLE,
                class,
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
        class = FileFullDirectoryInfo;
        let base = buf.as_ptr().cast::<u8>();
        let mut at = 0usize;
        loop {
            // SAFETY: an entry the call wrote at `at`, 8-byte aligned, inside the buffer.
            let entry = unsafe { &*base.add(at).cast::<FILE_FULL_DIR_INFO>() };
            // SAFETY: the entry's name, `FileNameLength` bytes from `FileName`, inside the buffer.
            let name = unsafe {
                std::slice::from_raw_parts(
                    entry.FileName.as_ptr(),
                    entry.FileNameLength as usize / 2,
                )
            }
            .to_vec();
            let plain = entry.FileAttributes
                & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)
                == 0;
            if plain && matches(OsString::from_wide(&name).as_os_str()) {
                names.push(name);
            }
            if entry.NextEntryOffset == 0 {
                break;
            }
            at += entry.NextEntryOffset as usize;
        }
    }
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let access = DELETE | FILE_READ_ATTRIBUTES;
    let mut removed = Vec::new();
    for name in names {
        let Ok(h) = nt_open(
            folder,
            &name,
            access,
            share,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE,
        ) else {
            continue;
        };
        if info(&h).is_ok_and(|f| f.kind == Kind::File) && delete_now(&h).is_ok() {
            removed.push(OsString::from_wide(&name));
        }
    }
    Ok(removed)
}
