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
    /// The per-mount options, then the file system's own (where NFS and cifs print theirs:
    /// every value in force, defaults included), in order.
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

/// The mount containing `path` in `/proc/self/mountinfo` text: the deepest mount point wins,
/// a later line over an earlier one at the same depth (it is mounted over it).
pub fn mount_of(mountinfo: &str, path: &Path) -> Option<Mount> {
    let mut best: Option<(usize, Mount)> = None;
    for line in mountinfo.lines() {
        // `id parent maj:min root mount-point options [optional...] - fstype source super-options`
        let f: Vec<&str> = line.split(' ').collect();
        let (Some(mount_point), Some(dash)) = (f.get(4), f.iter().position(|x| *x == "-")) else {
            continue;
        };
        let Some(fstype) = f.get(dash + 1) else {
            continue;
        };
        let mp = PathBuf::from(unescape(mount_point));
        if !path_under(path, &mp, false) {
            continue;
        }
        let depth = mp.components().count();
        if best.as_ref().is_some_and(|(d, _)| depth < *d) {
            continue;
        }
        let options = [f.get(5), f.get(dash + 3)]
            .into_iter()
            .flatten()
            .flat_map(|o| o.split(','))
            .filter(|o| !o.is_empty())
            .map(unescape)
            .collect();
        let mount = Mount {
            mount_point: mp,
            fstype: fstype.to_string(),
            options,
        };
        best = Some((depth, mount));
    }
    best.map(|(_, m)| m)
}

/// The kernel's `acdirmax` when a mount sets none (nfs(5): 60 s).
pub const NFS_ACDIRMAX_DEFAULT: Duration = Duration::from_secs(60);

/// A Linux NFS client's directory caching, from its mount options (nfs(5), "Directory entry
/// caching" and the attribute-cache options).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NfsCache {
    /// The longest the client serves a directory's attributes (its mtime or change
    /// attribute, by which it notices that entries were added) from its cache: `acdirmax`
    /// (or `actimeo`). Zero when nothing is cached that long: `noac`, or `lookupcache=none`,
    /// under which every path lookup asks the server and so refreshes the directory's
    /// attributes.
    pub acdirmax: Duration,
    /// Close-to-open coherence (`cto`, the default; `nocto` turns it off): opening a file
    /// or a directory first revalidates its attributes with the server, so a fresh
    /// `opendir` notices a changed directory at once.
    pub cto: bool,
}

/// The NFS client's directory caching under mount `options` (later options win, as the
/// kernel parses them; a value that does not parse is ignored). Absent options are the
/// kernel defaults: `acdirmax=60`, `cto`, `lookupcache=all`, attribute caching on.
pub fn nfs_cache(options: &[String]) -> NfsCache {
    let (mut acdirmax, mut cto) = (NFS_ACDIRMAX_DEFAULT, true);
    let (mut noac, mut lookup_none) = (false, false);
    for o in options {
        let (key, value) = o.split_once('=').unwrap_or((o, ""));
        let secs = || value.parse::<u64>().ok().map(Duration::from_secs);
        match key {
            "noac" => noac = true,
            "ac" => noac = false,
            "cto" => cto = true,
            "nocto" => cto = false,
            "actimeo" | "acdirmax" => acdirmax = secs().unwrap_or(acdirmax),
            "lookupcache" => lookup_none = value == "none",
            _ => {}
        }
    }
    NfsCache {
        acdirmax: if noac || lookup_none {
            Duration::ZERO
        } else {
            acdirmax
        },
        cto,
    }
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
    /// Options that break the lease's timing.
    pub unsafe_cache: Option<UnsafeCache>,
}

impl MountFacts {
    /// The facts of `mount` (none for a mount that is neither NFS nor cifs).
    pub fn of(mount: &Mount) -> MountFacts {
        let bad = unsafe_cache_options(&mount.fstype, &mount.options);
        MountFacts {
            nfs: matches!(mount.fstype.as_str(), "nfs" | "nfs4").then(|| nfs_cache(&mount.options)),
            unsafe_cache: (!bad.is_empty()).then(|| UnsafeCache {
                fstype: mount.fstype.clone(),
                mount_point: mount.mount_point.clone(),
                options: bad,
            }),
        }
    }
}
