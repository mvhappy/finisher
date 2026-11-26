use super::*;
use crate::conflict_names::Provider;
use crate::storage_kind::{
    DirCache, MountFacts, NFS_DIR_CACHE_MARGIN, NfsCache, dir_cache, mount_facts,
};

const KINDS: [StorageKind; 3] = [
    StorageKind::Local,
    StorageKind::Network,
    StorageKind::Sync(Provider::ICloud),
];

fn nfs(acdirmax: u64, cto: bool) -> MountFacts {
    MountFacts {
        nfs: Some(NfsCache {
            acdirmax: Duration::from_secs(acdirmax),
            cto,
        }),
        unsafe_cache: None,
    }
}

#[test]
fn the_ordering_rule_waits_65s_on_a_macos_share_else_10s() {
    assert_eq!(MACOS_DIR_CACHE_WINDOW, Duration::from_secs(65));
    assert_eq!(DIR_CACHE_WINDOW, Duration::from_secs(10));
    // smbfs `dir_cache_max` defaults to 60 s: the wait must outlast it.
    assert!(MACOS_DIR_CACHE_WINDOW > Duration::from_secs(60));
    let none = MountFacts::default();
    for kind in KINDS {
        let net = kind == StorageKind::Network;
        let mac = DirCache::on(kind, &none, true);
        assert_eq!(
            mac.window,
            if net {
                MACOS_DIR_CACHE_WINDOW
            } else {
                DIR_CACHE_WINDOW
            }
        );
        assert_eq!(mac.refresh, net, "{kind}: only a macOS share refreshes");
        assert_eq!(
            DirCache::on(kind, &none, false),
            DirCache::default(),
            "{kind}"
        );
        // An NFS mount on macOS is a macOS share.
        assert_eq!(DirCache::on(kind, &nfs(60, true), true), mac, "{kind}");
    }
    assert_eq!(
        DirCache::default(),
        DirCache {
            window: DIR_CACHE_WINDOW,
            refresh: false
        }
    );
}

#[test]
fn a_linux_nfs_share_waits_out_its_acdirmax() {
    let on = |m: &MountFacts| DirCache::on(StorageKind::Network, m, false);
    // The kernel default: acdirmax 60 s, close-to-open: 65 s, no refresh (opendir revalidates).
    assert_eq!(
        on(&nfs(60, true)),
        DirCache {
            window: Duration::from_secs(65),
            refresh: false
        }
    );
    assert_eq!(NFS_DIR_CACHE_MARGIN, Duration::from_secs(5));
    assert_eq!(on(&nfs(120, true)).window, Duration::from_secs(125));
    // Never below the 10 s floor; a cache that is off (noac, lookupcache=none) is the floor.
    assert_eq!(on(&nfs(3, true)).window, DIR_CACHE_WINDOW);
    assert_eq!(on(&nfs(0, false)), DirCache::default());
    // nocto: nothing revalidates a listing, so scans refresh it.
    assert_eq!(
        on(&nfs(30, false)),
        DirCache {
            window: Duration::from_secs(35),
            refresh: true
        }
    );
    // Only a network share: a sync folder or local disk on NFS keeps its own rules.
    for kind in [StorageKind::Local, StorageKind::Sync(Provider::Dropbox)] {
        assert_eq!(
            DirCache::on(kind, &nfs(60, false), false),
            DirCache::default()
        );
    }
}

#[test]
fn a_local_folder_has_no_mount_facts_and_the_default_cache() {
    let tmp = tempfile::tempdir().unwrap();
    // The test machine's temp dir is not on NFS or cifs.
    assert_eq!(mount_facts(tmp.path()), MountFacts::default());
    for kind in KINDS {
        assert_eq!(
            dir_cache(tmp.path(), kind),
            DirCache::on(kind, &MountFacts::default(), cfg!(target_os = "macos"))
        );
    }
}

#[test]
fn poll_cadence_is_2s_local_1s_network_10s_sync() {
    assert_eq!(poll_every(StorageKind::Local), Duration::from_secs(2));
    assert_eq!(poll_every(StorageKind::Network), Duration::from_secs(1));
    assert_eq!(
        poll_every(StorageKind::Sync(Provider::Dropbox)),
        Duration::from_secs(10)
    );
}
