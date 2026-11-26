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

fn nfs(dir_attr_max: u64, cto: bool) -> MountFacts {
    MountFacts {
        nfs: Some(NfsCache {
            dir_attr_max: Duration::from_secs(dir_attr_max),
            cto,
        }),
        ..MountFacts::default()
    }
}

fn cifs(acdirmax: u64) -> MountFacts {
    MountFacts {
        cifs_acdirmax: Some(Duration::from_secs(acdirmax)),
        ..MountFacts::default()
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
        // An NFS or cifs mount on macOS is a macOS share.
        assert_eq!(DirCache::on(kind, &nfs(60, true), true), mac, "{kind}");
        assert_eq!(DirCache::on(kind, &cifs(30), true), mac, "{kind}");
        assert_eq!(mac.negative_lookups, None, "{kind}");
    }
    assert_eq!(
        DirCache::default(),
        DirCache {
            window: DIR_CACHE_WINDOW,
            refresh: false,
            negative_lookups: None,
        }
    );
}

#[test]
fn a_linux_nfs_share_waits_out_its_directory_attribute_cache() {
    let on = |m: &MountFacts| DirCache::on(StorageKind::Network, m, false);
    // The kernel default: attributes cached up to 60 s, close-to-open: 65 s, no refresh
    // (opendir revalidates); a cached negative lookup lasts as long (the project file's read
    // retries that long).
    assert_eq!(
        on(&nfs(60, true)),
        DirCache {
            window: Duration::from_secs(65),
            refresh: false,
            negative_lookups: Some(Duration::from_secs(65)),
        }
    );
    assert_eq!(NFS_DIR_CACHE_MARGIN, Duration::from_secs(5));
    assert_eq!(on(&nfs(120, true)).window, Duration::from_secs(125));
    // Never below the 10 s floor; a cache that is off (noac) is the floor. A negative lookup
    // shorter than the 12 s every network share retries changes nothing.
    assert_eq!(on(&nfs(3, true)).window, DIR_CACHE_WINDOW);
    assert_eq!(on(&nfs(3, true)).negative_lookups, None);
    assert_eq!(on(&nfs(0, false)), DirCache::default());
    // nocto: the same wait, and no listing refresh (measured: a probe before each listing
    // kept a new file out of it).
    assert_eq!(
        on(&nfs(30, false)),
        DirCache {
            window: Duration::from_secs(35),
            refresh: false,
            negative_lookups: Some(Duration::from_secs(35)),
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
fn a_linux_cifs_share_waits_out_a_long_acdirmax() {
    let on = |m: &MountFacts| DirCache::on(StorageKind::Network, m, false);
    // The setup §3.13 measured (actimeo=1) keeps the Windows bound.
    assert_eq!(on(&cifs(1)), DirCache::default());
    assert_eq!(on(&cifs(5)), DirCache::default());
    assert_eq!(on(&cifs(10)).window, Duration::from_secs(15));
    // A longer one (which also warns, MOUNT_CACHE_UNSAFE) is waited out like NFS's.
    assert_eq!(
        on(&cifs(30)),
        DirCache {
            window: Duration::from_secs(35),
            refresh: false,
            negative_lookups: None,
        }
    );
    assert_eq!(
        DirCache::on(StorageKind::Local, &cifs(30), false),
        DirCache::default()
    );
}

#[test]
fn a_local_folder_has_no_mount_facts_and_the_default_cache() {
    let tmp = tempfile::tempdir().unwrap();
    // Meaningful only where the temp dir is on neither NFS nor cifs.
    let facts = mount_facts(tmp.path());
    if facts.nfs.is_some() || facts.cifs_acdirmax.is_some() {
        eprintln!(
            "skipped: the temp dir {} is on a network mount: {facts:?}",
            tmp.path().display()
        );
        return;
    }
    assert_eq!(facts, MountFacts::default());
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
