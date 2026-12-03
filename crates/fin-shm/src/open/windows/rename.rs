//! Renames and deletes through a checked handle (`FILE_RENAME_INFO`, `NtSetInformationFile`,
//! `FILE_DISPOSITION_INFO`), for the commit and the confined commit (`confined.rs`).

use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_DISPOSITION_INFO, FILE_RENAME_INFO, FileDispositionInfo, FileRenameInfo,
    SetFileInformationByHandle,
};

use super::{join, split};

/// Renames the file behind `h` to `to` (replacing it when `replace`, else refused with
/// `ERROR_ALREADY_EXISTS`): the move is of the checked handle, so nothing can be swapped in
/// between.
pub(super) fn rename_handle(h: &File, to: &Path, replace: bool) -> io::Result<()> {
    let (root, segments) =
        split(to).map_err(|f| io::Error::new(io::ErrorKind::InvalidInput, f.message))?;
    let mut name = root;
    for s in &segments {
        name = join(&name, s);
    }
    rename_relative(h, std::ptr::null_mut(), &name, replace)
}

/// Renames the file behind `h` to `name` relative to the directory handle `dir`
/// (`FILE_RENAME_INFORMATION.RootDirectory`; null: `name` is a full path).
///
/// A relative rename goes to `NtSetInformationFile` itself: kernel32's
/// `SetFileInformationByHandle(FileRenameInfo)` refuses a `RootDirectory` with
/// `ERROR_INVALID_PARAMETER` (87) on Windows 11 build 26300, where the NT call with the same
/// structure moves the file (#489). A full path keeps the kernel32 call, which turns a Win32
/// path into the NT one.
pub(super) fn rename_relative(
    h: &File,
    dir: HANDLE,
    name: &[u16],
    replace: bool,
) -> io::Result<()> {
    use windows_sys::Wdk::Storage::FileSystem::{
        FILE_RENAME_INFORMATION, FileRenameInformation, NtSetInformationFile,
    };
    use windows_sys::Win32::Foundation::RtlNtStatusToDosError;
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
    // Both structures share one layout: flags (padded), the root handle, the name's length in
    // bytes, then the name.
    const _: () = assert!(
        std::mem::offset_of!(FILE_RENAME_INFO, FileName)
            == std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName)
    );
    let offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let bytes = (offset + (name.len() + 1) * 2).max(std::mem::size_of::<FILE_RENAME_INFO>());
    // u64s: aligned for the struct's handle field.
    let mut buf = vec![0u64; bytes.div_ceil(8)];
    let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: `buf` is zeroed, aligned and large enough for the header and the name + NUL.
    unsafe {
        (*info).Anonymous.ReplaceIfExists = replace;
        (*info).RootDirectory = dir;
        (*info).FileNameLength = (name.len() * 2) as u32;
        let dst = buf.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), dst, name.len());
    }
    if !dir.is_null() {
        let mut io_status = IO_STATUS_BLOCK::default();
        // SAFETY: a valid handle, a writable status block and `bytes` bytes holding a
        // FILE_RENAME_INFORMATION (same layout, asserted above) whose root is a live handle.
        let status = unsafe {
            NtSetInformationFile(
                h.as_raw_handle() as HANDLE,
                &mut io_status,
                buf.as_ptr().cast(),
                bytes as u32,
                FileRenameInformation,
            )
        };
        return if status >= 0 {
            Ok(())
        } else {
            // SAFETY: a plain conversion of a status code.
            Err(io::Error::from_raw_os_error(
                unsafe { RtlNtStatusToDosError(status) } as i32,
            ))
        };
    }
    // SAFETY: a valid handle and a buffer of `bytes` bytes holding a FILE_RENAME_INFO.
    let ok = unsafe {
        SetFileInformationByHandle(
            h.as_raw_handle() as HANDLE,
            FileRenameInfo,
            buf.as_ptr().cast(),
            bytes as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Deletes the file behind `h` (opened with `DELETE`) when the handle closes; `Err` when the
/// system refused the mark (a read-only file, another handle without delete sharing).
pub(super) fn delete_on_close(h: &File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: a valid handle and a FILE_DISPOSITION_INFO.
    let ok = unsafe {
        SetFileInformationByHandle(
            h.as_raw_handle() as HANDLE,
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
