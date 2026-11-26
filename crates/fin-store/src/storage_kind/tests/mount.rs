//! The mount table's options: NFS directory caching and options that break the lease (#43, #54).

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::storage_kind::*;

fn opts(s: &str) -> Vec<String> {
    s.split(',').map(str::to_string).collect()
}

const SECS: fn(u64) -> Duration = Duration::from_secs;

/// Lines as the kernel prints them (NFS and cifs print every value in force).
const TABLE: &str = "\
22 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw
50 22 0:45 / /mnt/nfs rw,relatime shared:30 - nfs4 srv:/export rw,vers=4.2,rsize=1048576,wsize=1048576,namlen=255,acregmin=3,acregmax=60,acdirmin=30,acdirmax=60,hard,proto=tcp,timeo=600,retrans=2,sec=sys,clientaddr=10.0.0.2,local_lock=none,addr=10.0.0.1
51 22 0:46 / /mnt/My\\040nfs rw,relatime shared:31 - nfs srv:/x rw,vers=3,acregmin=0,acregmax=0,acdirmin=0,acdirmax=0,noac,nocto,lookupcache=pos
60 22 0:50 / /mnt/smb rw,relatime shared:40 - cifs //nas/share rw,vers=3.1.1,cache=strict,username=u,uid=0,soft,serverino,rsize=4194304,wsize=4194304,bsize=1048576,retrans=1,echo_interval=60,actimeo=1,closetimeo=1
61 22 0:51 / /mnt/old rw,relatime shared:41 - cifs //nas/old rw,vers=1.0,cache=loose,uid=0,acdirmax=30,acregmax=1,closetimeo=5
";

#[test]
fn the_mount_of_a_path_carries_its_options() {
    let m = mount_of(TABLE, Path::new("/mnt/nfs/project/.finisher")).unwrap();
    assert_eq!(m.mount_point, PathBuf::from("/mnt/nfs"));
    assert_eq!(m.fstype, "nfs4");
    // Per-mount options first, then the file system's.
    assert_eq!(m.options[..3], ["rw", "relatime", "rw"]);
    assert!(m.options.contains(&"acdirmax=60".to_string()));
    let spaced = mount_of(TABLE, Path::new("/mnt/My nfs/p")).unwrap();
    assert_eq!(spaced.mount_point, PathBuf::from("/mnt/My nfs"));
    assert_eq!(
        mount_of(TABLE, Path::new("/home/a")).unwrap().fstype,
        "ext4"
    );
    assert_eq!(mount_of("garbage\n", Path::new("/x")), None);
    // A line without the separator or a type is skipped.
    assert_eq!(
        mount_of("1 2 3 / / rw\n1 2 3 / / rw -\n", Path::new("/x")),
        None
    );
}

#[test]
fn nfs_directory_caching_follows_the_options_in_order() {
    let c = |s: &str| nfs_cache(&opts(s));
    // Nothing set: the kernel defaults.
    assert_eq!(
        c("rw"),
        NfsCache {
            acdirmax: NFS_ACDIRMAX_DEFAULT,
            cto: true
        }
    );
    assert_eq!(NFS_ACDIRMAX_DEFAULT, SECS(60));
    assert_eq!(c("acdirmax=120").acdirmax, SECS(120));
    assert_eq!(c("actimeo=7").acdirmax, SECS(7));
    // The later option wins, as the kernel parses them.
    assert_eq!(c("actimeo=7,acdirmax=20").acdirmax, SECS(20));
    assert_eq!(c("acdirmax=20,actimeo=7").acdirmax, SECS(7));
    assert_eq!(c("acdirmax=junk").acdirmax, SECS(60));
    // acregmax and acdirmin do not bound a listing.
    assert_eq!(c("acregmax=5,acdirmin=1").acdirmax, SECS(60));
    // No directory cache: noac, acdirmax=0, lookupcache=none.
    assert_eq!(c("noac").acdirmax, Duration::ZERO);
    assert_eq!(c("noac,ac").acdirmax, SECS(60));
    assert_eq!(c("acdirmax=0").acdirmax, Duration::ZERO);
    assert_eq!(c("lookupcache=none").acdirmax, Duration::ZERO);
    assert_eq!(c("lookupcache=pos").acdirmax, SECS(60));
    assert_eq!(c("lookupcache=none,lookupcache=all").acdirmax, SECS(60));
    assert!(!c("nocto").cto);
    assert!(c("nocto,cto").cto);
}

#[test]
fn cifs_and_nfs_options_that_break_the_lease_are_named() {
    let bad = |t: &str, s: &str| unsafe_cache_options(t, &opts(s));
    // The setup §3.13 measured is fine.
    assert!(bad("cifs", "vers=3.1.1,cache=strict,actimeo=1,closetimeo=1").is_empty());
    assert!(bad("smb3", "cache=none,actimeo=0,closetimeo=0").is_empty());
    assert_eq!(
        bad(
            "cifs",
            "vers=1.0,cache=loose,acdirmax=30,acregmax=1,closetimeo=5"
        ),
        ["vers=1.0", "cache=loose", "acdirmax=30", "closetimeo=5"]
    );
    assert_eq!(
        bad("smb3", "cache=singleclient,actimeo=2"),
        ["cache=singleclient", "actimeo=2"]
    );
    assert_eq!(
        bad("cifs", "cache=ro,acregmax=60"),
        ["cache=ro", "acregmax=60"]
    );
    assert_eq!(bad("nfs4", "vers=4.2,nocto,acdirmax=60"), ["nocto"]);
    assert!(bad("nfs", "cto,actimeo=600").is_empty());
    // Only cifs and NFS are judged.
    assert!(bad("ext4", "cache=loose,nocto").is_empty());
}

#[test]
fn mount_facts_combine_the_cache_and_the_warning() {
    let facts = |p: &str| MountFacts::of(&mount_of(TABLE, Path::new(p)).unwrap());
    assert_eq!(
        facts("/mnt/nfs/p"),
        MountFacts {
            nfs: Some(NfsCache {
                acdirmax: SECS(60),
                cto: true
            }),
            unsafe_cache: None,
        }
    );
    let nocto = facts("/mnt/My nfs/p");
    assert_eq!(
        nocto.nfs,
        Some(NfsCache {
            acdirmax: Duration::ZERO,
            cto: false
        })
    );
    let u = nocto.unsafe_cache.unwrap();
    assert_eq!(
        (u.fstype.as_str(), &u.options[..]),
        ("nfs", &["nocto".to_string()][..])
    );
    assert!(u.fix().contains("nocto"));
    assert_eq!(facts("/mnt/smb/p"), MountFacts::default());
    let old = facts("/mnt/old/p").unsafe_cache.unwrap();
    assert_eq!(old.mount_point, PathBuf::from("/mnt/old"));
    assert!(
        old.message()
            .contains("cifs mount at /mnt/old uses vers=1.0, cache=loose")
    );
    assert!(old.fix().contains("cache=strict"));
    assert_eq!(facts("/home/a"), MountFacts::default());
    // The ordering rule's wait on the default NFS mount.
    assert_eq!(
        DirCache::on(StorageKind::Network, &facts("/mnt/nfs/p"), false).window,
        SECS(65)
    );
}
