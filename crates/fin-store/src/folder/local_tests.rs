//! `LocalFolder`'s own tests (`local.rs`).

use super::*;
use crate::folder::{FolderKey, Listing, Meta, SegmentStore, conformance::conformance};

fn temp_folder() -> (tempfile::TempDir, LocalFolder) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("project");
    std::fs::create_dir(&root).unwrap();
    (tmp, LocalFolder::new(root, StorageKind::Local))
}

/// A readable entry.
#[derive(Debug)]
struct Row {
    #[cfg_attr(not(unix), expect(dead_code, reason = "read by the unix link tests"))]
    key: Option<FolderKey>,
    name: String,
    m: Meta,
}

/// Every entry, which must be readable, the listing complete.
fn ok(got: Listing) -> Vec<Row> {
    assert!(got.cut_short.is_none(), "{got:?}");
    got.entries
        .into_iter()
        .map(|l| Row {
            m: l.meta.unwrap(),
            key: l.key,
            name: l.name,
        })
        .collect()
}

/// Identity is asked for, not listed (on Windows it opens the file, which would download
/// a placeholder): the scan asks for the files it caches, also those right in
/// `.finisher/`. A placeholder (here marked by the scan's hook) is listed as one.
#[test]
fn identity_is_asked_for_and_placeholders_are_listed() {
    let (_tmp, f) = temp_folder();
    let dir = FolderKey::segments("main").unwrap();
    f.make_dir(&dir).unwrap();
    for n in ["kept.fseg", "remote.fseg"] {
        f.put_once(&dir.child(n).unwrap(), b"x").unwrap();
    }
    let remote = f.path(&dir.child("remote.fseg").unwrap());
    crate::scan::mark_placeholder(&remote);
    let got = ok(f.list(&dir).unwrap());
    let stat = f.stat(&dir.child("remote.fseg").unwrap()).unwrap().unwrap();
    crate::scan::clear_placeholders();
    let rows: Vec<_> = got
        .iter()
        .map(|l| (l.name.as_str(), l.m.placeholder))
        .collect();
    assert_eq!(rows, [("kept.fseg", false), ("remote.fseg", true)]);
    assert!(stat.placeholder, "{stat:?}");
    let in_dot = FolderKey::dot().child("lease.json").unwrap();
    f.put_once(&in_dot, b"{}").unwrap();
    for key in [dir.child("kept.fseg").unwrap(), in_dot] {
        let path = f.path(&key);
        let want =
            crate::scan::file::file_identity(&path, &std::fs::symlink_metadata(&path).unwrap());
        assert_eq!(f.identity(&key).unwrap(), want, "{key}");
        assert_eq!(want.is_some(), cfg!(any(unix, windows)), "{key}");
    }
    assert_eq!(f.identity(&dir.child("gone").unwrap()).unwrap(), None);
}

#[test]
fn local_folder_passes_the_conformance_suite() {
    let dirs = std::sync::Mutex::new(Vec::new());
    conformance(|| {
        let (tmp, folder) = temp_folder();
        dirs.lock().unwrap().push(tmp);
        Box::new(folder)
    });
}

#[test]
fn keys_resolve_under_the_root() {
    let (_tmp, f) = temp_folder();
    let key = FolderKey::segments("main")
        .unwrap()
        .child("a.fseg")
        .unwrap();
    assert_eq!(
        f.path(&key),
        f.root()
            .join(".finisher")
            .join("segments")
            .join("main")
            .join("a.fseg")
    );
    assert_eq!(f.describe(&key), f.path(&key));
    assert_eq!(f.kind(), StorageKind::Local);
}

/// The probe `refresh_listing` could not remove is handed back as a key, to be removed.
#[test]
fn refresh_listing_returns_a_probe_it_could_not_remove() {
    let (_tmp, f) = temp_folder();
    let dir = FolderKey::segments("main").unwrap();
    f.make_dir(&dir).unwrap();
    crate::scan::keep_refresh_probes_for_test(true);
    let left = f.refresh_listing(&dir);
    crate::scan::keep_refresh_probes_for_test(false);
    let probe = left.unwrap();
    assert_eq!(probe.parent(), Some(dir.clone()));
    assert!(crate::names::is_temp(probe.name().unwrap()));
    assert_eq!(ok(f.list(&dir).unwrap()).len(), 1);
    f.remove(&probe).unwrap();
    assert!(f.list(&dir).unwrap().entries.is_empty());
}

#[cfg(unix)]
mod links {
    use super::*;
    use crate::folder::{ReadHow, What};
    use std::os::unix::fs::symlink;

    /// `segments/main` is a link to a directory outside the project.
    fn linked() -> (tempfile::TempDir, LocalFolder, std::path::PathBuf) {
        let (tmp, f) = temp_folder();
        let outside = tmp.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("a.fseg"), b"theirs").unwrap();
        f.make_dir(&FolderKey::segments_root()).unwrap();
        symlink(&outside, f.path(&FolderKey::segments("main").unwrap())).unwrap();
        (tmp, f, outside)
    }

    fn main_key(name: &str) -> FolderKey {
        FolderKey::segments("main").unwrap().child(name).unwrap()
    }

    #[test]
    fn stat_does_not_follow_a_link() {
        let (_tmp, f, _) = linked();
        let got = f
            .stat(&FolderKey::segments("main").unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(got.what, What::Other);
        let listed = ok(f.list(&FolderKey::segments_root()).unwrap());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].m.what, What::Other);
    }

    /// `validate` refuses a reserved directory reached through a link, from `.finisher` down
    /// (`reserved::no_links`); the other methods never check by themselves (callers validate
    /// where they did before the seam), so the store's checks stay exactly where they were.
    #[test]
    fn validate_refuses_a_link_and_nothing_else_checks() {
        let (_tmp, f, outside) = linked();
        let dir = FolderKey::segments("main").unwrap();
        let linked = |e: std::io::Error| assert!(crate::reserved::is_linked(&e), "{e}");
        linked(
            f.validate(&[FolderKey::segments_root(), dir.clone()])
                .unwrap_err(),
        );
        linked(
            f.validate(std::slice::from_ref(&main_key("a.fseg")))
                .unwrap_err(),
        );
        f.validate(&[
            FolderKey::dot(),
            FolderKey::segments_root(),
            FolderKey::devices(),
        ])
        .unwrap();
        assert_eq!(
            f.read(&main_key("a.fseg"), ReadHow::Plain).unwrap(),
            b"theirs"
        );
        assert_eq!(
            ok(f.list(&dir).unwrap()).len(),
            1,
            "listed through the link"
        );
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
    }

    /// `.finisher` itself as a link is refused by `validate` (the scan checks it before and
    /// after listing it); `is_dir` follows it, as `Path::is_dir` does for the project file's
    /// read.
    #[test]
    fn a_linked_dot_is_refused_by_validate() {
        let (tmp, f) = temp_folder();
        let outside = tmp.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        symlink(&outside, f.path(&FolderKey::dot())).unwrap();
        f.make_dir(&FolderKey::dot()).unwrap();
        let e = f.validate(&[FolderKey::dot()]).unwrap_err();
        assert!(crate::reserved::is_linked(&e), "{e}");
        assert!(f.is_dir(&FolderKey::dot()));
        let st = f.stat(&FolderKey::dot()).unwrap().unwrap();
        assert_eq!(st.what, What::Other, "stat does not follow it");
    }

    /// The epoch floor (`highest_segment_epoch`): `.finisher/segments` as a link reads 0 (the
    /// store's own I/O refuses it); a link check that fails for another reason (an `lstat`
    /// refused) refuses the floor, naming the directory (plan Task 7, 7.2).
    #[test]
    fn the_floor_reads_a_link_as_0_and_refuses_a_failed_check() {
        let (tmp, f) = temp_folder();
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(outside.join("main")).unwrap();
        std::fs::write(
            outside
                .join("main")
                .join("00000009-000000000001-000000000001-0123456789ab.fseg"),
            b"x",
        )
        .unwrap();
        f.make_dir(&FolderKey::dot()).unwrap();
        let segs = f.path(&FolderKey::segments_root());
        symlink(&outside, &segs).unwrap();
        let store: &dyn SegmentStore = &f;
        assert_eq!(store.highest_segment_epoch().unwrap(), 0);
        std::fs::remove_file(&segs).unwrap();
        f.make_dir(&FolderKey::segments_root()).unwrap();
        crate::reserved::fail_link_checks_for_test(&segs, true);
        let got = store.highest_segment_epoch();
        crate::reserved::fail_link_checks_for_test(&segs, false);
        let lost = got.unwrap_err();
        assert!(lost.transient);
        assert!(
            lost.reason
                .starts_with("cannot list .finisher/segments in full: ")
                && lost
                    .reason
                    .ends_with("; fix the folder's permissions or mount"),
            "{}",
            lost.reason
        );
        assert!(
            !lost.reason.contains(&*tmp.path().to_string_lossy()),
            "relative only"
        );
    }

    /// An entry whose metadata cannot be read is still listed under its name, with the
    /// error as its metadata; the listing itself does not fail. (A directory without search permission: `lstat`
    /// of its entries is refused.)
    #[test]
    fn an_unreadable_entry_is_an_err_entry() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: no arguments, no side effects.
        if unsafe { libc::geteuid() } == 0 {
            return; // root reads anyway
        }
        let (_tmp, f) = temp_folder();
        let dir = FolderKey::compaction();
        f.make_dir(&dir).unwrap();
        f.put_once(&dir.child("m.json").unwrap(), b"{}").unwrap();
        let path = f.path(&dir);
        let set = |mode| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
        set(0o444).unwrap();
        let got = f.list(&dir);
        set(0o755).unwrap();
        let got = got.unwrap();
        assert!(got.cut_short.is_none(), "{got:?}");
        assert_eq!(got.entries.len(), 1);
        let l = got.entries.into_iter().next().unwrap();
        assert_eq!(l.name, "m.json", "named, as manifest::list sees it today");
        assert_eq!(l.key, Some(dir.child("m.json").unwrap()));
        let e = l.meta.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{e}");
    }

    /// Outside the reserved directories nothing is link-checked, as today: the project
    /// folder itself may be reached through a link.
    #[test]
    fn a_linked_project_folder_is_used() {
        let (tmp, f) = temp_folder();
        let via = tmp.path().join("via");
        symlink(f.root(), &via).unwrap();
        let g = LocalFolder::new(via, StorageKind::Local);
        g.publish_replacing(&FolderKey::project_file(), b"{}", &mut || Ok(()))
            .unwrap();
        assert_eq!(ok(g.list(&FolderKey::root()).unwrap()).len(), 1);
        g.make_dir(&FolderKey::devices()).unwrap();
        g.put_once(&FolderKey::devices().child("c.json").unwrap(), b"{}")
            .unwrap();
        assert_eq!(
            f.read(
                &FolderKey::devices().child("c.json").unwrap(),
                ReadHow::Plain
            )
            .unwrap(),
            b"{}"
        );
    }

    /// A name that is not a key (here a `\`, valid in a Unix name) is listed without one.
    #[test]
    fn a_name_that_is_not_a_key_is_listed_without_one() {
        let (_tmp, f) = temp_folder();
        let dir = FolderKey::compaction();
        f.make_dir(&dir).unwrap();
        std::fs::write(f.path(&dir).join("a\\b"), b"x").unwrap();
        let got = ok(f.list(&dir).unwrap());
        assert_eq!((got[0].key.as_ref(), got[0].name.as_str()), (None, "a\\b"));
    }

    /// Sorted by the name as the OS spells it, not by its lossy form: `\u{fffe}` (bytes
    /// EF BF BE) before the byte FF, although U+FFFD sorts before U+FFFE.
    #[cfg(not(target_vendor = "apple"))]
    #[test]
    fn sorted_by_the_os_name() {
        use std::os::unix::ffi::OsStrExt;
        let (_tmp, f) = temp_folder();
        let dir = FolderKey::compaction();
        f.make_dir(&dir).unwrap();
        for n in [&b"\xff"[..], "\u{fffe}".as_bytes()] {
            std::fs::write(f.path(&dir).join(std::ffi::OsStr::from_bytes(n)), b"").unwrap();
        }
        let names: Vec<_> = ok(f.list(&dir).unwrap())
            .into_iter()
            .map(|l| l.name)
            .collect();
        assert_eq!(names, ["\u{fffe}", "\u{fffd}"]);
    }

    /// A name that is not UTF-8 is listed without a key, under its lossy name (APFS
    /// refuses such names).
    #[cfg(not(target_vendor = "apple"))]
    #[test]
    fn a_name_that_is_not_utf8_is_listed_without_a_key() {
        use std::os::unix::ffi::OsStrExt;
        let (_tmp, f) = temp_folder();
        let dir = FolderKey::compaction();
        f.make_dir(&dir).unwrap();
        let name = std::ffi::OsStr::from_bytes(b"bad\xff.json");
        std::fs::write(f.path(&dir).join(name), b"x").unwrap();
        let got = ok(f.list(&dir).unwrap());
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].key, None);
        assert_eq!(got[0].name, "bad\u{fffd}.json");
        assert_eq!((got[0].m.what, got[0].m.len), (What::File, 1));
    }
}

/// #58, #43: which missing project files are retried. On a network share a folder or a parent
/// the cache hides is; a hidden parent only where the cache can hide it that long (a macOS
/// share, its grandparent's listing refreshed; a Linux NFS mount's negative lookups); a local
/// folder, a missing grandparent and a missing parent elsewhere fail at once.
#[test]
fn a_hidden_parent_is_retried_only_where_the_cache_hides_it() {
    let w = Duration::from_secs(12);
    let zero = (Duration::ZERO, false);
    assert_eq!(
        missing_retry(0, StorageKind::Network, true, true, w),
        (w, true)
    );
    assert_eq!(
        missing_retry(1, StorageKind::Network, false, false, w),
        (w, false)
    );
    assert_eq!(
        missing_retry(2, StorageKind::Network, true, true, w),
        (w, true)
    );
    assert_eq!(
        missing_retry(2, StorageKind::Network, false, true, w),
        (w, false)
    );
    assert_eq!(
        missing_retry(2, StorageKind::Network, false, false, w),
        zero
    );
    assert_eq!(missing_retry(1, StorageKind::Local, false, true, w), zero);
    assert_eq!(missing_retry(2, StorageKind::Local, true, true, w), zero);
}

/// Only "not found" and "not a directory" (and a non-directory) count as missing.
#[test]
fn only_a_missing_path_is_not_maybe_a_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("f");
    std::fs::write(&file, b"x").unwrap();
    assert!(may_be_dir(tmp.path()));
    assert!(!may_be_dir(&tmp.path().join("missing")));
    assert!(!may_be_dir(&file));
    assert!(!may_be_dir(&file.join("below")));
}

/// #43: a Linux NFS client answers "not found" from a cached negative lookup until the parent
/// directory's attributes time out (measured 30 s at the defaults), so the project file's read
/// retries the folder's negative-lookup window, a hidden parent included; elsewhere 12 s.
#[test]
fn a_linux_nfs_share_retries_a_missing_project_file_for_its_negative_lookups() {
    use crate::storage_kind::DirCache;
    let twelve = crate::project_file::NETWORK_RETRY;
    assert_eq!(twelve, Duration::from_secs(12));
    assert_eq!(network_retry(DirCache::default()), (twelve, false));
    let mac = DirCache {
        refresh: true,
        ..DirCache::default()
    };
    assert_eq!(network_retry(mac), (twelve, true));
    let nfs = DirCache {
        window: Duration::from_secs(65),
        refresh: false,
        negative_lookups: Some(Duration::from_secs(65)),
    };
    assert_eq!(network_retry(nfs), (Duration::from_secs(65), true));
    // A long cache (`actimeo=600`) does not make a typo'd path wait ten minutes.
    let long = DirCache {
        window: Duration::from_secs(605),
        refresh: false,
        negative_lookups: Some(Duration::from_secs(605)),
    };
    assert_eq!(network_retry(long), (NFS_RETRY_CAP, true));
}

/// #58: on a macOS share (the test hook) a project whose parent another host makes after the
/// open began opens once the parent shows, and meanwhile a probe was made in the grandparent
/// (its listing refreshed; probes kept, as `project_file`'s test keeps them for the parent).
/// A project that never shows still fails `PROJECT_NOT_FOUND` after the window. No real smbfs:
/// the hook stands in for the share.
#[test]
fn a_project_in_a_parent_the_share_hides_opens_when_it_shows() {
    use crate::project_file::{Genesis, ProjectFile, network_for_test, read_project_file};
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join("run");
    let dir = parent.join("p");
    network_for_test(Some(Duration::from_secs(10)));
    crate::scan::keep_refresh_probes_for_test(true);
    let file = ProjectFile::new(
        "01jbcdefghjkmnpqrstvwxyz00",
        Genesis {
            name: "Demo".into(),
            rate: fin_core::Rational::from_int(30),
        },
        "network".into(),
    );
    let creator = std::thread::spawn({
        let (grand, dir) = (tmp.path().to_path_buf(), dir.clone());
        move || {
            std::thread::sleep(Duration::from_millis(400));
            // Before the parent exists: the read has refreshed the grandparent's listing.
            let probed = std::fs::read_dir(&grand)
                .unwrap()
                .any(|e| crate::names::is_temp(&e.unwrap().file_name().to_string_lossy()));
            std::fs::create_dir_all(&dir).unwrap();
            crate::project_file::write(&LocalFolder::new(dir, StorageKind::Local), &file).unwrap();
            probed
        }
    });
    let t = std::time::Instant::now();
    assert_eq!(read_project_file(&dir).unwrap().name, "Demo");
    assert!(t.elapsed() >= Duration::from_millis(350));
    assert!(creator.join().unwrap(), "a probe in the grandparent");
    crate::scan::keep_refresh_probes_for_test(false);
    network_for_test(Some(Duration::from_millis(300)));
    let t = std::time::Instant::now();
    match read_project_file(&tmp.path().join("never").join("p")) {
        Err(crate::StoreError::Core(e)) => assert_eq!(e.code, "PROJECT_NOT_FOUND"),
        other => panic!("{other:?}"),
    }
    assert!(t.elapsed() >= Duration::from_millis(300));
    network_for_test(None);
}

/// #58 review: a relative root (`run/p`) is resolved before its parent and grandparent are
/// taken, so the grandparent refreshed is the working directory, not an empty path.
#[test]
fn a_relative_roots_grandparent_is_the_working_directory() {
    let cwd = std::env::current_dir().unwrap();
    let (root, parent, grand) = root_and_above(Path::new("run/p"));
    assert_eq!(root, cwd.join("run/p"));
    assert_eq!(parent.as_deref(), Some(cwd.join("run").as_path()));
    assert_eq!(grand.as_deref(), Some(cwd.as_path()));
}

/// A branch's floor (U2 stage 3 Task 2) reads only `segments/<branch>/`: another branch's
/// higher epoch does not count, and neither does its unreadable listing.
#[test]
fn a_branch_floor_reads_only_its_own_segments() {
    let (_tmp, f) = temp_folder();
    let seg = |b: &str, e: u32| {
        let dir = f.path(&FolderKey::segments(b).unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!(
                "{e:08}-000000000001-000000000001-0123456789ab.fseg"
            )),
            b"x",
        )
        .unwrap();
    };
    seg("main", 20);
    seg("br1", 9);
    let store: &dyn SegmentStore = &f;
    assert_eq!(store.highest_segment_epoch().unwrap(), 20);
    assert_eq!(store.highest_branch_segment_epoch("br1").unwrap(), 9);
    assert_eq!(store.highest_branch_segment_epoch("main").unwrap(), 20);
    assert_eq!(store.highest_branch_segment_epoch("br2").unwrap(), 0);
}
