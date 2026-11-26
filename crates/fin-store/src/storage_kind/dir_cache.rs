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

/// What a Linux NFS mount's `acdirmax` is extended by: the margin [`MACOS_DIR_CACHE_WINDOW`]
/// adds to smbfs's `dir_cache_max`, for the poll that must start after it.
pub const NFS_DIR_CACHE_MARGIN: Duration = Duration::from_secs(5);

/// A folder's directory cache as the ordering rule and the scans treat it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirCache {
    /// The ordering rule's wait: how long a listing may miss another server's new files.
    pub window: Duration,
    /// Whether each import scan first refreshes the listings it follows from
    /// (`crate::scan::refresh_listing`; best effort, it only speeds following).
    pub refresh: bool,
}

impl Default for DirCache {
    fn default() -> Self {
        DirCache {
            window: DIR_CACHE_WINDOW,
            refresh: false,
        }
    }
}

impl DirCache {
    /// The directory cache of a `kind` folder on a mount described by `mount`, on macOS
    /// (`is_macos`) or elsewhere (apart from the `cfg`, so every answer is tested on every OS).
    /// Only a network share differs from [`DirCache::default`]:
    /// - mounted by macOS: [`MACOS_DIR_CACHE_WINDOW`], refreshed (every share: smbfs is the
    ///   measured case);
    /// - a Linux NFS mount: its `acdirmax` plus [`NFS_DIR_CACHE_MARGIN`], never below
    ///   [`DIR_CACHE_WINDOW`]. The client serves a directory's attributes from its cache
    ///   for up to `acdirmax` (60 s by default, `actimeo` sets it, `noac` turns the cache
    ///   off) and only a changed mtime or change attribute makes it drop its cached entries
    ///   and listing (nfs(5), "Directory entry caching"), so another server's new segment
    ///   can stay out of a listing that long. With close-to-open (`cto`, the default) an
    ///   `opendir` revalidates the directory's attributes first (fs/nfs/dir.c
    ///   `nfs_lookup_verify_inode`: `LOOKUP_OPEN` on a directory forces a GETATTR unless
    ///   `nocto`), so a fresh listing is current; the rule does not rely on that kernel
    ///   detail and waits the full window anyway, as on macOS. Under `nocto` nothing
    ///   revalidates the listing, so scans refresh it: creating a file in the directory
    ///   through this client returns the directory's new attributes, and a change attribute
    ///   that moved by more than our own create drops the cached listing.
    pub fn on(kind: StorageKind, mount: &MountFacts, is_macos: bool) -> DirCache {
        if kind != StorageKind::Network {
            return DirCache::default();
        }
        if is_macos {
            return DirCache {
                window: MACOS_DIR_CACHE_WINDOW,
                refresh: true,
            };
        }
        match mount.nfs {
            Some(nfs) if !nfs.acdirmax.is_zero() => DirCache {
                window: (nfs.acdirmax + NFS_DIR_CACHE_MARGIN).max(DIR_CACHE_WINDOW),
                refresh: !nfs.cto,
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
