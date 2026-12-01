//! The Windows side of [`super`] (`place_at.rs`): the file opened as itself relative to its folder
//! handle, renamed by `NtSetInformationFile(FileRenameInformation)` with the target folder's
//! handle as `RootDirectory`, looked up and removed relative to the folder handle.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;

use windows_sys::Wdk::Storage::FileSystem::{
    FILE_NON_DIRECTORY_FILE, FILE_RENAME_INFORMATION, FileRenameInformation, NtSetInformationFile,
};
#[cfg(any(test, feature = "test-hooks"))]
use windows_sys::Win32::Foundation::ERROR_NOT_SAME_DEVICE;
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HANDLE, RtlNtStatusToDosError,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX,
    FILE_READ_ATTRIBUTES, FileDispositionInfo, FileDispositionInfoEx, SYNCHRONIZE,
    SetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

#[cfg(any(test, feature = "test-hooks"))]
use super::hooks;
use super::{Found, Name};
use crate::create::FolderId;

/// `name` in `dir` opened as itself with `DELETE` access (never through a reparse point);
/// a folder is refused.
fn for_delete(dir: &File, name: &OsStr) -> io::Result<File> {
    let access = DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
    crate::open::entry_in(dir, name, access, FILE_NON_DIRECTORY_FILE)
}

/// Every Windows file system takes the no-replace rename: `name` needs no fallback.
pub(super) fn place_at(
    from_dir: &File,
    from: &OsStr,
    to_dir: &File,
    to: &OsStr,
    _name: Name,
) -> io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    if hooks::take(&hooks::CROSS_DEVICE) {
        return Err(io::Error::from_raw_os_error(ERROR_NOT_SAME_DEVICE as i32));
    }
    let file = for_delete(from_dir, from)?;
    let name: Vec<u16> = to.encode_wide().collect();
    if name.is_empty() || name.iter().any(|&c| matches!(c, 0 | 0x5C | 0x2F | 0x3A)) {
        return Err(ErrorKind::InvalidInput.into());
    }
    // FILE_RENAME_INFORMATION ends in a variable-length name: a buffer of u64s keeps it
    // aligned.
    let head = std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName);
    let len = head + name.len() * 2;
    let mut buf = vec![0u64; len.div_ceil(8)];
    let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
    // SAFETY: `buf` holds `len` bytes, aligned for the struct; the name is copied into its
    // tail, which the buffer covers.
    unsafe {
        (*info).Anonymous.ReplaceIfExists = false;
        (*info).RootDirectory = to_dir.as_raw_handle() as HANDLE;
        (*info).FileNameLength = (name.len() * 2) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            (&raw mut (*info).FileName).cast::<u16>(),
            name.len(),
        );
    }
    // SAFETY: an all-zero IO_STATUS_BLOCK is valid; it is only written by the call.
    let mut iosb: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
    // SAFETY: a live handle with DELETE access and a buffer of `len` bytes.
    let st = unsafe {
        NtSetInformationFile(
            file.as_raw_handle() as HANDLE,
            &mut iosb,
            info.cast(),
            len as u32,
            FileRenameInformation,
        )
    };
    if st < 0 {
        // SAFETY: a pure mapping function. STATUS_OBJECT_NAME_COLLISION maps to
        // ERROR_ALREADY_EXISTS (`AlreadyExists`), STATUS_NOT_SAME_DEVICE to
        // ERROR_NOT_SAME_DEVICE (`CrossesDevices`).
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(st) } as i32,
        ));
    }
    Ok(())
}

/// `name` in `dir` opened for its removal: `NotFound` when gone, `IsADirectory` for a folder.
fn deletable(dir: &File, name: &OsStr) -> io::Result<File> {
    let file = match for_delete(dir, name) {
        Err(e)
            if matches!(e.raw_os_error(), Some(c) if c == ERROR_FILE_NOT_FOUND as i32
                || c == ERROR_PATH_NOT_FOUND as i32) =>
        {
            return Err(ErrorKind::NotFound.into());
        }
        r => r?,
    };
    let attrs = std::os::windows::fs::MetadataExt::file_attributes(&file.metadata()?);
    if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 && attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        return Err(ErrorKind::IsADirectory.into());
    }
    Ok(file)
}

/// Marks the open `file` deleted. POSIX semantics first (NTFS, Windows 10 1709 and later): the
/// name goes at once, even while another handle holds the file open; elsewhere the classic
/// delete-on-last-close, whose name stays until every handle is closed (a finish that moved the
/// staging file drops its staging handle when it fails, so that delete completes).
fn delete(file: &File) -> io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    let posix = !hooks::take(&hooks::CLASSIC_DELETE);
    #[cfg(not(any(test, feature = "test-hooks")))]
    let posix = true;
    let ex = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    };
    // SAFETY: a live handle opened with DELETE access and a struct of the size given.
    if posix
        && unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfoEx,
                (&raw const ex).cast(),
                std::mem::size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
            )
        } != 0
    {
        return Ok(());
    }
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: as above.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const info).cast(),
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn create_new(dir: &File, name: &OsStr) -> io::Result<File> {
    use windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_WRITE;
    let access = FILE_GENERIC_WRITE | DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
    crate::open::new_entry(dir, name, access, FILE_NON_DIRECTORY_FILE)
}

/// Deleted through the creating handle: the file removed is the file made, whatever the name
/// holds by now.
pub(super) fn discard_new(_dir: &File, _name: &OsStr, file: File) -> io::Result<()> {
    delete(&file)
}

/// The identity is read from, and the deletion set through, one handle: the file checked is the
/// file removed.
pub(super) fn remove_if(dir: &File, name: &OsStr, ours: FolderId) -> io::Result<bool> {
    let file = deletable(dir, name)?;
    if crate::create::folder_id(&file)? != ours {
        return Ok(false);
    }
    delete(&file)?;
    Ok(true)
}

pub(super) fn lookup(dir: &File, name: &OsStr) -> io::Result<Found> {
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
    use windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_READ;
    let file = match crate::open::entry_in(dir, name, FILE_GENERIC_READ, FILE_NON_DIRECTORY_FILE) {
        Ok(f) => f,
        Err(e) => {
            return match e.raw_os_error() {
                Some(c) if c == ERROR_FILE_NOT_FOUND as i32 || c == ERROR_PATH_NOT_FOUND as i32 => {
                    Ok(Found::Absent)
                }
                // A folder at the name, or one this process may not read.
                Some(c) if c == ERROR_ACCESS_DENIED as i32 => Ok(Found::Other),
                _ => Err(e),
            };
        }
    };
    let attrs = std::os::windows::fs::MetadataExt::file_attributes(&file.metadata()?);
    if attrs & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0 {
        return Ok(Found::Other);
    }
    let disk = on_disk_name(&file).unwrap_or_else(|| name.to_string_lossy().into_owned());
    Ok(Found::File(file, disk))
}

/// The name as the folder holds it (`FileNameInfo`: the path from the volume's root, in
/// the case it was created in).
fn on_disk_name(file: &File) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_NAME_INFO, FileNameInfo, GetFileInformationByHandleEx,
    };
    let mut buf = vec![0u64; 8 * 1024 / 8 + 1];
    let len = (buf.len() * 8) as u32;
    // SAFETY: a live handle and an aligned buffer of `len` bytes.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileNameInfo,
            buf.as_mut_ptr().cast(),
            len,
        )
    };
    if ok == 0 {
        return None;
    }
    let info = buf.as_ptr().cast::<FILE_NAME_INFO>();
    // SAFETY: the call filled the struct; its name (FileNameLength bytes) lies in `buf`.
    let wide = unsafe {
        let n = ((*info).FileNameLength as usize / 2).min((len as usize - 4) / 2);
        std::slice::from_raw_parts((&raw const (*info).FileName).cast::<u16>(), n)
    };
    let full = String::from_utf16(wide).ok()?;
    full.rsplit('\\').next().map(str::to_owned)
}
