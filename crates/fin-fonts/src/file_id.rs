//! A cached file's identity, which a file renamed over its name changes (#495): the device and
//! inode on Unix; on Windows the volume serial number and file id. The creation time, which
//! this used before on Windows, does not change there: NTFS tunnelling gives a file created or
//! renamed onto a name freed in the last 15 s the old file's creation time.

use std::fs::{self, File};
use std::path::Path;
#[cfg(not(any(unix, windows)))]
use std::time::SystemTime;

#[cfg(unix)]
pub(crate) type FileId = (u64, u64);
/// `None`: the file system does not say (FAT, some redirectors), and nothing is reused on it
/// unhashed ([`usable`]). The serial in full, and which call answered (`true`: the 128-bit
/// `FileIdInfo`), so ids of the two kinds never compare equal.
#[cfg(windows)]
pub(crate) type FileId = Option<(u64, u128, bool)>;
#[cfg(not(any(unix, windows)))]
pub(crate) type FileId = Option<SystemTime>;

/// Whether `id` names the file: a verification is reused only under one (review of #495).
#[cfg(unix)]
pub(crate) fn usable(_id: &FileId) -> bool {
    true
}

#[cfg(not(unix))]
pub(crate) fn usable(id: &FileId) -> bool {
    id.is_some()
}

/// The identity of the file open as `file` (`meta` is its metadata).
#[cfg(unix)]
pub(crate) fn of_file(_file: &File, meta: &fs::Metadata) -> FileId {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

/// The identity of the file at `path` (`meta` is its metadata).
#[cfg(unix)]
pub(crate) fn of_path(_path: &Path, meta: &fs::Metadata) -> FileId {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

#[cfg(windows)]
pub(crate) fn of_file(file: &File, _meta: &fs::Metadata) -> FileId {
    win::id(file)
}

/// From a handle opened for attributes only, with every sharing mode, so a file another
/// process holds open still answers.
#[cfg(windows)]
pub(crate) fn of_path(path: &Path, _meta: &fs::Metadata) -> FileId {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let f = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .open(path)
        .ok()?;
    win::id(&f)
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn of_file(_file: &File, meta: &fs::Metadata) -> FileId {
    meta.created().ok()
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn of_path(_path: &Path, meta: &fs::Metadata) -> FileId {
    meta.created().ok()
}

#[cfg(windows)]
mod win {
    use std::fs::File;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ID_INFO, FileIdInfo, GetFileInformationByHandle,
        GetFileInformationByHandleEx,
    };

    /// The 128-bit `FileIdInfo` id (ReFS needs all of it), else the 64-bit file index; `None`
    /// when the serial number or the id is zero (unknown).
    pub(super) fn id(f: &File) -> super::FileId {
        let h = f.as_raw_handle() as _;
        // SAFETY: an all-zero FILE_ID_INFO is a valid value of that plain struct.
        let mut id: FILE_ID_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is open for the call; `id` is writable and its size is passed.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                h,
                FileIdInfo,
                (&raw mut id).cast(),
                std::mem::size_of::<FILE_ID_INFO>() as u32,
            )
        };
        if ok != 0 && id.VolumeSerialNumber != 0 && id.FileId.Identifier.iter().any(|b| *b != 0) {
            // The serial is 64 bits here but 32 in the older call: keep the low half so both agree.
            return Some((
                id.VolumeSerialNumber as u32,
                u128::from_le_bytes(id.FileId.Identifier),
            ));
        }
        // SAFETY: as above, for the older call.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is open; `info` is writable.
        let ok = unsafe { GetFileInformationByHandle(h, &mut info) };
        let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        (ok != 0 && info.dwVolumeSerialNumber != 0 && index != 0).then_some((
            u64::from(info.dwVolumeSerialNumber),
            u128::from(index),
            false,
        ))
    }
}
