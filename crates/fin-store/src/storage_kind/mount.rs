//! What a Linux mount's options say about its client's caches (spec 4 §3.6): the NFS
//! directory attribute cache, which bounds how long a listing can miss another server's new
//! files ([`super::DirCache`]), and the cifs and NFS options that let the client serve the
//! lease files from a cache longer than the lease's timing allows (`MOUNT_CACHE_UNSAFE`).
//!
//! Pure functions over `/proc/self/mountinfo` text, tested on every OS; `probe::mount_facts`
//! reads the table on Linux (elsewhere a folder has no [`MountFacts`]).

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::path_under;

/// The mount containing a path, as one line of `/proc/self/mountinfo` describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub mount_point: PathBuf,
    pub fstype: String,
    /// The per-mount options, then the file system's own, in order. NFS prints `acregmin`,
    /// `acregmax`, `acdirmin` and `acdirmax` only when they differ from the kernel defaults,
    /// and never `actimeo` (it shows as the four); cifs prints its cache options (`cache`,
    /// `actimeo` or `acregmax` and `acdirmax`, `closetimeo`), defaults included.
    pub options: Vec<String>,
}

/// Decodes the mount table's `\040`-style octal escapes.
fn unescape(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let oct = (b[i] == b'\\' && i + 3 < b.len())
            .then(|| std::str::from_utf8(&b[i + 1..i + 4]).ok())
            .flatten()
            .and_then(|o| u8::from_str_radix(o, 8).ok());
        match oct {
            Some(v) => {
                out.push(v);
                i += 4;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One parsed `/proc/self/mountinfo` line.
struct Line {
    id: String,
    parent: String,
    mount: Mount,
}

fn parse_line(line: &str) -> Option<Line> {
    // `id parent maj:min root mount-point options [optional...] - fstype source super-options`
    let f: Vec<&str> = line.split(' ').collect();
    let dash = f.iter().position(|x| *x == "-")?;
    let (id, parent, mount_point) = (f.first()?, f.get(1)?, f.get(4)?);
    let fstype = f.get(dash + 1)?;
    let options = [f.get(5), f.get(dash + 3)]
        .into_iter()
        .flatten()
        .flat_map(|o| o.split(','))
        .filter(|o| !o.is_empty())
        .map(unescape)
        .collect();
    Some(Line {
        id: id.to_string(),
        parent: parent.to_string(),
        mount: Mount {
            mount_point: PathBuf::from(unescape(mount_point)),
            fstype: fstype.to_string(),
            options,
        },
    })
}

/// The mount `path` resolves through in `/proc/self/mountinfo` text, followed as a path lookup
/// crosses mounts: from the root (a line whose parent is not listed), into the child mount
/// (by parent id) whose mount point the path reaches first, and on into the mounts on top of
/// that one. So a mount another one was later mounted over (on its own mount point, or on a
/// directory above it) is hidden, as it is from every lookup.
pub fn mount_of(mountinfo: &str, path: &Path) -> Option<Mount> {
    let lines: Vec<Line> = mountinfo.lines().filter_map(parse_line).collect();
    // The shallowest of `ls` the path is under; the last one listed among equals.
    fn first_reached<'a>(path: &Path, ls: impl Iterator<Item = &'a Line>) -> Option<&'a Line> {
        let depth = |l: &Line| l.mount.mount_point.components().count();
        ls.filter(|l| path_under(path, &l.mount.mount_point, false))
            .fold(None, |best, l| match best {
                Some(b) if depth(b) < depth(l) => Some(b),
                _ => Some(l),
            })
    }
    let ids: std::collections::HashSet<_> = lines.iter().map(|l| &l.id).collect();
    let roots = lines
        .iter()
        .filter(|l| l.parent == l.id || !ids.contains(&l.parent));
    let mut at = first_reached(path, roots)?;
    // Each step goes to a child; the bound only guards a table with a cycle.
    for _ in 0..lines.len() {
        let children = lines.iter().filter(|l| l.parent == at.id && l.id != at.id);
        match first_reached(path, children) {
            Some(child) => at = child,
            None => break,
        }
    }
    Some(at.mount.clone())
}

/// The kernel's `acdirmin` when a mount sets none (nfs(5): 30 s).
pub const NFS_ACDIRMIN_DEFAULT: Duration = Duration::from_secs(30);
/// The kernel's `acdirmax` when a mount sets none (nfs(5): 60 s).
pub const NFS_ACDIRMAX_DEFAULT: Duration = Duration::from_secs(60);

/// A Linux NFS client's directory caching, from its mount options (nfs(5), "Directory entry
/// caching" and the attribute-cache options).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NfsCache {
    /// The longest the client serves a directory's attributes (its mtime or change attribute,
    /// by which it notices that entries were added) from its cache, and so its cached listing
    /// and its cached negative lookups: the larger of `acdirmin` and `acdirmax`. A directory's
    /// attributes are cached for `acdirmin` after they change, the timeout doubling up to
    /// `acdirmax` while they do not (fs/nfs/inode.c); the kernel does not clamp one to the
    /// other. Measured (spec 4 §3.6): a negative lookup under a directory unchanged for 70 s
    /// lasted 60 s at the defaults, and 30 s with `acdirmax=20` alone. Zero under `noac`, or
    /// `acdirmin` and `acdirmax` both 0. With `acdirmin=0` alone the kernel caches nothing
    /// either (the timeout doubles from 0), but this keeps `acdirmax`: it only waits longer.
    pub dir_attr_max: Duration,
    /// Close-to-open coherence (`cto`, the default; `nocto` turns it off): opening a file
    /// or a directory first revalidates its attributes with the server, so a fresh
    /// `opendir` notices a changed directory at once. Informational: the wait does not rely
    /// on it, and `nocto` warns through [`unsafe_cache_options`].
    pub cto: bool,
}

/// The NFS client's directory caching under mount `options`, in order (in an option string
/// the later option wins, as the kernel parses them; the mount table lists each once). A
/// value that does not parse is ignored. Absent options are the kernel defaults: `acdirmin=30`,
/// `acdirmax=60`, `cto`, attribute caching on. `lookupcache` is not read: it does not bound a
/// listing (spec §3.6).
pub fn nfs_cache(options: &[String]) -> NfsCache {
    let (mut min, mut max) = (NFS_ACDIRMIN_DEFAULT, NFS_ACDIRMAX_DEFAULT);
    let (mut noac, mut cto) = (false, true);
    for o in options {
        let (key, value) = o.split_once('=').unwrap_or((o, ""));
        let secs = value.parse::<u64>().ok().map(Duration::from_secs);
        match (key, secs) {
            ("noac", _) => noac = true,
            ("ac", _) => noac = false,
            ("cto", _) => cto = true,
            ("nocto", _) => cto = false,
            ("actimeo", Some(v)) => (min, max) = (v, v),
            ("acdirmin", Some(v)) => min = v,
            ("acdirmax", Some(v)) => max = v,
            _ => {}
        }
    }
    NfsCache {
        dir_attr_max: if noac { Duration::ZERO } else { min.max(max) },
        cto,
    }
}

/// The cifs client's default attribute timeout (mount.cifs(8): `actimeo` 1 s).
pub const CIFS_ACTIMEO_DEFAULT: Duration = Duration::from_secs(1);

/// How long a Linux cifs client caches a directory's attributes: `acdirmax`, or `actimeo`
/// (the mount table prints `actimeo` when it equals `acregmax`), else the default 1 s.
pub fn cifs_acdirmax(options: &[String]) -> Duration {
    options
        .iter()
        .filter_map(|o| o.split_once('='))
        .filter(|(k, _)| matches!(*k, "actimeo" | "acdirmax"))
        .filter_map(|(_, v)| v.parse::<u64>().ok())
        .next_back()
        .map_or(CIFS_ACTIMEO_DEFAULT, Duration::from_secs)
}

/// The options of a `fstype` mount that let its client serve the lease files (and the
/// listings) from a cache longer than the lease's timing allows, as the mount table spells
/// them (#43, #54):
/// - cifs (`cifs`, `smb3`): `cache=loose`, `cache=singleclient` or `cache=ro` (the client
///   caches as if no other client wrote); `actimeo`, `acdirmax`, `acregmax` or `closetimeo`
///   above 1 s (attributes, or a closed file's handle and its cached data, outlive the 1 s
///   the lease's reads were measured with: spec §3.13 item 14); `vers=1.0` (SMB1: no leases,
///   a different caching model);
/// - NFS: `nocto` (an open no longer revalidates `lease.json` with the server: its
///   attributes and data can be `acregmax`, 60 s by default, old).
pub fn unsafe_cache_options(fstype: &str, options: &[String]) -> Vec<String> {
    let above_1s = |v: &str| v.parse::<u64>().is_ok_and(|s| s > 1);
    options
        .iter()
        .filter(|o| {
            let (key, value) = o.split_once('=').unwrap_or((o, ""));
            match fstype {
                "cifs" | "smb3" => match key {
                    "cache" => matches!(value, "loose" | "singleclient" | "ro"),
                    "actimeo" | "acdirmax" | "acregmax" | "closetimeo" => above_1s(value),
                    "vers" => matches!(value, "1.0" | "1"),
                    _ => false,
                },
                "nfs" | "nfs4" => key == "nocto",
                _ => false,
            }
        })
        .cloned()
        .collect()
}

/// A mount whose options break the lease's timing ([`unsafe_cache_options`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsafeCache {
    pub fstype: String,
    pub mount_point: PathBuf,
    /// The offending options, as the mount table spells them.
    pub options: Vec<String>,
}

impl UnsafeCache {
    /// The `MOUNT_CACHE_UNSAFE` status message.
    pub fn message(&self) -> String {
        format!(
            "the {} mount at {} uses {}: its client can serve the lease files and listings from a \
             cache, so another server's lease can look stale while it is held and two servers \
             can write at once",
            self.fstype,
            self.mount_point.display(),
            self.options.join(", ")
        )
    }

    /// How to remount safely.
    pub fn fix(&self) -> &'static str {
        if self.fstype.starts_with("nfs") {
            "remount without nocto (close-to-open is the default)"
        } else {
            "remount with cache=strict, actimeo=1, closetimeo=1 and SMB 2.1 or later (vers=3.1.1)"
        }
    }
}

/// What the mount table says about the mount a project folder is on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MountFacts {
    /// A Linux NFS mount's directory caching.
    pub nfs: Option<NfsCache>,
    /// A Linux cifs mount's directory attribute timeout ([`cifs_acdirmax`]).
    pub cifs_acdirmax: Option<Duration>,
    /// Options that break the lease's timing.
    pub unsafe_cache: Option<UnsafeCache>,
}

impl MountFacts {
    /// The facts of `mount` (none for a mount that is neither NFS nor cifs).
    pub fn of(mount: &Mount) -> MountFacts {
        let bad = unsafe_cache_options(&mount.fstype, &mount.options);
        let fs = mount.fstype.as_str();
        MountFacts {
            nfs: matches!(fs, "nfs" | "nfs4").then(|| nfs_cache(&mount.options)),
            cifs_acdirmax: matches!(fs, "cifs" | "smb3").then(|| cifs_acdirmax(&mount.options)),
            unsafe_cache: (!bad.is_empty()).then(|| UnsafeCache {
                fstype: mount.fstype.clone(),
                mount_point: mount.mount_point.clone(),
                options: bad,
            }),
        }
    }
}
