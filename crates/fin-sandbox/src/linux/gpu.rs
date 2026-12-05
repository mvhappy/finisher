//! The worker profile's base GPU rows on Linux (spec §8.10, plan 7C Decision 8): render nodes
//! read-write, the rest of `/dev/dri` read-only, and the files the Vulkan loader and the
//! driver read, from `data/linux/gpu.txt`. Sub-project 6 passes them in
//! `WorkerInput.devices` for its GPU kinds.
//!
//! A driver named by the environment (review of 6B-1 Task 14): when this process's environment
//! names Vulkan ICD manifests ([`ICD_VARS`]: `VK_ICD_FILENAMES`, `VK_DRIVER_FILES`,
//! `VK_ADD_DRIVER_FILES`, which `finisherd` passes to its media workers), each manifest and the
//! driver library it names are granted read-only, canonical, the files only (never their
//! directories). A directory entry grants the `.json` manifests directly in it; a library named
//! without a `/` is found by the dynamic loader in the system paths the list already grants.
//!
//! A real adapter (6E Task 22, #823): the driver reads its PCI device's sysfs attributes
//! (`uevent`, `vendor`, `device`, `revision`, `subsystem_*`, `boot_vga`) to identify it; Mesa's
//! ANV on an Intel UHD 630 lists no device without them, and the worker renders on lavapipe.
//! Each render node's own PCI device directory is granted read-only ([`render_node_devices`]),
//! found through `/sys/dev/char/<major>:<minor>/device` for a DRM node (major 226) only when
//! every component below `/sys/devices` names a PCI host bridge then PCI functions; never the
//! rest of the PCI tree, a `card*` node's device, or a device on another bus (USB, virtio, a
//! platform child) even when it sits under a PCI controller. Landlock grants no write, so the
//! directory's writable attributes (`remove`, `reset`, `enable`, …) stay refused, and file
//! modes still apply (`resource*` and most of `config` are root's).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::policy::{DeviceAccess, DeviceRule};

const GPU_LINUX: &str = include_str!("../../data/linux/gpu.txt");

/// The Vulkan loader's variables naming ICD manifests (older loaders read only the first).
pub const ICD_VARS: [&str; 3] = ["VK_ICD_FILENAMES", "VK_DRIVER_FILES", "VK_ADD_DRIVER_FILES"];

/// The largest manifest read (a real one is a few hundred bytes).
const MANIFEST_CAP: u64 = 64 << 10;

/// Where a render node's sysfs entry is: `<SYS_CHAR>/<major>:<minor>`.
const SYS_CHAR: &str = "/sys/dev/char";
/// Where the kernel's devices are: a PCI device is under one of its `pci<domain>:<bus>`.
const SYS_DEVICES: &str = "/sys/devices";

/// The rows of `data/linux/gpu.txt` that exist on this host, each render node's PCI device
/// directory and the ICD files this process's environment names, canonical, one per path (the
/// widest access wins), sorted.
pub fn devices() -> Vec<DeviceRule> {
    let mut base = rows(GPU_LINUX);
    base.extend(render_node_devices(
        Path::new("/dev/dri"),
        Path::new(SYS_CHAR),
        Path::new(SYS_DEVICES),
    ));
    with_icds(base, &icd_files(|k| std::env::var_os(k)))
}

/// The DRM character devices' major number (`DRM_MAJOR`).
const DRM_MAJOR: u32 = 226;

/// The PCI device directory of each render node in `dri`, read-only (module docs).
fn render_node_devices(dri: &Path, sys_char: &Path, sys_devices: &Path) -> Vec<DeviceRule> {
    render_nodes_with(dri, char_id, sys_char, sys_devices)
}

/// [`render_node_devices`] with `id_of` reading a node's `(major, minor)` (a seam for tests).
fn render_nodes_with(
    dri: &Path,
    id_of: impl Fn(&Path) -> Option<(u32, u32)>,
    sys_char: &Path,
    sys_devices: &Path,
) -> Vec<DeviceRule> {
    let Ok(rd) = std::fs::read_dir(dri) else {
        return vec![];
    };
    let mut out: Vec<DeviceRule> = rd
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("renderD"))
        .filter_map(|e| id_of(&e.path()))
        .filter(|(major, _)| *major == DRM_MAJOR)
        .filter_map(|(major, minor)| {
            pci_device_of(&format!("{major}:{minor}"), sys_char, sys_devices)
        })
        .map(|path| DeviceRule {
            path,
            access: DeviceAccess::Read,
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

/// `(major, minor)` of the character device at `p` (not following a link).
fn char_id(p: &Path) -> Option<(u32, u32)> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let m = std::fs::symlink_metadata(p).ok()?;
    if !m.file_type().is_char_device() {
        return None;
    }
    let r = m.rdev();
    Some((libc::major(r), libc::minor(r)))
}

/// The canonical directory `<sys_char>/<id>/device` names, when it is a PCI function: below
/// `sys_devices`, a host bridge `pci<domain>:<bus>` then one or more PCI functions
/// `<domain>:<bus>:<device>.<function>` (bridges, then the GPU) and nothing else. A USB,
/// virtio or platform device under a PCI controller, the bridge itself and a file grant nothing.
fn pci_device_of(id: &str, sys_char: &Path, sys_devices: &Path) -> Option<PathBuf> {
    let dir = std::fs::canonicalize(sys_char.join(id).join("device")).ok()?;
    let mut parts = dir.strip_prefix(sys_devices).ok()?.components();
    let name = |c: std::path::Component<'_>| c.as_os_str().to_str().map(str::to_owned);
    let root = name(parts.next()?)?;
    let functions: Vec<String> = parts.map(name).collect::<Option<_>>()?;
    let pci = is_host_bridge(&root) && !functions.is_empty();
    (pci && functions.iter().all(|f| is_pci_function(f)) && dir.is_dir()).then_some(dir)
}

/// `pci<domain>:<bus>`: a hex domain of 4 or more digits (Intel VMD's have 5), a 2-digit bus.
fn is_host_bridge(s: &str) -> bool {
    s.strip_prefix("pci")
        .and_then(|r| r.split_once(':'))
        .is_some_and(|(domain, bus)| hex(domain, 4..) && hex(bus, 2..=2))
}

/// `<domain>:<bus>:<device>.<function>`: hex domain (4+), bus and device (2), function 0–7.
fn is_pci_function(s: &str) -> bool {
    let Some((rest, function)) = s.rsplit_once('.') else {
        return false;
    };
    let parts: Vec<&str> = rest.split(':').collect();
    matches!(parts.as_slice(), [domain, bus, device]
        if hex(domain, 4..) && hex(bus, 2..=2) && hex(device, 2..=2))
        && matches!(function.as_bytes(), [b'0'..=b'7'])
}

/// Whether `s` is lowercase or uppercase hex digits only, its length in `len`.
fn hex(s: &str, len: impl std::ops::RangeBounds<usize>) -> bool {
    len.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn with_icds(rows: Vec<DeviceRule>, icds: &[PathBuf]) -> Vec<DeviceRule> {
    let mut out: BTreeMap<PathBuf, DeviceAccess> = BTreeMap::new();
    for d in rows {
        let e = out.entry(d.path).or_insert(d.access);
        *e = (*e).max(d.access);
    }
    for p in icds {
        out.entry(p.clone()).or_insert(DeviceAccess::Read);
    }
    out.into_iter()
        .map(|(path, access)| DeviceRule { path, access })
        .collect()
}

/// The manifests the [`ICD_VARS`] of `env` name and the libraries they name: canonical regular
/// files that exist, sorted, without duplicates. Anything unreadable or malformed grants nothing.
fn icd_files(env: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut out = std::collections::BTreeSet::new();
    for var in ICD_VARS {
        let Some(value) = env(var) else { continue };
        for entry in std::env::split_paths(&value) {
            if !entry.is_absolute() {
                continue;
            }
            for manifest in manifests(&entry) {
                let Some(canonical) = regular(&manifest) else {
                    continue;
                };
                out.insert(canonical);
                if let Some(lib) = library_of(&manifest).and_then(|l| regular(&l)) {
                    out.insert(lib);
                }
            }
        }
    }
    out.into_iter().collect()
}

/// `entry` itself, or the `.json` files directly in it when it is a directory.
fn manifests(entry: &Path) -> Vec<PathBuf> {
    if !entry.is_dir() {
        return vec![entry.to_path_buf()];
    }
    let Ok(rd) = std::fs::read_dir(entry) else {
        return vec![];
    };
    let mut v: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    v.sort();
    v
}

/// `p` canonical, when it is a regular file.
fn regular(p: &Path) -> Option<PathBuf> {
    let c = std::fs::canonicalize(p).ok()?;
    c.metadata().ok()?.is_file().then_some(c)
}

/// The driver library `manifest` names (`ICD.library_path`), as the loader resolves it: a path
/// with a `/` relative to the manifest's directory; a bare name is the dynamic loader's (none).
fn library_of(manifest: &Path) -> Option<PathBuf> {
    let mut text = String::new();
    std::fs::File::open(manifest)
        .ok()?
        .take(MANIFEST_CAP)
        .read_to_string(&mut text)
        .ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let lib = v.get("ICD")?.get("library_path")?.as_str()?;
    if !lib.contains('/') {
        return None;
    }
    let lib = Path::new(lib);
    Some(if lib.is_absolute() {
        lib.to_path_buf()
    } else {
        manifest.parent()?.join(lib)
    })
}

fn rows(text: &str) -> Vec<DeviceRule> {
    let mut out: BTreeMap<PathBuf, DeviceAccess> = BTreeMap::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let Some((access, path)) = line.split_once(' ') else {
            continue;
        };
        let access = match access {
            "rw" => DeviceAccess::ReadWrite,
            _ => DeviceAccess::Read,
        };
        for p in expand(path.trim()) {
            // A row the host does not have grants nothing; a link is granted at its target.
            let Ok(p) = std::fs::canonicalize(&p) else {
                continue;
            };
            let e = out.entry(p).or_insert(access);
            *e = (*e).max(access);
        }
    }
    out.into_iter()
        .map(|(path, access)| DeviceRule { path, access })
        .collect()
}

/// `dir/prefix*` → the entries of `dir` starting with `prefix`; anything else → itself.
fn expand(pattern: &str) -> Vec<PathBuf> {
    let Some(stem) = pattern.strip_suffix('*') else {
        return vec![PathBuf::from(pattern)];
    };
    let p = Path::new(stem);
    let (Some(dir), Some(prefix)) = (p.parent(), p.file_name()) else {
        return vec![];
    };
    let prefix = prefix.to_string_lossy();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return vec![];
    };
    rd.filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with(&*prefix))
        .map(|e| e.path())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A render node's PCI function directory is granted read-only, found through its
    /// `<major>:<minor>` link; anything else under or beside the PCI tree grants nothing: a
    /// platform device, a PCI host bridge, a USB, virtio or platform child of a PCI device, a
    /// file, a missing entry and a link out of the device tree (6E Task 22, #823; review).
    #[test]
    fn a_render_nodes_pci_device_directory_is_granted() {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        let (chars, devs) = (root.join("char"), root.join("devices"));
        let link = |id: &str, to: &Path| {
            std::fs::create_dir_all(chars.join(id)).unwrap();
            std::os::unix::fs::symlink(to, chars.join(id).join("device")).unwrap();
        };
        let granted = [
            "pci0000:00/0000:00:1c.0/0000:01:00.0",
            "pci0000:00/0000:00:02.0",
            "pci10000:e0/10000:e0:01.0",
        ];
        let refused = [
            "platform/gpu.0",
            "pci0000:00",
            "pci0000:00/0000:00:14.0/usb1/1-1/1-1:1.0",
            "pci0000:00/0000:00:01.0/0000:01:00.0/virtio0",
            "pci0000:00/QEMU0002:00",
            "pci-not-a-bus/0000:00:02.0",
            "pci0000:00/0000:00:02.8",
        ];
        for (n, p) in granted.iter().chain(&refused).enumerate() {
            std::fs::create_dir_all(devs.join(p)).unwrap();
            link(&format!("226:{n}"), &devs.join(p));
        }
        std::fs::create_dir_all(root.join("etc")).unwrap();
        link("226:90", &root.join("etc"));
        std::fs::write(devs.join("pci0000:00/0000:00:03.0"), b"").unwrap();
        link("226:91", &devs.join("pci0000:00/0000:00:03.0"));
        for (n, p) in granted.iter().enumerate() {
            let got = pci_device_of(&format!("226:{n}"), &chars, &devs);
            assert_eq!(got, Some(devs.join(p)), "{p}");
        }
        for (n, p) in refused.iter().enumerate() {
            let id = format!("226:{}", n + granted.len());
            assert_eq!(pci_device_of(&id, &chars, &devs), None, "{p}");
        }
        for id in ["226:90", "226:91", "226:99"] {
            assert_eq!(pci_device_of(id, &chars, &devs), None, "{id}");
        }
    }

    /// Render nodes only (not `card*`), DRM's major only, one row per device directory,
    /// sorted; a node's `(major, minor)` is read without following a link.
    #[test]
    fn render_nodes_are_scanned_by_name_and_major() {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        let (dri, chars, devs) = (root.join("dri"), root.join("char"), root.join("devices"));
        let (a, b) = (
            "pci0000:00/0000:00:02.0",
            "pci0000:00/0000:00:1c.0/0000:01:00.0",
        );
        for (id, p) in [("226:128", a), ("226:129", b), ("226:0", a), ("1:3", b)] {
            std::fs::create_dir_all(devs.join(p)).unwrap();
            std::fs::create_dir_all(chars.join(id)).unwrap();
            std::os::unix::fs::symlink(devs.join(p), chars.join(id).join("device")).unwrap();
        }
        std::fs::create_dir_all(&dri).unwrap();
        let ids = [
            ("renderD129", (226, 129)),
            ("renderD128", (226, 128)),
            ("renderD130", (226, 128)),
            ("card0", (226, 0)),
            ("renderD131", (1, 3)),
        ];
        for (n, _) in ids {
            std::fs::write(dri.join(n), b"").unwrap();
        }
        let id_of = |p: &Path| {
            let n = p.file_name()?.to_str()?;
            ids.iter().find(|(m, _)| *m == n).map(|(_, id)| *id)
        };
        let got: Vec<PathBuf> = render_nodes_with(&dri, id_of, &chars, &devs)
            .into_iter()
            .inspect(|r| assert_eq!(r.access, DeviceAccess::Read))
            .map(|r| r.path)
            .collect();
        assert_eq!(got, vec![devs.join(a), devs.join(b)]);
        // The real reader: plain files and a link to a character device are no node.
        assert!(render_node_devices(&dri, &chars, &devs).is_empty());
        std::os::unix::fs::symlink("/dev/null", root.join("null")).unwrap();
        assert_eq!(char_id(&root.join("null")), None);
        assert_eq!(char_id(Path::new("/dev/null")), Some((1, 3)));
    }

    /// On this host, the rows hold exactly the PCI directories the render nodes' `device`
    /// links name in `/sys/class/drm` (another route than [`render_node_devices`]' own), each
    /// read-only, and nothing else of the PCI tree (a host without one checks the latter).
    #[test]
    fn this_hosts_render_nodes_pci_devices_are_granted_and_nothing_else_of_pci() {
        let got = devices();
        let pci: Vec<&DeviceRule> = got
            .iter()
            .filter(|r| {
                r.path.starts_with(SYS_DEVICES) && !r.path.starts_with("/sys/devices/system")
            })
            .collect();
        let mut want: Vec<PathBuf> = std::fs::read_dir("/sys/class/drm")
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("renderD"))
            .filter_map(|e| std::fs::canonicalize(e.path().join("device")).ok())
            .filter(|p| {
                p.strip_prefix(SYS_DEVICES)
                    .is_ok_and(|r| r.to_string_lossy().starts_with("pci"))
            })
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(is_pci_function)
            })
            .collect();
        want.sort();
        want.dedup();
        let pci_paths: Vec<PathBuf> = pci.iter().map(|r| r.path.clone()).collect();
        assert_eq!(pci_paths, want);
        assert!(pci.iter().all(|r| r.access == DeviceAccess::Read));
    }

    /// A path twice among the base rows keeps the widest access, in either order (review).
    #[test]
    fn a_duplicate_row_keeps_the_widest_access() {
        let row = |access| DeviceRule {
            path: PathBuf::from("/dev/dri/renderD128"),
            access,
        };
        for pair in [
            [row(DeviceAccess::Read), row(DeviceAccess::ReadWrite)],
            [row(DeviceAccess::ReadWrite), row(DeviceAccess::Read)],
        ] {
            assert_eq!(
                with_icds(pair.to_vec(), &[]),
                vec![row(DeviceAccess::ReadWrite)]
            );
        }
    }

    #[test]
    fn rows_are_canonical_and_deduplicated() {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        std::fs::create_dir_all(root.join("dri")).unwrap();
        for f in ["renderD128", "renderD129", "card0"] {
            std::fs::write(root.join("dri").join(f), b"").unwrap();
        }
        std::os::unix::fs::symlink(root.join("dri"), root.join("link")).unwrap();
        let text = format!(
            "# c\nrw {r}/dri/renderD*\nr {r}/dri\nr {r}/link\nr {r}/missing\n",
            r = root.display()
        );
        let got = rows(&text);
        assert_eq!(
            got,
            vec![
                DeviceRule {
                    path: root.join("dri"),
                    access: DeviceAccess::Read
                },
                DeviceRule {
                    path: root.join("dri/renderD128"),
                    access: DeviceAccess::ReadWrite
                },
                DeviceRule {
                    path: root.join("dri/renderD129"),
                    access: DeviceAccess::ReadWrite
                },
            ]
        );
    }

    #[test]
    fn icd_manifests_and_their_libraries_are_granted_as_files() {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        let drv = root.join("drv");
        std::fs::create_dir_all(drv.join("more")).unwrap();
        std::fs::write(drv.join("libsw.so"), b"").unwrap();
        std::fs::write(root.join("libabs.so"), b"").unwrap();
        let icd = |lib: &str| {
            format!(r#"{{"file_format_version":"1.0.0","ICD":{{"library_path":"{lib}"}}}}"#)
        };
        std::fs::write(drv.join("sw.json"), icd("./libsw.so")).unwrap();
        std::fs::write(
            drv.join("more/abs.json"),
            icd(&root.join("libabs.so").display().to_string()),
        )
        .unwrap();
        std::fs::write(drv.join("more/bare.json"), icd("libvulkan_lvp.so")).unwrap();
        std::fs::write(drv.join("more/notes.txt"), b"").unwrap();
        std::fs::write(drv.join("bad.json"), b"{not json").unwrap();
        // A link to a manifest: granted at its target, its library beside the link (as the loader).
        std::os::unix::fs::symlink(drv.join("sw.json"), root.join("link.json")).unwrap();
        let env = |k: &str| -> Option<OsString> {
            match k {
                "VK_ICD_FILENAMES" => Some(
                    format!(
                        "{}:relative.json:{}",
                        drv.join("sw.json").display(),
                        root.join("missing.json").display()
                    )
                    .into(),
                ),
                "VK_DRIVER_FILES" => Some(drv.join("more").into()),
                "VK_ADD_DRIVER_FILES" => Some(
                    format!(
                        "{}:{}",
                        drv.join("bad.json").display(),
                        root.join("link.json").display()
                    )
                    .into(),
                ),
                _ => None,
            }
        };
        assert_eq!(
            icd_files(env),
            vec![
                drv.join("bad.json"),
                drv.join("libsw.so"),
                drv.join("more/abs.json"),
                drv.join("more/bare.json"),
                drv.join("sw.json"),
                root.join("libabs.so"),
            ]
        );
        assert!(icd_files(|_| None).is_empty());
        // Merged with the list's rows: read-only files, never their directories; a listed path keeps its access.
        let rw = DeviceRule {
            path: drv.join("sw.json"),
            access: DeviceAccess::ReadWrite,
        };
        let got = with_icds(vec![rw.clone()], &icd_files(env));
        assert!(got.contains(&rw));
        assert!(got.contains(&DeviceRule {
            path: drv.join("libsw.so"),
            access: DeviceAccess::Read
        }));
        assert!(
            !got.iter()
                .any(|r| r.path == drv || r.path == drv.join("more"))
        );
    }

    #[test]
    fn the_shipped_list_parses() {
        for line in GPU_LINUX.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let (access, path) = line.split_once(' ').expect(line);
            assert!(["r", "rw"].contains(&access), "{line}");
            assert!(path.starts_with('/') && !path.ends_with('/'), "{line}");
        }
    }
}
