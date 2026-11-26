//! How long a directory listing may miss another server's new files on a folder's storage,
//! and whether a scan refreshes listings first (spec 4 §3.6): the ordering rule's wait
//! (`crate::tick`, "The ordering rule"), the wait before re-writing a missing segment
//! (`crate::export::restore`), and the listing refresh (`crate::scan::refresh_listing`).

use std::path::Path;
use std::time::Duration;

use super::{MountFacts, StorageKind};

/// How long a directory listing may lag behind another server's writes: the Windows SMB
/// client's `DirectoryCacheLifetime` (10 s). Local disks lag less; so do Linux cifs mounts
/// with the options §3.13 measured (`cache=strict,actimeo=1`; others warn,
/// `MOUNT_CACHE_UNSAFE`). The floor of every network wait.
pub const DIR_CACHE_WINDOW: Duration = Duration::from_secs(10);

/// [`DIR_CACHE_WINDOW`] on a network share mounted by macOS. smbfs caches a directory's
/// listing for `dir_cache_min` 30 s up to `dir_cache_max` 60 s (`man nsmb.conf` defaults), for
/// every process on the machine: a listing measured on the NAS missed another host's new
/// segments for 30–31 s, and a verifier missed 64 of them for over 27 s. 65 s is
/// `dir_cache_max` plus a margin for the poll that must start after it. A user's
/// `/etc/nsmb.conf` can raise `dir_cache_max` (or turn the cache off); a raised value is
/// not detected and puts the bound back at risk (spec §3.6, a documented limit). The
/// listing refresh (`crate::scan`) makes the follow fast, never this rule safe: it is best
/// effort and cannot run read-only.
pub const MACOS_DIR_CACHE_WINDOW: Duration = Duration::from_secs(65);

/// What a Linux NFS or cifs mount's directory attribute timeout is extended by: the margin
/// [`MACOS_DIR_CACHE_WINDOW`] adds to smbfs's `dir_cache_max`, for the poll that must start
/// after it.
pub const NFS_DIR_CACHE_MARGIN: Duration = Duration::from_secs(5);

/// A folder's directory cache as the ordering rule and the scans treat it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirCache {
    /// The ordering rule's wait: how long a listing may miss another server's new files.
    pub window: Duration,
    /// Whether each import scan first refreshes the listings it follows from
    /// (`crate::scan::refresh_listing`; best effort, it only speeds following).
    pub refresh: bool,
    /// How long a lookup may keep answering "not found" for a path another server created,
    /// where that is longer than the 12 s a missing project file is retried on any network
    /// share (`crate::project_file::NETWORK_RETRY`): on a Linux NFS mount, `window` (a
    /// negative lookup lasts until its directory's cached attributes time out).
    pub negative_lookups: Option<Duration>,
}

impl Default for DirCache {
    fn default() -> Self {
        DirCache {
            window: DIR_CACHE_WINDOW,
            refresh: false,
            negative_lookups: None,
        }
    }
}

impl DirCache {
    /// The directory cache of a `kind` folder on a mount described by `mount`, on macOS
    /// (`is_macos`) or elsewhere (apart from the `cfg`, so every answer is tested on every OS).
    /// Only a network share differs from [`DirCache::default`]:
    /// - mounted by macOS: [`MACOS_DIR_CACHE_WINDOW`], refreshed (every share: smbfs is the
    ///   measured case);
    /// - a Linux NFS mount: how long it caches a directory's attributes
    ///   ([`super::NfsCache::dir_attr_max`]: the larger of `acdirmin` and `acdirmax`, 60 s by
    ///   default; `noac` turns the cache off) plus [`NFS_DIR_CACHE_MARGIN`], never below
    ///   [`DIR_CACHE_WINDOW`]. Only a changed mtime or change attribute makes the client drop a
    ///   directory's cached entries, listing and negative lookups (nfs(5), "Directory entry
    ///   caching"), so another server's new segment can stay out of a listing, and a new
    ///   directory out of a lookup made before it existed (measured: 60.1 s at the defaults),
    ///   that long. With close-to-open (`cto`, the default) an `opendir` revalidates the
    ///   directory's attributes first (fs/nfs/dir.c `nfs_lookup_verify_inode`: `LOOKUP_OPEN`
    ///   on a directory forces a GETATTR unless `nocto`), so a fresh listing is current; the
    ///   rule does not rely on that kernel detail and waits the full window anyway, as on
    ///   macOS. Scans never refresh an NFS listing: under `nocto`, creating and removing a
    ///   probe before each listing (once a second) kept another client's new file out of it
    ///   for over 90 s, where a plain listing showed it in 1 s (spec §3.6, measured), so the
    ///   refresh would defeat the window. `lookupcache=none` revalidates lookups, not
    ///   listings, and changes nothing;
    /// - a Linux cifs mount whose `acdirmax` (or `actimeo`) plus the margin exceeds
    ///   [`DIR_CACHE_WINDOW`]: that, by mount.cifs(8)'s attribute cache (not measured; such a
    ///   mount also warns `MOUNT_CACHE_UNSAFE`).
    pub fn on(kind: StorageKind, mount: &MountFacts, is_macos: bool) -> DirCache {
        if kind != StorageKind::Network {
            return DirCache::default();
        }
        if is_macos {
            return DirCache {
                window: MACOS_DIR_CACHE_WINDOW,
                refresh: true,
                negative_lookups: None,
            };
        }
        let window = |attr: Duration| (attr + NFS_DIR_CACHE_MARGIN).max(DIR_CACHE_WINDOW);
        let negative = crate::project_file::NETWORK_RETRY;
        match (mount.nfs, mount.cifs_acdirmax) {
            (Some(nfs), _) if !nfs.dir_attr_max.is_zero() => {
                let window = window(nfs.dir_attr_max);
                DirCache {
                    window,
                    refresh: false,
                    negative_lookups: (window > negative).then_some(window),
                }
            }
            (_, Some(acdirmax)) => DirCache {
                window: window(acdirmax),
                ..DirCache::default()
            },
            _ => DirCache::default(),
        }
    }
}

/// The directory cache of the `kind` folder `dir` on this OS ([`DirCache::on`]; the mount
/// table is read only for a network share).
pub fn dir_cache(dir: &Path, kind: StorageKind) -> DirCache {
    let mount = if kind == StorageKind::Network {
        super::mount_facts(dir)
    } else {
        MountFacts::default()
    };
    DirCache::on(kind, &mount, cfg!(target_os = "macos"))
}
