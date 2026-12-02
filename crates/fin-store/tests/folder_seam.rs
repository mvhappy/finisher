//! The storage seam (#326, arch D55; plan `2026-11-23-arch-store-seam.md` Tasks 3–5): the
//! store reaches the project folder only through the `SegmentStore` it is given
//! (`OpenOptions::backends`).

use crate::integration_support;
use crate::seam_support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fin_core::{CoreError, Rational};
use fin_store::{CollectPolicy, OpenOptions, Store};
use integration_support::*;
use seam_support::mem_folder::MemFolder;
use seam_support::mem_lease::MemLeaseAuthority;
use seam_support::{Failing, Recording};

/// Every file under `dir`, by its path relative to it (`/`-separated), with its bytes.
fn walk(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn go(root: &Path, at: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(rd) = fs::read_dir(at) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                go(root, &p, out);
            } else {
                let rel = p.strip_prefix(root).unwrap();
                let key: Vec<_> = rel.iter().map(|s| s.to_string_lossy()).collect();
                out.insert(key.join("/"), fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    go(dir, dir, &mut out);
    out
}

/// The lease's own files, which are not the folder seam's (`LeaseAuthority`, Tasks 6–7).
/// The lease's own files (probes, and every file in `leases/`), written by the lease itself.
fn lease_file(key: &str) -> bool {
    key.strip_prefix(".finisher/")
        .is_some_and(|n| (!n.contains('/') && n.starts_with("lease.")) || n.starts_with("leases/"))
}

fn with_folder(e: &Env, folder: Arc<dyn fin_store::folder::SegmentStore>) -> OpenOptions {
    let mut opts = e.opts();
    opts.backends.folder = Some(folder);
    opts
}

fn create(e: &Env, server: &str, opts: OpenOptions) -> Result<Store, CoreError> {
    Store::create_with(
        &e.data(server),
        &e.dir,
        "Demo",
        Rational::from_int(30),
        None,
        opts,
    )
    .map_err(CoreError::from)
}

/// Create, commit, export, compact (both phases), set the collect flag: every file that
/// appeared, changed or went under the project folder (the lease's own files aside) was
/// written, replaced or removed through the folder the store was given.
#[test]
fn writes_reach_the_folder_only_through_the_trait() {
    let e = env();
    let rec = Arc::new(Recording::local(&e.dir));
    let mut a = create(&e, "a", with_folder(&e, rec.clone())).unwrap();
    let first_write = rec
        .calls()
        .into_iter()
        .find(|c| matches!(c.0, "put_once" | "publish_replacing"));
    assert_eq!(
        first_write,
        Some(("put_once", "finisher.project.json".to_owned())),
        "the project file is the first write"
    );
    a.set_compaction_grace_for_test(Duration::from_secs(5));
    for i in 0..4 {
        let id = format!("t{i}");
        commit(&mut a, &id, vec![asset(&format!("/m/{id}.mov"))]);
        assert_eq!(e.flush(&mut a), 1, "one segment for {id}");
    }
    let mid = walk(&e.dir);
    let r = a.compact(true).unwrap();
    assert_eq!(r.manifests.len(), 1, "{r:?}");
    e.advance(6);
    let r = e.poll_try(&mut a).compact;
    assert_eq!((r.finished.len(), r.deleted), (1, 4), "{r:?}");
    a.set_collect(CollectPolicy::Never).unwrap();
    let after = walk(&e.dir);

    let last = rec.written();
    let written: Vec<String> = rec
        .calls()
        .into_iter()
        .filter_map(|(m, k)| match m {
            "put_once" | "publish_replacing" => Some(k),
            "rename_noreplace" => k.split(" -> ").nth(1).map(str::to_owned),
            _ => None,
        })
        .collect();
    let removed = rec.keys("remove");
    let mut checked = 0;
    for key in after.keys() {
        // The folder started empty: everything in it was written in this test.
        if lease_file(key) {
            continue;
        }
        assert!(written.contains(key), "{key} written around the folder");
        // Nothing rewrote it around the folder afterwards.
        if let Some(bytes) = last.get(key) {
            assert_eq!(&after[key], bytes, "{key} rewritten around the folder");
        }
        checked += 1;
    }
    for key in mid
        .keys()
        .filter(|k| !after.contains_key(*k) && !lease_file(k))
    {
        assert!(removed.contains(key), "{key} removed around the folder");
        checked += 1;
    }
    // The project file, a device claim, a pack and the four segments it replaced.
    assert!(
        checked >= 7,
        "{checked}: {:?}",
        after.keys().collect::<Vec<_>>()
    );
}

/// Without a lease authority of its own (`Backends::authority`), a folder that is not the
/// directory the store is given is refused at once (`DB_ERROR`), and nothing is written
/// anywhere: the default authority keeps the lease in that directory. With one, it is served
/// (`tests/lease_seam.rs`).
#[test]
fn a_folder_elsewhere_without_an_authority_is_refused() {
    let e = env();
    let elsewhere: PathBuf = e.root.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let rec = Arc::new(Recording::local(&elsewhere));
    let err = create(&e, "a", with_folder(&e, rec.clone())).unwrap_err();
    assert_eq!(err.code, "DB_ERROR", "{err:?}");
    assert!(err.message.contains("lease authority"), "{err:?}");
    assert!(!e.dir.exists(), "the sentinel folder was never made");
    assert!(walk(&elsewhere).is_empty());
    assert!(rec.calls().is_empty(), "{:?}", rec.calls());
    assert!(!e.data("a").join("projects").exists(), "no database");
    let err = Store::open_with(&e.data("a"), &e.dir, with_folder(&e, rec.clone()))
        .map(|_| ())
        .map_err(CoreError::from)
        .unwrap_err();
    assert_eq!(err.code, "DB_ERROR", "{err:?}");
}

/// `set_collect` checks the lease between staging the project file and publishing it: a
/// lease lost in between leaves the old file, no staged file, and the same
/// `PROJECT_READ_ONLY`/`LEASE_LOST` as a lease lost before.
#[test]
fn set_collect_refuses_when_the_lease_changes_after_staging() {
    let e = env();
    let rec = Arc::new(Recording::local(&e.dir));
    let mut a = create(&e, "a", with_folder(&e, rec.clone())).unwrap();
    let before = fs::read(e.dir.join("finisher.project.json")).unwrap();
    let dot = e.dir.join(".finisher");
    let clock = e.clock.clone();
    rec.before_next_publish(Box::new(move || {
        // Another server takes `main`'s record over; the fence pass notices.
        fin_store::lease::take_over_branch_record_for_test(&dot, fin_store::MAIN);
        for _ in 0..30 {
            clock.advance(Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(10));
        }
    }));
    let err = CoreError::from(a.set_collect(CollectPolicy::Never).unwrap_err());
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "LEASE_LOST", "{err:?}");
    assert_eq!(rec.keys("publish_replacing"), ["finisher.project.json"]);
    assert_eq!(
        fs::read(e.dir.join("finisher.project.json")).unwrap(),
        before
    );
    assert_eq!(a.collect_policy(), CollectPolicy::Default);
    let staged: Vec<_> = fs::read_dir(&e.dir)
        .unwrap()
        .map(|d| d.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(staged.is_empty(), "{staged:?}");
}

/// A follower `b` on a folder that fails every read, listing and stat once armed (`is_dir`
/// still answers, so the import gets to its scan): its import fails with the folder's own
/// error and imports nothing; disarmed, it catches up.
#[test]
fn a_follower_reads_the_folder_only_through_the_trait() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/t0.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    let failing = Arc::new(Failing::local(&e.dir));
    let mut b = Store::open_with(&e.data("b"), &e.dir, with_folder(&e, failing.clone())).unwrap();
    let head = b.head(fin_store::MAIN);
    assert_eq!(head, a.head(fin_store::MAIN), "b followed at open");
    commit(&mut a, "t1", vec![asset("/m/t1.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    failing.arm_reads(true);
    let r = e.poll_try(&mut b);
    let err = r
        .imports
        .iter()
        .find_map(|i| i.error.clone())
        .expect("the import failed");
    assert_eq!(err.code, "IO_ERROR", "{err:?}");
    assert!(
        err.message.contains("failing (test)"),
        "the scan's own error: {err:?}"
    );
    assert_eq!(b.head(fin_store::MAIN), head, "nothing imported");
    failing.arm_reads(false);
    e.poll_try(&mut b);
    assert_eq!(b.head(fin_store::MAIN), a.head(fin_store::MAIN));
}

/// `verify` reads the folder through the store's: a failing folder fails its folder checks.
#[test]
fn verify_reads_through_the_trait() {
    let e = env();
    let failing = Arc::new(Failing::local(&e.dir));
    let mut a = create(&e, "a", with_folder(&e, failing.clone())).unwrap();
    commit(&mut a, "t0", vec![asset("/m/t0.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    assert!(a.verify().ok, "{:?}", a.verify());
    failing.arm(true);
    let r = a.verify();
    assert!(!r.ok, "{r:?}");
    let failed: Vec<_> = r
        .checks
        .iter()
        .filter(|c| !c.ok)
        .map(|c| c.name.as_str())
        .collect();
    assert!(failed.contains(&"segment_checksums"), "{failed:?}");
    failing.arm(false);
}

/// The scan validates every directory it listed once more after reading: a link swapped in
/// meanwhile (here: that last validation fails) discards the whole scan's reads, and the
/// import reports a folder error instead of applying them.
#[test]
fn a_link_planted_during_a_scan_discards_its_reads() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/t0.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    let failing = Arc::new(Failing::local(&e.dir));
    let mut b = Store::open_with(&e.data("b"), &e.dir, with_folder(&e, failing.clone())).unwrap();
    let head = b.head(fin_store::MAIN);
    commit(&mut a, "t1", vec![asset("/m/t1.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    // One scan validates each listed directory before and after listing it (two each) and
    // then all of them at once: the last call is the final check.
    let mut scanner = fin_store::scan::Scanner::new();
    let before = failing.validations();
    scanner.scan_folder(failing.as_ref()).unwrap();
    let per_scan = failing.validations() - before;
    failing.fail_validate_after(per_scan - 1);
    let err = scanner.scan_folder(failing.as_ref()).unwrap_err();
    assert!(err.to_string().contains("swapped in"), "{err}");
    failing.fail_validate_after(-1);
    let reads = fin_store::scan::reads();
    failing.fail_validate_after(per_scan - 1);
    let r = e.poll_try(&mut b);
    failing.fail_validate_after(-1);
    assert!(fin_store::scan::reads() > reads, "the files were read");
    assert!(
        r.imports
            .iter()
            .any(|i| i.error.as_ref().is_some_and(|e| e.code == "IO_ERROR")),
        "{:?}",
        r.imports
    );
    assert_eq!(b.head(fin_store::MAIN), head, "nothing read was applied");
    e.poll_try(&mut b);
    assert_eq!(b.head(fin_store::MAIN), a.head(fin_store::MAIN));
}

/// What a scan costs the folder, per call (the review's lstat question, #326): one `list`
/// (each entry's metadata, as the scan's `DirEntry::metadata` was) per directory, a read
/// per file not cached, and on Unix no identity asked (the listing carries device and
/// inode, as before). A cached scan reads nothing.
#[test]
fn a_scan_lists_each_directory_once_and_asks_no_identity_on_unix() {
    let e = env();
    let mut a = e.create("a");
    for i in 0..3 {
        let id = format!("t{i}");
        commit(&mut a, &id, vec![asset(&format!("/m/{id}.mov"))]);
        assert_eq!(e.flush(&mut a), 1);
    }
    let rec = Recording::local(&e.dir);
    let mut scanner = fin_store::scan::Scanner::new();
    let count = |m: &str| rec.calls().iter().filter(|c| c.0 == m).count();
    let entries = scanner.scan_folder(&rec).unwrap();
    let segs = entries
        .iter()
        .filter(|e| matches!(e, fin_store::scan::Entry::Segment { .. }))
        .count();
    assert_eq!(segs, 3);
    // `.finisher`, `segments`, `segments/main`, `snapshots`, `compaction`, `devices` (its
    // conflict copies are listed, spec 4 §4.9.2), `leases` (its conflict copies, U2 stage 3).
    assert_eq!(count("list"), 7, "{:?}", rec.calls());
    assert_eq!(count("list_names"), 0);
    assert_eq!(count("stat"), 0);
    assert_eq!(count("read"), 3);
    assert_eq!(count("identity"), if cfg!(unix) { 0 } else { 3 });
    let before = rec.calls().len();
    assert_eq!(scanner.scan_folder(&rec).unwrap(), entries);
    let again: Vec<_> = rec.calls()[before..].iter().map(|c| c.0).collect();
    assert!(
        !again.contains(&"read"),
        "a cached scan reads nothing: {again:?}"
    );
    assert_eq!(again.iter().filter(|m| **m == "list").count(), 7);
}

/// A second implementation passes the suite `LocalFolder` passes (plan Step 5.6).
#[test]
fn mem_folder_passes_the_conformance_suite() {
    fin_store::folder::conformance::conformance(|| Box::new(MemFolder::new(Path::new("mem"))));
}

/// Plan Task 8: a project lives only in memory, its files in a `MemFolder` and its lease in a
/// `MemLeaseAuthority`. A creator and a follower share it; the lease passes from A to B through
/// the authority (B at a higher epoch, after the ordering rule's wait); B commits and exports;
/// A, back as a follower, imports B's record. The path the stores were given is never made.
#[test]
fn two_stores_share_a_project_through_memory() {
    use fin_store::ReadOnlyReason;
    use fin_store::folder::SegmentStore;
    let e = env();
    let mem = Arc::new(MemFolder::new(&e.dir));
    let auth = Arc::new(MemLeaseAuthority::new(e.clock.clone()));
    let opts = || {
        let mut o = with_folder(&e, mem.clone());
        o.backends.authority = Some(auth.clone());
        o
    };
    let mut a = create(&e, "a", opts()).unwrap();
    assert_eq!(held_epoch(&a), Some(1), "a holds the lease");
    for i in 0..2 {
        let id = format!("t{i}");
        commit(&mut a, &id, vec![asset(&format!("/m/{id}.mov"))]);
        assert_eq!(e.flush(&mut a), 1);
    }
    // No database for b: it is rebuilt from the folder in memory, then b follows.
    let mut b = Store::open_with(&e.data("b"), &e.dir, opts()).unwrap();
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
    b.acquire_for_test(fin_store::MAIN);
    assert_eq!(held_epoch(&b), None, "b follows");
    assert_eq!(
        b.read_only_for(fin_store::MAIN),
        Some(ReadOnlyReason::LeaseHeld)
    );
    assert_eq!(b.head(fin_store::MAIN), a.head(fin_store::MAIN));
    commit(&mut a, "t2", vec![asset("/m/t2.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    e.poll_try(&mut b);
    assert_eq!(b.head(fin_store::MAIN), a.head(fin_store::MAIN));
    assert_eq!(
        b.ops_since(fin_store::MAIN, 0).unwrap(),
        a.ops_since(fin_store::MAIN, 0).unwrap()
    );
    assert!(b.verify().ok, "{:?}", b.verify());
    // Status sees a conflict copy of the project file, which exists only in memory.
    let copy =
        fin_store::folder::FolderKey::parse("finisher.project (conflicted copy).json").unwrap();
    mem.put_once(&copy, b"{}").unwrap();
    e.poll_try(&mut b);
    let codes: Vec<_> = b.status().warnings.into_iter().map(|w| w.code).collect();
    assert!(
        codes.contains(&"PROJECT_FILE_CONFLICT".to_owned()),
        "{codes:?}"
    );
    mem.remove(&copy).unwrap();
    // A lets the lease go; B takes it at once, through the authority, above A's epoch.
    a.close().unwrap();
    e.poll_try(&mut b);
    let epoch = held_epoch(&b).expect("b takes the released lease");
    assert!(epoch > 1, "{epoch}");
    assert_eq!(
        b.read_only_for(fin_store::MAIN),
        Some(ReadOnlyReason::CatchingUp)
    );
    e.advance(10);
    e.poll_try(&mut b);
    assert_eq!(b.read_only_for(fin_store::MAIN), None);
    commit(&mut b, "u0", vec![asset("/m/u0.mov")]);
    assert_eq!(e.flush(&mut b), 1);
    // A comes back on its own database and follows: it imports B's record.
    let mut a = Store::open_with(&e.data("a"), &e.dir, opts()).unwrap();
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
    a.acquire_for_test(fin_store::MAIN);
    assert_eq!(
        a.read_only_for(fin_store::MAIN),
        Some(ReadOnlyReason::LeaseHeld)
    );
    e.poll_try(&mut a);
    assert_eq!(a.head(fin_store::MAIN), b.head(fin_store::MAIN));
    assert_eq!(
        a.ops_since(fin_store::MAIN, 0).unwrap(),
        b.ops_since(fin_store::MAIN, 0).unwrap()
    );
    assert!(a.verify().ok, "{:?}", a.verify());
    let files = mem.files();
    assert!(
        files.contains_key("finisher.project.json"),
        "{:?}",
        files.keys()
    );
    let segs: Vec<u64> = files
        .keys()
        .filter_map(|k| k.strip_prefix(".finisher/segments/main/"))
        .map(|n| fin_store::names::SegmentName::parse(n).unwrap().epoch())
        .collect();
    assert_eq!(segs.len(), 4, "{:?}", files.keys());
    assert_eq!(segs.iter().filter(|&&s| s == epoch).count(), 1, "{segs:?}");
    assert!(!e.dir.exists(), "the project folder's path was never made");
}

/// A store that goes away without releasing (dropped, as a crash) leaves the in-memory lease
/// held: a plain takeover is refused (`HELD`), and the follower takes it once the record is
/// stale on the authority's clock, then writes at the next epoch.
#[test]
fn a_dropped_store_leaves_the_memory_lease_to_go_stale() {
    use fin_store::ReadOnlyReason;
    let e = env();
    let mem = Arc::new(MemFolder::new(&e.dir));
    let auth = Arc::new(MemLeaseAuthority::new(e.clock.clone()));
    let opts = || {
        let mut o = with_folder(&e, mem.clone());
        o.backends.authority = Some(auth.clone());
        o
    };
    let mut a = create(&e, "a", opts()).unwrap();
    commit(&mut a, "t0", vec![asset("/m/t0.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    let mut b = Store::open_with(&e.data("b"), &e.dir, opts()).unwrap();
    drop(a);
    let refused = CoreError::from(b.takeover(false).unwrap_err());
    assert_eq!(refused.details["reason"], "HELD", "{refused:?}");
    e.poll_try(&mut b);
    assert_eq!(
        b.read_only_for(fin_store::MAIN),
        Some(ReadOnlyReason::LeaseHeld),
        "not stale yet"
    );
    e.advance(MemLeaseAuthority::STALE_AFTER.as_secs() + 1);
    e.poll_try(&mut b);
    assert_eq!(held_epoch(&b), Some(2), "{:?}", b.lease_state());
    e.advance(10);
    e.poll_try(&mut b);
    assert_eq!(b.read_only_for(fin_store::MAIN), None);
    commit(&mut b, "u0", vec![asset("/m/u0.mov")]);
    assert_eq!(e.flush(&mut b), 1);
    assert!(!e.dir.exists(), "the project folder's path was never made");
}

/// A measurement, run by hand (`--ignored --nocapture`): what `LocalFolder`'s listings cost
/// against the `std::fs` calls the store made before the seam, on the folder `FIN_MEASURE_DIR`
/// names (a NAS mount, say) or a temp dir. Each figure is the median of 9 runs.
#[test]
#[ignore = "a measurement"]
fn measure_listing_costs() {
    use fin_store::folder::{FolderKey, LocalFolder, SegmentStore};
    use std::time::Instant;
    let tmp = tempfile::tempdir().unwrap();
    let root =
        std::env::var_os("FIN_MEASURE_DIR").map_or_else(|| tmp.path().to_path_buf(), PathBuf::from);
    let dir = root.join(".finisher").join("segments").join("main");
    fs::create_dir_all(&dir).unwrap();
    let n = 2000;
    for i in 0..n {
        fs::write(dir.join(format!("f{i:05}.fseg")), b"x").unwrap();
    }
    let folder = LocalFolder::open(root.clone());
    let key = FolderKey::segments("main").unwrap();
    let median = |f: &mut dyn FnMut() -> usize| {
        let mut t: Vec<_> = (0..9)
            .map(|_| {
                let s = Instant::now();
                assert_eq!(f(), n);
                s.elapsed()
            })
            .collect();
        t.sort();
        t[4]
    };
    let raw_meta = median(&mut || {
        fs::read_dir(&dir)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().metadata().is_ok())
            .count()
    });
    let list = median(&mut || folder.list(&key).unwrap().entries.len());
    let raw_names = median(&mut || fs::read_dir(&dir).unwrap().count());
    let names = median(&mut || folder.list_names(&key, false).unwrap().entries.len());
    let ids = median(&mut || {
        folder
            .list(&key)
            .unwrap()
            .entries
            .iter()
            .filter(|l| l.meta.as_ref().unwrap().identity.is_some() || cfg!(not(unix)))
            .count()
    });
    println!(
        "{n} files: read_dir+metadata {raw_meta:?}, list {list:?}, list with identities {ids:?}; \
         read_dir {raw_names:?}, list_names (names only) {names:?}"
    );
    for i in 0..n {
        let _ = fs::remove_file(dir.join(format!("f{i:05}.fseg")));
    }
}

/// The store takes its lease from the authority it was given (`Backends::authority`, plan
/// Task 6): a double that counts its contenders and hands out a test lease at epoch 7. The
/// store commits and exports at that epoch, and no lease file appears in the folder.
#[test]
fn a_store_takes_its_lease_from_the_authority_it_was_given() {
    use fin_store::lease::LeaseState;
    use fin_store::lease::authority::{
        FixedLease, HeldLease, Holder, LeaseAuthority, LeaseContender, LeaseScope, Observed,
    };
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    #[derive(Debug, Default)]
    struct Counting(AtomicUsize);
    struct HandsOut;
    impl LeaseContender for HandsOut {
        fn try_acquire(
            &mut self,
            _floor: &mut dyn FnMut() -> Result<u64, fin_store::lease::LeaseLost>,
        ) -> Result<Box<dyn HeldLease>, LeaseState> {
            Ok(Box::new(FixedLease::new(7, true)))
        }
        fn takeover(
            &mut self,
            _confirm: bool,
            _floor: &mut dyn FnMut() -> Result<u64, fin_store::lease::LeaseLost>,
        ) -> Result<Box<dyn HeldLease>, CoreError> {
            Ok(Box::new(FixedLease::new(7, true)))
        }
    }
    impl LeaseAuthority for Counting {
        fn contender(&self, scope: &LeaseScope, who: &Holder) -> Box<dyn LeaseContender> {
            assert_eq!(*scope, LeaseScope::Branch(fin_store::MAIN.to_string()));
            assert!(!who.server_id.is_empty());
            self.0.fetch_add(1, SeqCst);
            Box::new(HandsOut)
        }
        fn observe(&self, _scope: &LeaseScope) -> Observed {
            Observed {
                record_present: true,
            }
        }
        fn fence_pass(
            &self,
            _held: &[(LeaseScope, u64)],
        ) -> fin_store::lease::authority::FencePass {
            unreachable!("the store does not run a shared pass on its project lease")
        }
    }

    let e = env();
    let auth = Arc::new(Counting::default());
    let mut opts = e.opts();
    opts.backends.authority = Some(auth.clone());
    let mut a = create(&e, "a", opts).unwrap();
    assert_eq!(auth.0.load(SeqCst), 1, "one contender, at create");
    assert_eq!(held_epoch(&a), Some(7));
    commit(&mut a, "t0", vec![asset("/m/t0.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    let segs = segments(&e.dir);
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].1.epoch(), 7, "written at the authority's epoch");
    let on_disk: Vec<String> = walk(&e.dir).into_keys().collect();
    assert!(!on_disk.iter().any(|k| lease_file(k)), "{on_disk:?}");
}
