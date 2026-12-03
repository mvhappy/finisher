//! The folder's directory cache in the store (#43, #54): the ordering rule's wait on a Linux
//! NFS mount and the `MOUNT_CACHE_UNSAFE` warning; and, gated by `FIN_TEST_NFS_DIR`, how long
//! a real NFS client's listing misses a file another client made.

use crate::integration_support;

use std::path::PathBuf;
use std::time::Duration;

use fin_store::ReadOnlyReason;
use fin_store::storage_kind::{MountFacts, NfsCache, StorageKind, UnsafeCache};
use integration_support::*;

fn nfs(dir_attr_max: u64) -> MountFacts {
    MountFacts {
        nfs: Some(NfsCache {
            dir_attr_max: Duration::from_secs(dir_attr_max),
            cto: true,
        }),
        ..MountFacts::default()
    }
}

#[test]
fn on_a_linux_nfs_share_the_ordering_rule_waits_out_the_directory_attribute_cache() {
    let e = env();
    let mut a = e.create("a");
    let a1 = commit(&mut a, "t1", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    e.flush(&mut a);
    let mut b = e.open("b");
    b.set_test_storage_kind(StorageKind::Network);
    b.set_test_mount(nfs(30));
    let on_mac = cfg!(target_os = "macos");
    let window = if on_mac { 65 } else { 35 };
    assert_eq!(b.dir_cache().window, Duration::from_secs(window));
    a.close().unwrap();
    e.poll_try(&mut b);
    assert_eq!(held_epoch(&b), Some(2), "taken at once (released)");
    assert_eq!(
        b.read_only_for(fin_store::MAIN),
        Some(ReadOnlyReason::CatchingUp)
    );
    // `b`'s lease beats, and idle-releases when due, at every fake second ([`Env::advance_stepped`]):
    // with a plain advance its heartbeat thread, starved on a loaded host, sleeps through the
    // 20 s self-fence while the clock runs on, and the lease is lost (#228).
    let leases = tables(&[&b]);
    // The 10 s a Windows share waits is not enough here.
    e.advance_stepped(&leases, 10);
    e.poll(&mut b);
    assert_eq!(
        b.read_only_for(fin_store::MAIN),
        Some(ReadOnlyReason::CatchingUp)
    );
    e.advance_stepped(&leases, window - 10);
    e.poll(&mut b);
    assert_eq!(
        b.read_only_for(fin_store::MAIN),
        None,
        "30 s of cached attributes plus 5 s waited out"
    );
    commit(&mut b, "b1", vec![insert(0, &a1)]);
}

#[test]
fn a_mount_that_breaks_the_lease_timing_warns_in_status() {
    let e = env();
    let mut a = e.create("a");
    assert!(
        !a.status()
            .warnings
            .iter()
            .any(|w| w.code == "MOUNT_CACHE_UNSAFE")
    );
    a.set_test_mount(MountFacts {
        unsafe_cache: Some(UnsafeCache {
            fstype: "cifs".into(),
            mount_point: PathBuf::from("/mnt/share"),
            options: vec!["cache=loose".into(), "closetimeo=5".into()],
        }),
        ..MountFacts::default()
    });
    let w = a
        .status()
        .warnings
        .into_iter()
        .find(|w| w.code == "MOUNT_CACHE_UNSAFE")
        .expect("warned");
    assert!(
        w.message.contains("cache=loose, closetimeo=5"),
        "{}",
        w.message
    );
    assert_eq!(
        w.details,
        Some(serde_json::json!({"fsType": "cifs", "options": ["cache=loose", "closetimeo=5"]}))
    );
    assert!(w.fix.unwrap().contains("cache=strict"));
}

/// How long a file made through `FIN_TEST_NFS_DIR2` (the same export mounted a second time,
/// with its own cache: `nosharecache`) stays out of listings and lookups of `FIN_TEST_NFS_DIR`;
/// it must show within the ordering rule's wait, and the project file of a folder another
/// client made after this one looked it up must be read within the retry. Skipped unless both
/// are set. Remount the first with other options (`acdirmin`, `acdirmax`, `nocto`) to measure
/// them; spec 4 §3.6 records the results.
#[cfg(target_os = "linux")]
#[test]
fn a_real_nfs_listing_shows_another_clients_file_within_the_wait() {
    use std::os::unix::fs::MetadataExt;
    use std::time::Instant;
    use std::{env::var_os, fs};

    let (Some(d1), Some(d2)) = (var_os("FIN_TEST_NFS_DIR"), var_os("FIN_TEST_NFS_DIR2")) else {
        eprintln!("skipped: set FIN_TEST_NFS_DIR and FIN_TEST_NFS_DIR2");
        return;
    };
    let (d1, d2) = (PathBuf::from(d1), PathBuf::from(d2));
    let facts = fin_store::storage_kind::mount_facts(&d1);
    assert!(
        facts.nfs.is_some(),
        "{} is not on NFS: {facts:?}",
        d1.display()
    );
    assert_eq!(
        fin_store::storage_kind::detect(&d1, None),
        StorageKind::Network
    );
    assert_ne!(
        fs::metadata(&d1).unwrap().dev(),
        fs::metadata(&d2).unwrap().dev(),
        "both directories are one mount (one cache): mount the second with nosharecache"
    );
    let cache = fin_store::storage_kind::dir_cache(&d1, StorageKind::Network);
    eprintln!("mount: {facts:?}; ordering-rule wait {:?}", cache.window);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let name = format!("fu43-{}-{nanos}", std::process::id());
    let (sub1, sub2) = (d1.join(&name), d2.join(&name));
    fs::create_dir(&sub1).unwrap();
    let limit = cache.window + Duration::from_secs(30);
    // Polls `seen` every 100 ms; how long it took (`None`: not within `limit`).
    let until = |seen: &dyn Fn() -> bool| {
        let t = Instant::now();
        while t.elapsed() < limit {
            if seen() {
                return Some(t.elapsed());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        None
    };
    let listed = |dir: &PathBuf, n: &str| {
        fs::read_dir(dir)
            .map(|r| r.flatten().any(|e| e.file_name() == n))
            .unwrap_or(false)
    };
    until(&|| sub2.is_dir()).expect("the second mount shows the directory");
    let mut worst = Duration::ZERO;
    let mut report = vec![];
    for round in 0..3 {
        // A listing first, so the client holds the directory's attributes and listing.
        let _ = listed(&sub1, "");
        let file = format!("seg{round}.fseg");
        fs::write(sub2.join(&file), b"x").unwrap();
        let took = until(&|| listed(&sub1, &file));
        report.push(format!("new file in a listed directory: {took:?}"));
        worst = worst.max(took.unwrap_or(limit));
    }
    // A directory this client looked up before it existed (a cached negative lookup).
    let fresh = sub1.join("br1");
    assert!(!fresh.exists());
    fs::create_dir(sub2.join("br1")).unwrap();
    let took = until(&|| fs::read_dir(&fresh).is_ok());
    report.push(format!("new directory looked up before: {took:?}"));
    worst = worst.max(took.unwrap_or(limit));
    // A project folder looked up the same way, in a directory of its own brought to the same
    // state (another client's file listed): its project file must be read within the retry
    // (any answer but PROJECT_NOT_FOUND: the file is a stub).
    let (q1, q2) = (d1.join(format!("{name}-q")), d2.join(format!("{name}-q")));
    fs::create_dir(&q1).unwrap();
    until(&|| q2.is_dir()).expect("the second mount shows the directory");
    let _ = listed(&q1, "");
    fs::write(q2.join("seg.fseg"), b"x").unwrap();
    until(&|| listed(&q1, "seg.fseg")).expect("listed");
    let proj1 = q1.join("proj");
    assert!(!proj1.join("finisher.project.json").exists());
    fs::create_dir(q2.join("proj")).unwrap();
    fs::write(q2.join("proj/finisher.project.json"), b"{}").unwrap();
    let t = Instant::now();
    let code = fin_store::project_file::read_project_file(&proj1)
        .err()
        .map(|e| e.code().to_string());
    let read_took = t.elapsed();
    report.push(format!(
        "project file of a folder looked up before: {read_took:?} ({code:?})"
    ));
    let _ = fs::remove_dir_all(&q1);
    assert_ne!(
        code.as_deref(),
        Some("PROJECT_NOT_FOUND"),
        "the read gave up after {read_took:?}:\n{}",
        report.join("\n")
    );
    // A Linux NFS listing is never refreshed (spec §3.6): no scan probe to measure.
    assert!(!cache.refresh);
    let _ = fs::remove_dir_all(&sub1);
    eprintln!("{}", report.join("\n"));
    assert!(
        worst <= cache.window,
        "a listing missed another client's file for {worst:?}, longer than the {:?} wait",
        cache.window
    );
}
