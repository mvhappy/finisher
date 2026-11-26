//! A file's identity on Windows (plan 8C Decision 10): `GetFileInformationByHandleEx` with
//! `FileIdInfo` (the volume serial and the 128-bit file id) and `FileBasicInfo` (the last write
//! and change times, 100 ns ticks since 1601, kept as ns since 1970). The file is opened with
//! `FILE_FLAG_OPEN_REPARSE_POINT`, so a symlink or junction is opened itself, never followed, and
//! refused as not a regular file, as `symlink_metadata` refuses it on Unix (#13).

// A model file in the model store, never a library path.
#![allow(clippy::disallowed_methods)]

use std::fs;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx,
};

use super::store::FileIdentity;

/// 100 ns ticks from 1601-01-01 to 1970-01-01.
const EPOCH_TICKS: i64 = 116_444_736_000_000_000;

fn ns(ticks: i64) -> i64 {
    ticks.saturating_sub(EPOCH_TICKS).saturating_mul(100)
}

pub fn identity(name: &str, path: &Path) -> io::Result<FileIdentity> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    let not_regular = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is not a regular file", path.display()),
        )
    };
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(not_regular());
    }
    let handle = file.as_raw_handle();
    let mut id = FILE_ID_INFO::default();
    let mut basic = FILE_BASIC_INFO::default();
    // SAFETY: `handle` is an open file handle for the duration of both calls; each buffer is
    // the struct the class names, with its own size.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            (&raw mut id).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        ) != 0
            && GetFileInformationByHandleEx(
                handle,
                FileBasicInfo,
                (&raw mut basic).cast(),
                size_of::<FILE_BASIC_INFO>() as u32,
            ) != 0
    };
    if !ok {
        return Err(io::Error::last_os_error());
    }
    // Any reparse point (a symlink, a junction, a cloud placeholder's tag) is not the file itself.
    if basic.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        // A cloud placeholder or a deduplicated file is refused too: its bytes can change when
        // Windows rehydrates it, so its identity proves nothing.
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{} is a reparse point (a link, a cloud placeholder or a deduplicated file), not a regular file",
                path.display()
            ),
        ));
    }
    Ok(FileIdentity {
        name: name.to_string(),
        size: meta.len(),
        mtime_ns: ns(basic.LastWriteTime),
        ctime_ns: ns(basic.ChangeTime),
        dev: id.VolumeSerialNumber,
        ino: u128::from_le_bytes(id.FileId.Identifier),
    })
}
