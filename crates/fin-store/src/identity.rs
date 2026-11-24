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
//! - [`instance`] (spec §4.9.1 "Clones mint a server id at first run"): clone signals the
//!   machine id misses (an image's baked-in `/etc/machine-id`, an un-sysprepped VM). The
//!   server id belongs to the server-data directory ([`dir_identity`]); these values name why
//!   a copied directory is renewed, and a container id that differs on the same directory is
//!   a recreated container, which keeps the id (`server_id::server_identity`). On Linux only,
//!   each field `None` when absent or unreadable:
//!   - the container id: the 64-hex id a runtime (Docker, containerd/CRI, CRI-O, Podman) gives
//!     the container, found as the last 64-hex component of a `/proc/self/cgroup` path, bare
//!     (`/docker/<id>`, cgroup v1, Kubernetes) or as a scope (`docker-<id>.scope`,
//!     `cri-containerd-`, `crio-`, `libpod-`); with a cgroup namespace (`0::/`, cgroup v2) the
//!     path names nothing, so `/proc/self/mountinfo` is read: the runtime's bind mount of
//!     `/etc/hostname`, `/etc/hosts` or `/etc/resolv.conf` from a `containers/<id>`,
//!     `overlay-containers/<id>` or (CRI, the pod's sandbox) `sandboxes/<id>` directory;
//!   - `/sys/class/dmi/id/product_uuid`, the hypervisor's or firmware's system UUID, which a
//!     hypervisor renews in a clone. Usually readable by root only. Firmware placeholders (one
//!     repeated digit, not a UUID) are `None`.
//!
//!   [`InstanceProbe`] names the files read, so tests give their own.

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

/// What the server id's clone check reads of the server-data directory (spec 4 §4.9.1,
/// #408): [`dir_identity`], the birth time (`born`: ns since the epoch, Linux `statx`
/// `btime`) and the filesystem id (`fs`: Linux `statfs` `f_fsid`). A re-attached volume or a
/// renumbering reboot keeps the birth time, and on ext4 and Btrfs (derived from the
/// filesystem UUID, and the subvolume) the filesystem id; a copy (`cp -a`, `rsync -a`) gets a
/// new birth time, and a copy onto another volume or a Btrfs snapshot another filesystem
/// id. On XFS the filesystem id follows the device number. Each `None` off Linux and where
/// the filesystem does not say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DirOrigin {
    pub dir: Option<String>,
    pub born: Option<String>,
    pub fs: Option<String>,
}

/// [`DirOrigin`] of `p` (the test hook's value when set).
pub(crate) fn dir_origin(p: &Path) -> DirOrigin {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(d) = DIR.with(|d| d.borrow().clone()) {
        return d;
    }
    DirOrigin {
        dir: dir_identity(p),
        born: dir_born(p),
        fs: dir_fs(p),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn dir_born(p: &Path) -> Option<String> {
    // `created` fails where statx gives no birth time.
    let t = std::fs::metadata(p).ok()?.created().ok()?;
    let ns = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    (ns != 0).then(|| ns.to_string())
}

#[cfg(target_os = "linux")]
fn dir_fs(p: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    // SAFETY: an all-zero `statfs` is a valid value of that plain struct.
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a NUL-terminated path and `st` is writable for the call.
    if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    // SAFETY: `fsid_t` is two `c_int`s (its fields are private in `libc`).
    let v: [libc::c_int; 2] = unsafe { std::mem::transmute(st.f_fsid) };
    (v != [0, 0]).then(|| format!("{:08x}{:08x}", v[0] as u32, v[1] as u32))
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn dir_born(_p: &Path) -> Option<String> {
    None
}

#[cfg(not(target_os = "linux"))]
fn dir_fs(_p: &Path) -> Option<String> {
    None
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static DIR: std::cell::RefCell<Option<DirOrigin>> = const { std::cell::RefCell::new(None) };
}

/// Test hook: on this thread, the server id's clone check reads directory identity `dir`
/// (`unix:<dev>:<ino>`), birth time `born` and filesystem id `fs` for any server data;
/// `None` for `dir` clears the hook.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn set_dir_identity_for_test(dir: Option<&str>, born: Option<&str>, fs: Option<&str>) {
    let o = |v: Option<&str>| v.map(str::to_string);
    DIR.with(|d| {
        *d.borrow_mut() = dir.map(|_| DirOrigin {
            dir: o(dir),
            born: o(born),
            fs: o(fs),
        })
    });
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

/// This process's instance: the container it runs in and the hypervisor's (or firmware's)
/// system UUID (module docs). `None` fields: none, or not readable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Instance {
    pub container: Option<String>,
    pub product_uuid: Option<String>,
}

/// Where [`instance`] reads from: the OS's files, or a test's.
#[derive(Debug, Clone)]
pub(crate) struct InstanceProbe {
    pub cgroup: std::path::PathBuf,
    pub mountinfo: std::path::PathBuf,
    pub product_uuid: std::path::PathBuf,
}

impl InstanceProbe {
    /// The Linux files; on other OSes nothing (no container ids, no DMI file).
    fn os() -> Option<Self> {
        cfg!(any(target_os = "linux", target_os = "android")).then(|| Self {
            cgroup: "/proc/self/cgroup".into(),
            mountinfo: "/proc/self/mountinfo".into(),
            product_uuid: "/sys/class/dmi/id/product_uuid".into(),
        })
    }

    pub(crate) fn read(&self) -> Instance {
        let text = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
        let uuid = std::fs::read_to_string(&self.product_uuid)
            .ok()
            .and_then(|s| {
                let u = s.trim().to_ascii_lowercase();
                let hex: Vec<u8> = u.bytes().filter(|b| *b != b'-').collect();
                // Firmware placeholders (all zeros, all ones, "Not Settable") are no identity.
                let real = hex.len() == 32
                    && hex.iter().all(u8::is_ascii_hexdigit)
                    && hex.iter().any(|b| *b != hex[0]);
                real.then_some(u)
            });
        Instance {
            container: container_id(&text(&self.cgroup), &text(&self.mountinfo)),
            product_uuid: uuid,
        }
    }
}

/// A container runtime's 64-hex id, lowercased.
fn container_hex(s: &str) -> Option<String> {
    (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}

/// The container id in `/proc/self/cgroup` (`cgroup`) or else `/proc/self/mountinfo`
/// (module docs).
pub(crate) fn container_id(cgroup: &str, mountinfo: &str) -> Option<String> {
    // cgroup lines are `<id>:<controllers>:<path>`; the path's last 64-hex component, bare
    // (`/docker/<id>`, `/kubepods/.../<id>`) or as a systemd scope (`docker-<id>.scope`).
    let from_cgroup = cgroup.lines().find_map(|line| {
        let path = line.splitn(3, ':').nth(2)?;
        path.split('/').rev().find_map(|part| {
            let part = part.strip_suffix(".scope").unwrap_or(part);
            let id = part.rsplit('-').next().unwrap_or(part);
            container_hex(id)
        })
    });
    if from_cgroup.is_some() {
        return from_cgroup;
    }
    // mountinfo lines are `<id> <parent> <dev> <root> <mount point> ...`: the runtime's bind
    // mounts of the files it writes per container name the container's directory.
    mountinfo.lines().find_map(|line| {
        let mut fields = line.split(' ').skip(3);
        let (root, point) = (fields.next()?, fields.next()?);
        if !matches!(point, "/etc/hostname" | "/etc/hosts" | "/etc/resolv.conf") {
            return None;
        }
        let parts: Vec<&str> = root.split('/').collect();
        parts.windows(2).find_map(|w| {
            matches!(w[0], "containers" | "overlay-containers" | "sandboxes")
                .then(|| container_hex(w[1]))
                .flatten()
        })
    })
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static INSTANCE: std::cell::RefCell<Option<Instance>> = const { std::cell::RefCell::new(None) };
}

/// Test hook: on this thread, [`instance`] returns these (`None`: none, or unreadable).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn set_instance_for_test(container: Option<&str>, product_uuid: Option<&str>) {
    INSTANCE.with(|i| {
        *i.borrow_mut() = Some(Instance {
            container: container.map(str::to_string),
            product_uuid: product_uuid.map(str::to_string),
        })
    });
}

pub(crate) fn instance() -> Instance {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(i) = INSTANCE.with(|i| i.borrow().clone()) {
        return i;
    }
    InstanceProbe::os().map(|p| p.read()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "4f1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f8";

    /// #408: a directory's birth time is stable, and a copy has another one.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_copied_directory_has_another_birth_time() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a");
        std::fs::create_dir(&a).unwrap();
        set_dir_identity_for_test(None, None, None);
        let Some(born) = dir_born(&a) else {
            return; // a filesystem without birth times
        };
        assert_eq!(dir_born(&a), Some(born.clone()), "stable");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let b = tmp.path().join("b");
        std::fs::create_dir(&b).unwrap();
        assert_ne!(dir_born(&b), Some(born));
    }

    /// cgroup v1 as Docker, Kubernetes and systemd-managed Docker write it.
    #[test]
    fn the_container_id_is_read_from_cgroup_v1() {
        let docker = format!(
            "12:memory:/docker/{HEX}\n11:cpu,cpuacct:/docker/{HEX}\n1:name=systemd:/docker/{HEX}\n"
        );
        assert_eq!(container_id(&docker, "").as_deref(), Some(HEX));
        let kube =
            format!("4:pids:/kubepods/burstable/pod0b7e3a2c-1d2f-4a5b-8c9d-0e1f2a3b4c5d/{HEX}\n");
        assert_eq!(container_id(&kube, "").as_deref(), Some(HEX));
        let scope = format!("3:devices:/system.slice/docker-{HEX}.scope\n");
        assert_eq!(container_id(&scope, "").as_deref(), Some(HEX));
    }

    /// cgroup v2 without a cgroup namespace names the container's scope.
    #[test]
    fn the_container_id_is_read_from_cgroup_v2_scopes() {
        for prefix in ["docker-", "cri-containerd-", "crio-", "libpod-"] {
            let line = format!(
                "0::/kubepods.slice/kubepods-besteffort.slice/kubepods-besteffort-pod1.slice/{prefix}{HEX}.scope\n"
            );
            assert_eq!(container_id(&line, "").as_deref(), Some(HEX), "{prefix}");
        }
        let upper = format!("0::/docker/{}\n", HEX.to_ascii_uppercase());
        assert_eq!(container_id(&upper, "").as_deref(), Some(HEX), "lowercased");
    }

    /// With a cgroup namespace (`0::/`), the runtime's bind mounts of /etc/hostname,
    /// /etc/hosts and /etc/resolv.conf still name the container.
    #[test]
    fn the_container_id_is_read_from_mountinfo_when_cgroup_is_namespaced() {
        let docker = format!(
            "736 735 0:150 / / rw,relatime master:1 - overlay overlay rw\n\
             750 736 259:1 /var/lib/docker/containers/{HEX}/resolv.conf /etc/resolv.conf rw,relatime - ext4 /dev/root rw\n"
        );
        assert_eq!(container_id("0::/\n", &docker).as_deref(), Some(HEX));
        let podman = format!(
            "60 50 0:40 /containers/storage/overlay-containers/{HEX}/userdata/hostname /etc/hostname rw - tmpfs tmpfs rw\n"
        );
        assert_eq!(container_id("0::/\n", &podman).as_deref(), Some(HEX));
        let cri = format!(
            "61 50 259:1 /var/lib/containerd/io.containerd.grpc.v1.cri/sandboxes/{HEX}/hosts /etc/hosts rw - ext4 /dev/root rw\n"
        );
        assert_eq!(container_id("0::/\n", &cri).as_deref(), Some(HEX));
    }

    /// A host process has no container id, and a container path mounted elsewhere is no clue.
    #[test]
    fn a_host_has_no_container_id() {
        let host = "0::/user.slice/user-1000.slice/session-3.scope\n";
        let mounts = format!(
            "29 1 259:1 / / rw,relatime shared:1 - ext4 /dev/root rw\n\
             90 29 259:1 /var/lib/docker/containers/{HEX} /mnt/inspect rw - ext4 /dev/root rw\n"
        );
        assert_eq!(container_id(host, &mounts), None);
        assert_eq!(container_id("12:memory:/docker/not-an-id\n", ""), None);
        assert_eq!(
            container_id(&format!("0::/docker/{}\n", &HEX[..63]), ""),
            None
        );
    }

    /// The probe reads its three files; an unreadable DMI file (root-only) is `None`.
    #[test]
    fn the_probe_reads_the_container_and_the_dmi_product_uuid() {
        let tmp = tempfile::tempdir().unwrap();
        let probe = InstanceProbe {
            cgroup: tmp.path().join("cgroup"),
            mountinfo: tmp.path().join("mountinfo"),
            product_uuid: tmp.path().join("product_uuid"),
        };
        assert_eq!(probe.read(), Instance::default(), "nothing readable");
        std::fs::write(&probe.cgroup, format!("0::/docker/{HEX}\n")).unwrap();
        std::fs::write(&probe.mountinfo, "").unwrap();
        std::fs::write(
            &probe.product_uuid,
            "4C4C4544-0042-3510-8048-B4C04F4E4B32\n",
        )
        .unwrap();
        assert_eq!(
            probe.read(),
            Instance {
                container: Some(HEX.to_string()),
                product_uuid: Some("4c4c4544-0042-3510-8048-b4c04f4e4b32".to_string()),
            }
        );
        // Placeholders some firmwares ship are no identity.
        for junk in [
            "00000000-0000-0000-0000-000000000000",
            "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF",
            "Not Settable",
            "",
        ] {
            std::fs::write(&probe.product_uuid, junk).unwrap();
            assert_eq!(probe.read().product_uuid, None, "{junk}");
        }
    }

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
