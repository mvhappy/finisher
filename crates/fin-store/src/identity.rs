//! Identities the OS gives files, directories and the machine, for telling copies and clones
//! apart (plan Decision 6, the server-data lock's restart shortcut).
//!
//! - [`dir_identity`]: a directory as one object on disk, whatever path reaches it: device and
//!   inode on Unix; on Windows the volume serial number and the 128-bit file id
//!   (`FileIdInfo`, ReFS) or else the 64-bit file index, of the directory opened with
//!   `FILE_FLAG_BACKUP_SEMANTICS`. A zero volume serial or file index (FAT/exFAT, some
//!   redirectors) is unknown (`None`). A hard-linked copy (`cp -al`, rsnapshot) has new
//!   directories, so it is never the same directory.
//! - `file_identity` (Windows): a regular file the same way, for the scan cache (Unix takes
//!   device and inode from the listing itself).
//! - [`machine_id`]: the OS's machine id: `/etc/machine-id` (or `/var/lib/dbus/machine-id`)
//!   on Linux, the host UUID (`gethostuuid`, the IOPlatformUUID) on macOS, `MachineGuid`
//!   under `HKLM\SOFTWARE\Microsoft\Cryptography` on Windows. `None` when it cannot be read.

use std::path::Path;

#[cfg(unix)]
pub(crate) fn dir_identity(p: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(p).ok()?;
    (m.ino() != 0).then(|| format!("unix:{}:{}", m.dev(), m.ino()))
}

#[cfg(windows)]
pub(crate) fn dir_identity(p: &Path) -> Option<String> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
        .ok()?;
    Some(match win_id(&f)? {
        (serial, WinId::Full(id)) => {
            let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
            format!("win:{serial}:{hex}")
        }
        (serial, WinId::Index(index)) => format!("win:{serial}:{index:x}"),
    })
}

/// A Windows file id: the 128-bit `FileIdInfo` id (ReFS), or the 64-bit file index.
#[cfg(windows)]
enum WinId {
    Full([u8; 16]),
    Index(u64),
}

/// The volume serial number and file id of the file or directory open as `f`; `None` when
/// either is zero (unknown: FAT/exFAT, some redirectors).
#[cfg(windows)]
fn win_id(f: &std::fs::File) -> Option<(u64, WinId)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ID_INFO, FileIdInfo, GetFileInformationByHandle,
        GetFileInformationByHandleEx,
    };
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
        return Some((id.VolumeSerialNumber, WinId::Full(id.FileId.Identifier)));
    }
    // SAFETY: as above, for the older call.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(h, &mut info) };
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    (ok != 0 && info.dwVolumeSerialNumber != 0 && index != 0)
        .then_some((u64::from(info.dwVolumeSerialNumber), WinId::Index(index)))
}

/// A regular file's identity for the scan cache (`crate::scan`): on Windows the volume serial
/// number and file id, from a handle opened for attributes only (no data access, every
/// sharing mode, so a file another program holds open still answers). Unlike the creation
/// time, it changes when a file is renamed over the name, also within NTFS tunnelling's
/// 15 s or by `ReplaceFile`. `None`: unknown.
#[cfg(windows)]
pub(crate) fn file_identity(p: &Path) -> Option<(u64, u128)> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE,
    };
    let f = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
        .ok()?;
    Some(match win_id(&f)? {
        (serial, WinId::Full(id)) => (serial, u128::from_le_bytes(id)),
        (serial, WinId::Index(index)) => (serial, u128::from(index)),
    })
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn dir_identity(_p: &Path) -> Option<String> {
    None
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static MACHINE: std::cell::RefCell<Option<Option<String>>> = const { std::cell::RefCell::new(None) };
}

/// Test hook: on this thread, [`machine_id`] returns `id` (`None`: unreadable).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn set_machine_id_for_test(id: Option<&str>) {
    MACHINE.with(|m| *m.borrow_mut() = Some(id.map(str::to_string)));
}

pub(crate) fn machine_id() -> Option<String> {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(id) = MACHINE.with(|m| m.borrow().clone()) {
        return id;
    }
    os_machine_id().filter(|s| !s.is_empty())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn os_machine_id() -> Option<String> {
    ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .iter()
        .find_map(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.trim().to_string())
}

#[cfg(target_os = "macos")]
fn os_machine_id() -> Option<String> {
    let mut uuid = [0u8; 16];
    let wait = libc::timespec {
        tv_sec: 1,
        tv_nsec: 0,
    };
    // SAFETY: `uuid` is the 16 bytes the call fills; `wait` outlives the call.
    let rc = unsafe { libc::gethostuuid(uuid.as_mut_ptr(), &wait) };
    (rc == 0 && uuid.iter().any(|b| *b != 0))
        .then(|| uuid.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(windows)]
fn os_machine_id() -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW,
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (
        wide(r"SOFTWARE\Microsoft\Cryptography"),
        wide("MachineGuid"),
    );
    let mut buf = [0u16; 128];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: the strings are NUL-terminated and `buf`/`len` describe a writable buffer.
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if rc != 0 {
        return None;
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    windows
)))]
fn os_machine_id() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The OS's own id, in the shape each source gives (spec §3.13 item 9).
    #[test]
    fn the_machine_id_is_the_oss_own() {
        let id = os_machine_id().expect("readable on the test machines");
        #[cfg(target_os = "linux")]
        {
            let file = std::fs::read_to_string("/etc/machine-id")
                .or_else(|_| std::fs::read_to_string("/var/lib/dbus/machine-id"))
                .unwrap();
            assert_eq!(id, file.trim());
        }
        // systemd's 32 hex digits; macOS: the 16-byte host UUID in hex.
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        assert!(
            id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "{id}"
        );
        // `MachineGuid`: a GUID without braces.
        #[cfg(windows)]
        assert!(
            id.len() == 36
                && id.split('-').map(str::len).eq([8, 4, 4, 4, 12])
                && id.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit()),
            "{id}"
        );
    }

    /// One directory whatever the spelling, kept across a rename, another for a sibling.
    #[test]
    fn a_directory_keeps_its_identity_and_a_sibling_has_another() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let id = dir_identity(&a).expect("known on the test machines' disks");
        assert_eq!(dir_identity(&a.join(".")), Some(id.clone()));
        assert_eq!(
            dir_identity(&std::fs::canonicalize(&a).unwrap()),
            Some(id.clone())
        );
        assert_ne!(dir_identity(&b), Some(id.clone()));
        let moved = tmp.path().join("moved");
        std::fs::rename(&a, &moved).unwrap();
        assert_eq!(dir_identity(&moved), Some(id));
    }
}
