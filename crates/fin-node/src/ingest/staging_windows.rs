//! The staging file's Windows side (`staging.rs`): the root opened as itself (a reparse point
//! there is refused), the session folder and `data` made and opened relative to their parent's
//! handle (`NtCreateFile` with `RootDirectory`, `FILE_OPEN_REPARSE_POINT`, as fin-probe's
//! `open.rs` does), created with fin-registry's protected owner-only descriptor in the call, and
//! each open handle checked: no reparse point, the right kind, one link
//! (`GetFileInformationByHandle`), the owner and DACL read from the handle. A discard deletes
//! `data` and the folder through handles opened that way (delete on close), never by name.
// The root is opened by path once (as fin-probe's `open_root`); every name below by handle.
#![allow(clippy::disallowed_methods)]

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
use std::path::Path;
use std::ptr;

use fin_registry::private::{self, Kind, OwnerOnly};
use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN,
    FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT,
    NtCreateFile,
};
use windows_sys::Win32::Foundation::{
    ERROR_DIRECTORY, HANDLE, OBJ_CASE_INSENSITIVE, RtlNtStatusToDosError, UNICODE_STRING,
};
use windows_sys::Win32::Security::SECURITY_DESCRIPTOR;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_LIST_DIRECTORY,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE,
    FileDispositionInfo, GetFileInformationByHandle, READ_CONTROL, SYNCHRONIZE,
    SetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

use super::DATA;
use super::err::OpenErr;

/// Test hook: the next session folder made fails before its `data` is created.
#[cfg(test)]
pub(super) static FAIL_DATA_FOR_TEST: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// A session folder's handle: listed, entered, inspected (its DACL too) and deletable.
const DIR_ACCESS: u32 = FILE_LIST_DIRECTORY
    | FILE_TRAVERSE
    | FILE_READ_ATTRIBUTES
    | READ_CONTROL
    | DELETE
    | SYNCHRONIZE;
/// The staging file's: read (a resume rebuilds the hash from it) and written.
const DATA_ACCESS: u32 = FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE;
const DIR_OPTIONS: u32 = FILE_DIRECTORY_FILE | FILE_OPEN_FOR_BACKUP_INTENT;

/// `NtCreateFile` of the one name `name` relative to `dir`'s handle, a reparse point at the name
/// opened as itself, never entered; a new name gets the descriptor `sd`.
fn nt_at(
    dir: &File,
    name: &str,
    access: u32,
    disposition: u32,
    options: u32,
    sd: Option<&OwnerOnly>,
) -> io::Result<File> {
    let w: Vec<u16> = std::ffi::OsStr::new(name).encode_wide().collect();
    // One name only: no separator, NUL or `:` (an alternate data stream).
    if w.is_empty() || w.iter().any(|&c| matches!(c, 0 | 0x5C | 0x2F | 0x3A)) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let bytes =
        u16::try_from(w.len() * 2).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let us = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: w.as_ptr().cast_mut(),
    };
    let oa = OBJECT_ATTRIBUTES {
        Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: dir.as_raw_handle() as HANDLE,
        ObjectName: &us,
        Attributes: OBJ_CASE_INSENSITIVE,
        SecurityDescriptor: sd.map_or(ptr::null(), |d| {
            d.as_ptr().cast::<SECURITY_DESCRIPTOR>().cast_const()
        }),
        SecurityQualityOfService: ptr::null(),
    };
    let mut h: HANDLE = ptr::null_mut();
    // SAFETY: an all-zero IO_STATUS_BLOCK is valid; it is only written by the call.
    let mut iosb: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
    // SAFETY: every pointer is valid for the call (`w`, `us`, `oa` and the descriptor outlive
    // it); the returned handle is owned below.
    let st = unsafe {
        NtCreateFile(
            &mut h,
            access | SYNCHRONIZE,
            &oa,
            &mut iosb,
            ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            disposition,
            options | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
            ptr::null(),
            0,
        )
    };
    if st < 0 {
        // SAFETY: a pure mapping function.
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(st) } as i32,
        ));
    }
    // SAFETY: NtCreateFile succeeded and returned a handle nobody else owns.
    Ok(unsafe { File::from_raw_handle(h as RawHandle) })
}

fn info(f: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    // SAFETY: an all-zero BY_HANDLE_FILE_INFORMATION is valid; it is only written by the call.
    let mut out: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a live handle and a valid out-pointer.
    if unsafe { GetFileInformationByHandle(f.as_raw_handle() as HANDLE, &mut out) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(out)
}

/// What the open handle `f` is when it is not a plain folder (`folder`) or file with one link.
fn kind_problems(f: &File, folder: bool) -> io::Result<Vec<String>> {
    let i = info(f)?;
    let mut out = Vec::new();
    if i.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        out.push("symlink".to_string());
    } else if folder != (i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) {
        out.push(if folder { "notAFolder" } else { "notAFile" }.to_string());
    }
    if !folder && i.nNumberOfLinks != 1 {
        out.push(format!("links {}", i.nNumberOfLinks));
    }
    Ok(out)
}

/// Checks the open handle `f`: its kind and links, then its owner and DACL (by handle).
fn validate(f: &File, folder: bool, path: &Path) -> Result<(), OpenErr> {
    let mut found = kind_problems(f, folder).map_err(|e| OpenErr::Io("inspect", e))?;
    if found.is_empty() {
        let kind = if folder { Kind::Folder } else { Kind::File };
        match private::check_handle(f, path, kind) {
            Ok(None) => {}
            Ok(Some(u)) => found = u.problems,
            Err(e) => return Err(OpenErr::Io("inspect", e)),
        }
    }
    if found.is_empty() {
        Ok(())
    } else {
        Err(OpenErr::Unsafe(found))
    }
}

/// Deletes what the handle holds when its last handle closes (a link is deleted itself).
fn delete_on_close(f: &File) -> io::Result<()> {
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: a live handle opened with DELETE, and a valid FILE_DISPOSITION_INFO of the size given.
    let ok = unsafe {
        SetFileInformationByHandle(
            f.as_raw_handle() as HANDLE,
            FileDispositionInfo,
            ptr::from_ref(&disposition).cast(),
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// The staging root `dir`, opened as itself: a reparse point there is refused, and its owner and
/// DACL (read from the handle) must be owner-only.
pub(super) fn open_root(dir: &Path) -> Result<File, OpenErr> {
    let root = match OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(OpenErr::Missing),
        Err(e) => return Err(OpenErr::Io("open", e)),
    };
    let i = info(&root).map_err(|e| OpenErr::Io("inspect", e))?;
    if i.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(OpenErr::Unsafe(vec!["symlink".into()]));
    }
    if i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return Err(OpenErr::Unsafe(vec!["notAFolder".into()]));
    }
    match private::check_handle(&root, dir, Kind::Folder) {
        Ok(None) => Ok(root),
        Ok(Some(u)) => Err(OpenErr::Unsafe(u.problems)),
        Err(e) => Err(OpenErr::Io("inspect", e)),
    }
}

/// What is at `session` in `root` when `FILE_CREATE` found a name there.
fn existing(root: &File, session: &str) -> OpenErr {
    match nt_at(
        root,
        session,
        FILE_READ_ATTRIBUTES,
        FILE_OPEN,
        FILE_OPEN_FOR_BACKUP_INTENT,
        None,
    ) {
        Ok(f) => match info(&f) {
            Ok(i) if i.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                OpenErr::Unsafe(vec!["symlink".into()])
            }
            Ok(i) if i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 => OpenErr::Exists,
            Ok(_) => OpenErr::Unsafe(vec!["notAFolder".into()]),
            Err(e) => OpenErr::Io("inspect", e),
        },
        Err(e) => OpenErr::Io("inspect", e),
    }
}

/// Makes `<root>/<session>/data` (module docs); a session folder whose `data` could not be made
/// or checked is deleted again through its handle.
pub(super) fn create(root: &File, session: &str) -> Result<File, OpenErr> {
    let sd = OwnerOnly::new(Kind::Folder).map_err(|e| OpenErr::Io("create", e))?;
    let folder = match nt_at(
        root,
        session,
        DIR_ACCESS,
        FILE_CREATE,
        DIR_OPTIONS,
        Some(&sd),
    ) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(existing(root, session)),
        Err(e) => return Err(OpenErr::Io("create", e)),
    };
    let path = Path::new(session);
    let mut data = None;
    let made = validate(&folder, true, path).and_then(|()| {
        #[cfg(test)]
        if FAIL_DATA_FOR_TEST.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return Err(OpenErr::Io(
                "create",
                io::Error::other("injected create failure"),
            ));
        }
        let sd = OwnerOnly::new(Kind::File).map_err(|e| OpenErr::Io("create", e))?;
        let file = nt_at(
            &folder,
            DATA,
            DATA_ACCESS,
            FILE_CREATE,
            FILE_NON_DIRECTORY_FILE,
            Some(&sd),
        )
        .map_err(|e| OpenErr::Io("create", e))?;
        let checked = validate(&file, false, &path.join(DATA));
        data = Some(file);
        checked
    });
    match made {
        Ok(()) => data.ok_or_else(|| OpenErr::Io("create", io::Error::other("no staging file"))),
        Err(e) => {
            if let Some(file) = data {
                let _ = delete_on_close(&file);
            }
            let _ = delete_on_close(&folder);
            Err(e)
        }
    }
}

/// The session folder of `session`, opened as itself relative to the root and validated (a
/// finish moves `data` out of it relative to this handle).
pub(super) fn folder(root: &File, session: &str) -> Result<File, OpenErr> {
    let folder = match nt_at(root, session, DIR_ACCESS, FILE_OPEN, DIR_OPTIONS, None) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(OpenErr::Missing),
        Err(e) if e.raw_os_error() == Some(ERROR_DIRECTORY as i32) => {
            return Err(OpenErr::Unsafe(vec!["notAFolder".into()]));
        }
        Err(e) => return Err(OpenErr::Io("open", e)),
    };
    validate(&folder, true, Path::new(session))?;
    Ok(folder)
}

pub(super) fn reopen(root: &File, session: &str) -> Result<File, OpenErr> {
    let folder = folder(root, session)?;
    // No FILE_NON_DIRECTORY_FILE: a folder at `data` opens, and `validate` refuses it (unsafe).
    let file = match nt_at(&folder, DATA, DATA_ACCESS, FILE_OPEN, 0, None) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(OpenErr::Missing),
        Err(e) => return Err(OpenErr::Io("open", e)),
    };
    validate(&file, false, &Path::new(session).join(DATA))?;
    Ok(file)
}

/// Deletes `data` and the session folder through handles opened relative to their parents, after
/// [`validate`] passed each (a second link, a folder at `data`, a reparse point there, another
/// owner or DACL are refused before any delete); a link or file at the session's name is deleted
/// itself, never followed.
pub(super) fn remove(root: &File, session: &str) -> Result<(), OpenErr> {
    let io = |e| OpenErr::Io("remove", e);
    let entry = match nt_at(
        root,
        session,
        DIR_ACCESS,
        FILE_OPEN,
        FILE_OPEN_FOR_BACKUP_INTENT,
        None,
    ) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io(e)),
    };
    let i = info(&entry).map_err(|e| OpenErr::Io("inspect", e))?;
    let plain_folder = i.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
        && i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
    if plain_folder {
        let path = Path::new(session);
        validate(&entry, true, path)?;
        // No FILE_NON_DIRECTORY_FILE: a folder at `data` opens, and `validate` refuses it.
        let access = DELETE | FILE_READ_ATTRIBUTES | READ_CONTROL;
        let options = FILE_OPEN_FOR_BACKUP_INTENT;
        match nt_at(&entry, DATA, access, FILE_OPEN, options, None) {
            Ok(data) => {
                // A link (opened as itself) is deleted itself, never followed or validated.
                let link = info(&data)
                    .map_err(|e| OpenErr::Io("inspect", e))?
                    .dwFileAttributes
                    & FILE_ATTRIBUTE_REPARSE_POINT
                    != 0;
                if !link {
                    validate(&data, false, &path.join(DATA))?;
                }
                delete_on_close(&data).map_err(io)?;
                drop(data);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io(e)),
        }
    }
    delete_on_close(&entry).map_err(io)
}

pub(super) fn write_all_at(f: &File, mut buf: &[u8], mut at: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match f.seek_write(buf, at) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                buf = &buf[n..];
                at += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) fn read_exact_at(f: &File, mut buf: &mut [u8], mut at: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match f.seek_read(buf, at) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                buf = &mut buf[n..];
                at += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
