//! The behaviour every [`SegmentStore`] shares, as a suite any implementation runs: `make`
//! gives a fresh, empty folder per case. [`LocalFolder`](super::LocalFolder) runs it in its
//! tests; a test-only second implementation runs it from the integration tests (plan Task 8).
//!
//! The listing rules: a missing directory is `NotFound` (as `read_dir`; each caller keeps its
//! own policy for it), an entry that vanishes while it is listed is named with `NotFound` as
//! its metadata. What only a filesystem can set up (links, names that are not UTF-8) is in
//! `local.rs`'s tests.

use std::collections::BTreeSet;
use std::io::ErrorKind;

use fin_core::CoreError;

use super::{FolderKey, Meta, PublishError, ReadHow, SegmentStore, What};

type Case = fn(&dyn SegmentStore);

const CASES: &[(&str, Case)] = &[
    ("put_once_never_replaces", put_once_never_replaces),
    (
        "put_once_of_an_existing_name_is_already_exists_even_with_equal_bytes",
        put_once_of_an_existing_name_is_already_exists_even_with_equal_bytes,
    ),
    ("read_missing_is_not_found", read_missing_is_not_found),
    (
        "read_gives_the_bytes_every_way",
        read_gives_the_bytes_every_way,
    ),
    (
        "read_through_counts_the_bytes",
        read_through_counts_the_bytes,
    ),
    (
        "list_reports_files_dirs_len_and_names",
        list_reports_files_dirs_len_and_names,
    ),
    (
        "list_of_a_missing_dir_is_not_found",
        list_of_a_missing_dir_is_not_found,
    ),
    ("list_of_a_file_is_an_error", list_of_a_file_is_an_error),
    (
        "list_names_gives_names_and_types",
        list_names_gives_names_and_types,
    ),
    (
        "is_dir_of_dirs_files_and_missing",
        is_dir_of_dirs_files_and_missing,
    ),
    (
        "rename_noreplace_moves_and_never_replaces",
        rename_noreplace_moves_and_never_replaces,
    ),
    (
        "list_names_entries_removed_while_listing",
        list_names_entries_removed_while_listing,
    ),
    (
        "stat_reports_files_dirs_and_missing",
        stat_reports_files_dirs_and_missing,
    ),
    ("remove_missing_is_not_found", remove_missing_is_not_found),
    (
        "publish_replacing_swaps_whole_contents",
        publish_replacing_swaps_whole_contents,
    ),
    (
        "publish_replacing_refused_keeps_the_old_bytes_and_no_stage",
        publish_replacing_refused_keeps_the_old_bytes_and_no_stage,
    ),
    (
        "publish_replacing_io_error_leaves_nothing",
        publish_replacing_io_error_leaves_nothing,
    ),
    ("make_dir_is_idempotent", make_dir_is_idempotent),
    ("sync_dir_of_a_dir_is_ok", sync_dir_of_a_dir_is_ok),
    (
        "remove_empty_root_keeps_a_full_root",
        remove_empty_root_keeps_a_full_root,
    ),
    (
        "remove_empty_root_of_an_empty_root_is_ok",
        remove_empty_root_of_an_empty_root_is_ok,
    ),
    (
        "refresh_listing_leaves_nothing_behind",
        refresh_listing_leaves_nothing_behind,
    ),
    ("validate_plain_dirs_is_ok", validate_plain_dirs_is_ok),
    ("describe_names_the_key", describe_names_the_key),
    (
        "identity_is_stable_and_none_when_missing",
        identity_is_stable_and_none_when_missing,
    ),
];

/// Runs every case on a fresh folder from `make`; panics naming the first case that fails.
pub fn conformance(make: impl Fn() -> Box<dyn SegmentStore>) {
    for (name, case) in CASES {
        let store = make();
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(store.as_ref())));
        if let Err(e) = run {
            let why = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_default();
            panic!("conformance case {name} failed for {store:?}: {why}");
        }
    }
}

fn seg(branch: &str) -> FolderKey {
    FolderKey::segments(branch).unwrap()
}

fn child(dir: &FolderKey, name: &str) -> FolderKey {
    dir.child(name).unwrap()
}

/// `dir` made, with `name` put into it.
fn put(s: &dyn SegmentStore, dir: &FolderKey, name: &str, bytes: &[u8]) -> FolderKey {
    s.make_dir(dir).unwrap();
    let key = child(dir, name);
    s.put_once(&key, bytes).unwrap();
    key
}

/// A readable entry: its key, name and metadata.
#[derive(Debug)]
struct Row {
    key: Option<FolderKey>,
    name: String,
    m: Meta,
}

/// `dir`'s entries, each of which must be readable, the listing complete.
fn listed(s: &dyn SegmentStore, dir: &FolderKey) -> Vec<Row> {
    let got = s.list(dir).unwrap();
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

/// `dir` lists nothing: missing, or empty.
fn is_empty(s: &dyn SegmentStore, dir: &FolderKey) -> bool {
    match s.list(dir) {
        Ok(got) => got.cut_short.is_none() && got.entries.is_empty(),
        Err(e) => e.kind() == ErrorKind::NotFound,
    }
}

fn names(s: &dyn SegmentStore, dir: &FolderKey) -> Vec<String> {
    listed(s, dir).into_iter().map(|l| l.name).collect()
}

fn put_once_never_replaces(s: &dyn SegmentStore) {
    let key = put(s, &seg("main"), "a.fseg", b"first");
    let e = s.put_once(&key, b"second, longer").unwrap_err();
    assert_eq!(e.kind(), ErrorKind::AlreadyExists, "{e}");
    assert_eq!(s.read(&key, ReadHow::Plain).unwrap(), b"first");
    assert_eq!(names(s, &seg("main")), ["a.fseg"]);
}

/// `fsio::write_once` refuses any existing name: callers verify by reading back.
fn put_once_of_an_existing_name_is_already_exists_even_with_equal_bytes(s: &dyn SegmentStore) {
    let key = put(s, &FolderKey::compaction(), "m.json", b"same");
    let e = s.put_once(&key, b"same").unwrap_err();
    assert_eq!(e.kind(), ErrorKind::AlreadyExists, "{e}");
    assert_eq!(s.read(&key, ReadHow::Uncached).unwrap(), b"same");
}

const ALL_READS: [ReadHow; 4] = [
    ReadHow::Uncached,
    ReadHow::UncachedOnce,
    ReadHow::Plain,
    ReadHow::Hydrating,
];

fn read_missing_is_not_found(s: &dyn SegmentStore) {
    s.make_dir(&seg("main")).unwrap();
    for how in ALL_READS {
        let e = s.read(&child(&seg("main"), "gone.fseg"), how).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::NotFound, "{how:?}: {e}");
    }
    let e = s
        .read(&child(&seg("br9"), "x"), ReadHow::Plain)
        .unwrap_err();
    assert_eq!(e.kind(), ErrorKind::NotFound, "missing dir: {e}");
}

fn read_gives_the_bytes_every_way(s: &dyn SegmentStore) {
    let bytes: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
    let key = put(s, &seg("main"), "big.fseg", &bytes);
    for how in ALL_READS {
        assert_eq!(s.read(&key, how).unwrap(), bytes, "{how:?}");
    }
    let empty = put(s, &seg("main"), "empty", b"");
    assert_eq!(s.read(&empty, ReadHow::Uncached).unwrap(), b"");
}

fn read_through_counts_the_bytes(s: &dyn SegmentStore) {
    let key = put(s, &seg("main"), "a.fseg", &[7; 5000]);
    assert_eq!(s.read_through(&key).unwrap(), 5000);
    let e = s.read_through(&child(&seg("main"), "gone")).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::NotFound, "{e}");
}

fn list_reports_files_dirs_len_and_names(s: &dyn SegmentStore) {
    let root = FolderKey::segments_root();
    put(s, &seg("main"), "b.fseg", b"bb");
    put(s, &seg("br2"), "x", b"");
    s.make_dir(&root).unwrap();
    s.put_once(&child(&root, "loose.fseg"), b"loose").unwrap();
    s.put_once(&child(&root, "ä ü.json"), b"1").unwrap();
    let got = listed(s, &root);
    let rows: Vec<(String, What, Option<u64>)> = got
        .iter()
        .map(|l| {
            (
                l.name.clone(),
                l.m.what,
                (l.m.what == What::File).then_some(l.m.len),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("br2".to_owned(), What::Dir, None),
            ("loose.fseg".to_owned(), What::File, Some(5)),
            ("main".to_owned(), What::Dir, None),
            ("ä ü.json".to_owned(), What::File, Some(1)),
        ]
    );
    for l in &got {
        assert_eq!(l.key.as_ref(), Some(&child(&root, &l.name)), "{l:?}");
        assert!(!l.m.placeholder, "{l:?}");
    }
    let main = listed(s, &seg("main"));
    assert_eq!(main.len(), 1);
    assert_eq!((main[0].name.as_str(), main[0].m.len), ("b.fseg", 2));
    assert!(main[0].m.modified.is_some());
}

fn list_of_a_missing_dir_is_not_found(s: &dyn SegmentStore) {
    for dir in [seg("main"), FolderKey::devices()] {
        let e = s.list(&dir).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::NotFound, "{dir}: {e}");
        let e = s.list_names(&dir, false).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::NotFound, "{dir}: {e}");
    }
}

/// Listing a file fails (the kind is the store's: `NotADirectory` on a filesystem).
fn list_of_a_file_is_an_error(s: &dyn SegmentStore) {
    let key = put(s, &FolderKey::compaction(), "m.json", b"{}");
    assert!(s.list(&key).is_err());
    assert!(s.list_names(&key, true).is_err());
}

fn list_names_gives_names_and_types(s: &dyn SegmentStore) {
    let root = FolderKey::segments_root();
    put(s, &seg("main"), "b.fseg", b"bb");
    s.put_once(&child(&root, "loose.fseg"), b"loose").unwrap();
    let bare = s.list_names(&root, false).unwrap();
    assert!(bare.entries.iter().all(|n| n.what.is_none()), "{bare:?}");
    let got = s.list_names(&root, true).unwrap();
    assert!(got.cut_short.is_none(), "{got:?}");
    let rows: Vec<(Option<FolderKey>, String, What)> = got
        .entries
        .into_iter()
        .map(|n| (n.key, n.name, n.what.unwrap().unwrap()))
        .collect();
    assert_eq!(
        rows,
        [
            (
                Some(child(&root, "loose.fseg")),
                "loose.fseg".to_owned(),
                What::File
            ),
            (Some(seg("main")), "main".to_owned(), What::Dir),
        ]
    );
}

fn is_dir_of_dirs_files_and_missing(s: &dyn SegmentStore) {
    let key = put(s, &seg("main"), "a.fseg", b"a");
    assert!(s.is_dir(&seg("main")));
    assert!(s.is_dir(&FolderKey::dot()));
    assert!(s.is_dir(&FolderKey::root()));
    assert!(!s.is_dir(&key));
    assert!(!s.is_dir(&seg("br5")));
}

fn rename_noreplace_moves_and_never_replaces(s: &dyn SegmentStore) {
    let dir = FolderKey::devices();
    let a = put(s, &dir, "set-a.json", b"a");
    let b = put(s, &dir, "set-b.json", b"b");
    let e = s.rename_noreplace(&a, &b).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::AlreadyExists, "{e}");
    assert_eq!(s.read(&b, ReadHow::Plain).unwrap(), b"b");
    let to = child(&dir, "set-a.json.corrupt");
    s.rename_noreplace(&a, &to).unwrap();
    assert_eq!(s.read(&to, ReadHow::Plain).unwrap(), b"a");
    assert_eq!(s.stat(&a).unwrap(), None);
    let e = s.rename_noreplace(&a, &child(&dir, "x")).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::NotFound, "{e}");
}

/// Entries removed by another thread while the directory is listed never fail the listing:
/// each is readable or, gone between the listing and its metadata, `NotFound` (still named,
/// for the callers that only need names; the scan leaves it out).
fn list_names_entries_removed_while_listing(s: &dyn SegmentStore) {
    let dir = seg("main");
    let all: BTreeSet<String> = (0..64).map(|i| format!("f{i:03}")).collect();
    for n in &all {
        put(s, &dir, n, b"x");
    }
    std::thread::scope(|scope| {
        let remover = scope.spawn(|| {
            for n in &all {
                s.remove(&child(&dir, n)).unwrap();
            }
        });
        while !remover.is_finished() {
            let got = s.list(&dir).unwrap();
            assert!(got.cut_short.is_none(), "{got:?}");
            for l in got.entries {
                assert!(all.contains(&l.name), "{l:?}");
                assert_eq!(l.key, Some(child(&dir, &l.name)));
                if let Err(e) = &l.meta {
                    assert_eq!(e.kind(), ErrorKind::NotFound, "{l:?}");
                }
            }
        }
        remover.join().unwrap();
    });
    assert!(is_empty(s, &dir));
}

fn stat_reports_files_dirs_and_missing(s: &dyn SegmentStore) {
    let key = put(s, &seg("main"), "a.fseg", b"abc");
    let f = s.stat(&key).unwrap().unwrap();
    assert_eq!((f.what, f.len), (What::File, 3));
    assert_eq!(s.stat(&seg("main")).unwrap().unwrap().what, What::Dir);
    assert_eq!(s.stat(&child(&seg("main"), "gone")).unwrap(), None);
    assert_eq!(s.stat(&child(&seg("br4"), "gone")).unwrap(), None);
}

fn remove_missing_is_not_found(s: &dyn SegmentStore) {
    let key = put(s, &FolderKey::compaction(), "m.json", b"{}");
    s.remove(&key).unwrap();
    let e = s.remove(&key).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::NotFound, "{e}");
    assert_eq!(s.stat(&key).unwrap(), None);
}

fn allow() -> impl FnMut() -> Result<(), CoreError> {
    || Ok(())
}

fn publish_replacing_swaps_whole_contents(s: &dyn SegmentStore) {
    let key = FolderKey::project_file();
    s.publish_replacing(&key, b"a long first version", &mut allow())
        .unwrap();
    s.publish_replacing(&key, b"short", &mut allow()).unwrap();
    assert_eq!(s.read(&key, ReadHow::Plain).unwrap(), b"short");
    assert_eq!(names(s, &FolderKey::root()), ["finisher.project.json"]);
}

fn publish_replacing_refused_keeps_the_old_bytes_and_no_stage(s: &dyn SegmentStore) {
    let key = FolderKey::project_file();
    s.publish_replacing(&key, b"old", &mut allow()).unwrap();
    let mut calls = 0;
    let mut refuse = || {
        calls += 1;
        Err(CoreError::new("LEASE_LOST", "the lease changed"))
    };
    match s.publish_replacing(&key, b"new", &mut refuse) {
        Err(PublishError::Refused(e)) => {
            assert_eq!(
                (e.code.as_str(), e.message.as_str()),
                ("LEASE_LOST", "the lease changed")
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(calls, 1);
    assert_eq!(s.read(&key, ReadHow::Plain).unwrap(), b"old");
    assert_eq!(names(s, &FolderKey::root()), ["finisher.project.json"]);
}

fn publish_replacing_io_error_leaves_nothing(s: &dyn SegmentStore) {
    let key = child(&seg("main"), "never");
    let mut calls = 0;
    let mut count = || {
        calls += 1;
        Ok(())
    };
    match s.publish_replacing(&key, b"x", &mut count) {
        Err(PublishError::Io(e)) => assert_eq!(e.kind(), ErrorKind::NotFound, "{e}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(calls, 0, "nothing was staged, nothing to check");
    assert!(is_empty(s, &seg("main")));
}

fn make_dir_is_idempotent(s: &dyn SegmentStore) {
    let dir = FolderKey::snapshots("br3").unwrap();
    s.make_dir(&dir).unwrap();
    s.make_dir(&dir).unwrap();
    assert_eq!(s.stat(&dir).unwrap().unwrap().what, What::Dir);
    assert!(is_empty(s, &dir));
}

fn sync_dir_of_a_dir_is_ok(s: &dyn SegmentStore) {
    put(s, &FolderKey::devices(), "c.json", b"{}");
    s.sync_dir(&FolderKey::devices()).unwrap();
}

fn remove_empty_root_keeps_a_full_root(s: &dyn SegmentStore) {
    let key = FolderKey::project_file();
    s.publish_replacing(&key, b"{}", &mut allow()).unwrap();
    assert!(s.remove_empty_root().is_err());
    assert_eq!(s.read(&key, ReadHow::Plain).unwrap(), b"{}");
}

fn remove_empty_root_of_an_empty_root_is_ok(s: &dyn SegmentStore) {
    s.remove_empty_root().unwrap();
    assert!(is_empty(s, &FolderKey::root()));
}

fn refresh_listing_leaves_nothing_behind(s: &dyn SegmentStore) {
    let dir = seg("main");
    put(s, &dir, "a.fseg", b"a");
    assert_eq!(s.refresh_listing(&dir), None);
    assert_eq!(names(s, &dir), ["a.fseg"]);
    // A missing directory: nothing to refresh, nothing made.
    assert_eq!(s.refresh_listing(&seg("br7")), None);
    assert_eq!(s.stat(&seg("br7")).unwrap(), None);
}

fn validate_plain_dirs_is_ok(s: &dyn SegmentStore) {
    put(s, &seg("main"), "a.fseg", b"a");
    let dirs = [
        FolderKey::dot(),
        FolderKey::segments_root(),
        seg("main"),
        FolderKey::compaction(),
        FolderKey::devices(),
    ];
    s.validate(&dirs).unwrap();
}

/// `describe` joins the root's path and the key's segments: the store maps a scan entry's
/// path back to its key (`key_at`).
fn describe_names_the_key(s: &dyn SegmentStore) {
    for key in [
        child(&seg("main"), "a.fseg"),
        FolderKey::project_file(),
        FolderKey::dot(),
    ] {
        assert_eq!(s.key_at(&s.describe(&key)), Some(key.clone()), "{key}");
    }
    assert_eq!(
        s.key_at(&s.describe(&FolderKey::root())),
        Some(FolderKey::root())
    );
    let key = child(&seg("main"), "a.fseg");
    assert!(
        s.describe(&key).ends_with("a.fseg"),
        "{}",
        s.describe(&key).display()
    );
}

/// Asked again, a file has the same identity (`None` where a store keeps none); a missing key
/// has none.
fn identity_is_stable_and_none_when_missing(s: &dyn SegmentStore) {
    let key = put(s, &seg("main"), "a.fseg", b"a");
    assert_eq!(s.identity(&key).unwrap(), s.identity(&key).unwrap());
    let dot = put(s, &FolderKey::dot(), "lease.json", b"{}");
    assert_eq!(s.identity(&dot).unwrap(), s.identity(&dot).unwrap());
    assert_eq!(s.identity(&child(&seg("main"), "gone")).unwrap(), None);
}
