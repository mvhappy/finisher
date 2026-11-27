//! The sole-writer chain (#363): `note_acquired`, the proof, and a store's chain across
//! reopens by two servers.

use fin_core::Rational;
use rusqlite::Connection;

use super::*;

fn store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let s = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    (tmp, s)
}

fn doubts(s: &mut Store) -> Vec<&'static str> {
    s.sweep_doubts().unwrap()
}

fn meta_db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);")
        .unwrap();
    c
}

fn chain(c: &Connection) -> Option<String> {
    meta(c, SOLE_WRITER_EPOCH).unwrap()
}

fn previous(claims: &[(u64, Option<&str>)]) -> Previous {
    Previous {
        record: Some("me".into()),
        damaged: false,
        released: false,
        claims: claims
            .iter()
            .map(|(e, o)| (*e, o.map(str::to_string)))
            .collect(),
    }
}

#[test]
fn the_chain_starts_and_follows_lone_acquisitions() {
    let c = meta_db();
    note_acquired(&c, "me", &previous(&[]), 1, false, true);
    assert_eq!(chain(&c).as_deref(), Some("1"), "starts");
    note_acquired(&c, "me", &previous(&[]), 2, false, true);
    assert_eq!(chain(&c).as_deref(), Some("2"), "+1");
    // A leftover claim of our own skipped epoch 3 (owner decision 2026-11-24).
    note_acquired(&c, "me", &previous(&[(3, Some("me"))]), 4, false, true);
    assert_eq!(chain(&c).as_deref(), Some("4"), "over our own claim");
    assert!(sole_writer(&c, "me", Some(4)).unwrap());
    assert!(!sole_writer(&c, "me", Some(5)).unwrap());
    assert!(!sole_writer(&c, "me", None).unwrap());
}

#[test]
fn another_writer_breaks_the_chain_for_good() {
    let broken = |claims: &[(u64, Option<&str>)], epoch: u64, wait: bool| {
        let c = meta_db();
        set_meta(&c, SOLE_WRITER_EPOCH, "2").unwrap();
        note_acquired(&c, "me", &previous(claims), epoch, wait, true);
        assert_eq!(
            chain(&c).as_deref(),
            Some(BROKEN),
            "{claims:?} {epoch} {wait}"
        );
        assert!(!sole_writer(&c, "me", Some(epoch)).unwrap());
        // The next lone acquisition finds this one's own claim below it: still broken.
        note_acquired(
            &c,
            "me",
            &previous(&[(epoch, Some("me"))]),
            epoch + 1,
            false,
            true,
        );
        assert_eq!(chain(&c).as_deref(), Some(BROKEN), "later at {}", epoch + 1);
        assert!(!sole_writer(&c, "me", Some(epoch + 1)).unwrap());
    };
    broken(&[], 3, true); // the ordering rule saw another writer
    broken(&[(3, Some("you"))], 4, false); // a foreign claim in the skipped epochs
    broken(&[(3, None)], 4, false); // a claim whose owner is unreadable
    broken(&[], 4, false); // a skipped epoch no claim accounts for
    broken(&[], 2, false); // not above the stored epoch
}

#[test]
fn a_foreign_segment_writer_breaks_the_proof_and_keeps_the_chain_from_starting() {
    let c = meta_db();
    set_meta(&c, "serverIds", r#"["me","me-old"]"#).unwrap();
    set_meta(&c, "segmentWriters", r#"["me-old"]"#).unwrap();
    note_acquired(&c, "me", &previous(&[]), 1, false, true);
    assert!(
        sole_writer(&c, "me", Some(1)).unwrap(),
        "a renewed id of ours"
    );
    set_meta(&c, "segmentWriters", r#"["me-old","you"]"#).unwrap();
    assert!(!sole_writer(&c, "me", Some(1)).unwrap());
    set_meta(&c, "segmentWriters", "not json").unwrap();
    assert!(!sole_writer(&c, "me", Some(1)).unwrap(), "fails closed");
    let fresh = meta_db();
    set_meta(&fresh, "segmentWriters", r#"["you"]"#).unwrap();
    note_acquired(&fresh, "me", &previous(&[]), 1, false, true);
    assert_eq!(chain(&fresh).as_deref(), Some(BROKEN));
    // A first acquisition that waits never starts it either.
    let waited = meta_db();
    note_acquired(&waited, "me", &previous(&[]), 1, true, true);
    note_acquired(&waited, "me", &previous(&[(1, Some("me"))]), 2, false, true);
    assert_eq!(chain(&waited).as_deref(), Some(BROKEN));
}

#[test]
fn a_failed_write_fails_this_lease_and_the_next_lone_one_extends_over_it() {
    let c = meta_db();
    note_acquired(&c, "me", &previous(&[]), 1, false, true);
    c.execute_batch("PRAGMA query_only = 1").unwrap();
    note_acquired(&c, "me", &previous(&[]), 2, false, true);
    assert_eq!(chain(&c).as_deref(), Some("1"));
    assert!(!sole_writer(&c, "me", Some(2)).unwrap());
    // Epoch 2 was a lone acquisition of ours: its claim lets the next one extend.
    c.execute_batch("PRAGMA query_only = 0").unwrap();
    note_acquired(&c, "me", &previous(&[(2, Some("me"))]), 3, false, true);
    assert_eq!(chain(&c).as_deref(), Some("3"));
}

#[test]
fn a_store_extends_its_chain_across_reopens_and_another_server_breaks_it() {
    let (t, s) = store();
    let epoch = |s: &Store| meta(&s.conn, SOLE_WRITER_EPOCH).unwrap();
    assert_eq!(epoch(&s).as_deref(), Some("1"));
    let (data, dir) = (t.path().join("data"), t.path().join("p"));
    s.close().unwrap();
    let mut s = Store::open(&data, &dir).unwrap();
    assert!(s.acquire_for_test(crate::MAIN));
    assert_eq!(epoch(&s).as_deref(), Some("2"));
    assert!(!doubts(&mut s).contains(&"otherWriter"));
    s.close().unwrap();
    // Another server takes the released lease: its acquisition replaced our record.
    let data_b = t.path().join("data-b");
    let mut b = Store::open(&data_b, &dir).unwrap();
    assert!(b.acquire_for_test(crate::MAIN), "{:?}", b.lease_state());
    assert!(doubts(&mut b).contains(&"otherWriter"));
    b.close().unwrap();
    // Its own lone re-acquisition does not start a chain it never had.
    let mut b = Store::open(&data_b, &dir).unwrap();
    assert!(b.acquire_for_test(crate::MAIN));
    assert!(doubts(&mut b).contains(&"otherWriter"));
    b.close().unwrap();
    // We, back after it, see its record replaced: broken, and still after a lone reopen.
    let mut s = Store::open(&data, &dir).unwrap();
    assert!(s.acquire_for_test(crate::MAIN));
    assert!(doubts(&mut s).contains(&"otherWriter"));
    s.close().unwrap();
    let mut s = Store::open(&data, &dir).unwrap();
    assert!(s.acquire_for_test(crate::MAIN));
    assert_eq!(epoch(&s).as_deref(), Some(BROKEN));
    assert!(doubts(&mut s).contains(&"otherWriter"));
}

#[test]
fn without_the_key_only_a_chain_that_may_start_starts() {
    let c = meta_db();
    note_acquired(&c, "me", &previous(&[]), 1, false, false);
    assert_eq!(chain(&c), None, "unstarted");
    assert!(!sole_writer(&c, "me", Some(1)).unwrap());
    note_acquired(&c, "me", &previous(&[(1, Some("me"))]), 2, false, false);
    assert_eq!(chain(&c), None, "still unstarted");
    // A chain under way (a database this server created: `0`) extends wherever it is.
    set_meta(&c, SOLE_WRITER_EPOCH, "0").unwrap();
    note_acquired(&c, "me", &previous(&[]), 1, false, false);
    assert_eq!(chain(&c).as_deref(), Some("1"));
}

/// A store of a project this server created, closed, its database stripped of the chain (a
/// database from before it), then reopened with `storage` as the override: the chain after
/// the reopen, and whether the proof fails.
fn reopened_without_the_key(storage: Option<&str>) -> (Option<String>, bool) {
    let (t, s) = store();
    let db = s.db_path.clone();
    let (data, dir) = (t.path().join("data"), t.path().join("p"));
    s.close().unwrap();
    let c = Connection::open(&db).unwrap();
    c.execute("DELETE FROM meta WHERE key = ?1", [SOLE_WRITER_EPOCH])
        .unwrap();
    drop(c);
    if let Some(kind) = storage {
        let file = dir.join("finisher.project.json");
        let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        v["storageOverride"] = kind.into();
        std::fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
    }
    let mut s = Store::open(&data, &dir).unwrap();
    assert!(
        s.acquire_for_test(crate::MAIN),
        "{storage:?} {:?}",
        s.lease_state()
    );
    let other = doubts(&mut s).contains(&"otherWriter");
    (meta(&s.conn, SOLE_WRITER_EPOCH).unwrap(), other)
}

#[test]
fn a_database_without_the_key_starts_the_chain_only_on_local_storage() {
    assert_eq!(reopened_without_the_key(None), (Some("2".into()), false));
    for kind in ["sync:dropbox", "sync:unknown", "network"] {
        assert_eq!(reopened_without_the_key(Some(kind)), (None, true), "{kind}");
    }
}

#[test]
fn a_created_database_starts_its_chain_on_any_storage() {
    use crate::storage_kind::StorageKind;
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let sync = StorageKind::Sync(crate::conflict_names::Provider::Dropbox);
    let folder = crate::folder::LocalFolder::new(dir.clone(), sync);
    let mut opts = crate::OpenOptions::default();
    opts.backends.folder = Some(std::sync::Arc::new(folder));
    let mut s =
        Store::create_with(&data, &dir, "Demo", Rational::from_int(30), None, opts).unwrap();
    assert_eq!(s.storage_kind(), sync);
    assert!(s.acquire_for_test(crate::MAIN));
    assert_eq!(chain(&s.conn).as_deref(), Some("1"));
    assert!(!doubts(&mut s).contains(&"otherWriter"));
}

#[test]
fn a_failed_broken_write_still_refuses_for_the_rest_of_the_process() {
    let (_t, mut s) = store();
    let me = s.server_id.clone();
    assert!(!doubts(&mut s).contains(&"otherWriter"));
    s.conn.execute_batch("PRAGMA query_only = 1").unwrap();
    s.note_acquired(&previous(&[]), 2, true);
    s.conn.execute_batch("PRAGMA query_only = 0").unwrap();
    assert_eq!(chain(&s.conn).as_deref(), Some("1"), "the write failed");
    assert!(doubts(&mut s).contains(&"otherWriter"), "refused in memory");
    // A later lone acquisition over our own claim does not extend it: it writes `broken`.
    s.note_acquired(&previous(&[(2, Some(me.as_str()))]), 3, false);
    assert_eq!(chain(&s.conn).as_deref(), Some(BROKEN));
}

#[test]
fn a_failed_broken_write_still_refuses_after_a_reopen_in_this_process() {
    let (t, mut s) = store();
    let (data, dir) = (t.path().join("data"), t.path().join("p"));
    s.conn.execute_batch("PRAGMA query_only = 1").unwrap();
    s.note_acquired(&previous(&[]), 2, true);
    s.conn.execute_batch("PRAGMA query_only = 0").unwrap();
    assert_eq!(chain(&s.conn).as_deref(), Some("1"), "the write failed");
    s.close().unwrap();
    // The reopen's lone acquisition would extend over the stored epoch.
    let mut s = Store::open(&data, &dir).unwrap();
    assert!(s.acquire_for_test(crate::MAIN), "{:?}", s.lease_state());
    assert!(
        doubts(&mut s).contains(&"otherWriter"),
        "{:?}",
        doubts(&mut s)
    );
    assert_eq!(chain(&s.conn).as_deref(), Some(BROKEN));
}

/// A store over `dir` whose folder reports `kind` (detected).
fn opts_detecting(
    dir: &std::path::Path,
    kind: crate::storage_kind::StorageKind,
) -> crate::OpenOptions {
    let folder = crate::folder::LocalFolder::new(dir.to_path_buf(), kind);
    let mut opts = crate::OpenOptions::default();
    opts.backends.folder = Some(std::sync::Arc::new(folder));
    opts
}

const DROPBOX: crate::storage_kind::StorageKind =
    crate::storage_kind::StorageKind::Sync(crate::conflict_names::Provider::Dropbox);

fn set_override(dir: &std::path::Path, kind: &str) {
    let file = dir.join("finisher.project.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    v["storageOverride"] = kind.into();
    std::fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
}

#[test]
fn a_created_project_on_a_sync_folder_never_sweeps() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let opts = opts_detecting(&dir, DROPBOX);
    let mut s =
        Store::create_with(&data, &dir, "Demo", Rational::from_int(30), None, opts).unwrap();
    assert!(s.acquire_for_test(crate::MAIN));
    assert!(
        doubts(&mut s).contains(&"storageNotLocal"),
        "{:?}",
        doubts(&mut s)
    );
    s.close().unwrap();
    let mut s = Store::open_with(&data, &dir, opts_detecting(&dir, DROPBOX)).unwrap();
    assert!(s.acquire_for_test(crate::MAIN));
    assert!(doubts(&mut s).contains(&"storageNotLocal"));
}

#[test]
fn a_chain_started_locally_never_sweeps_once_the_folder_shows_as_sync() {
    let (t, mut s) = store();
    let (data, dir) = (t.path().join("data"), t.path().join("p"));
    assert_eq!(doubts(&mut s), Vec::<&str>::new());
    s.close().unwrap();
    let mut s = Store::open_with(&data, &dir, opts_detecting(&dir, DROPBOX)).unwrap();
    assert!(s.acquire_for_test(crate::MAIN), "{:?}", s.lease_state());
    assert!(
        doubts(&mut s).contains(&"storageNotLocal"),
        "{:?}",
        doubts(&mut s)
    );
}

#[test]
fn a_sync_folder_with_a_local_override_never_starts_or_sweeps() {
    let (t, s) = store();
    let (data, dir) = (t.path().join("data"), t.path().join("p"));
    let db = s.db_path.clone();
    s.close().unwrap();
    let c = Connection::open(&db).unwrap();
    c.execute("DELETE FROM meta WHERE key = ?1", [SOLE_WRITER_EPOCH])
        .unwrap();
    drop(c);
    set_override(&dir, "local");
    let mut s = Store::open_with(&data, &dir, opts_detecting(&dir, DROPBOX)).unwrap();
    assert!(s.acquire_for_test(crate::MAIN), "{:?}", s.lease_state());
    assert!(s.storage_warning().is_some(), "the override weakens sync");
    assert_eq!(chain(&s.conn), None, "unstarted");
    let d = doubts(&mut s);
    assert!(
        d.contains(&"storageNotLocal") && d.contains(&"otherWriter"),
        "{d:?}"
    );
}

/// The chain a create into `dir` (prepared by `prepare`) on a sync folder leaves.
fn created_chain(prepare: impl Fn(&std::path::Path)) -> Option<String> {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    prepare(&dir);
    let opts = opts_detecting(&dir, DROPBOX);
    let s = Store::create_with(&data, &dir, "Demo", Rational::from_int(30), None, opts).unwrap();
    assert!(s.lease().is_some());
    chain(&s.conn)
}

#[test]
fn only_a_fresh_folder_starts_the_chain_at_create() {
    assert_eq!(
        created_chain(|_| {}).as_deref(),
        Some("1"),
        "made by the create"
    );
    let empty = |d: &std::path::Path| std::fs::create_dir_all(d).unwrap();
    assert_eq!(
        created_chain(empty).as_deref(),
        Some("1"),
        "an empty folder"
    );
    let with = |sub: &'static str| {
        move |d: &std::path::Path| std::fs::create_dir_all(d.join(sub)).unwrap()
    };
    assert_eq!(created_chain(with("assets")), None, "assets/ already there");
    assert_eq!(
        created_chain(with(".finisher")),
        None,
        ".finisher/ already there"
    );
}

#[test]
fn a_local_override_over_a_network_share_never_sweeps() {
    let (t, s) = store();
    let (data, dir) = (t.path().join("data"), t.path().join("p"));
    s.close().unwrap();
    set_override(&dir, "local");
    let network = crate::storage_kind::StorageKind::Network;
    let mut s = Store::open_with(&data, &dir, opts_detecting(&dir, network)).unwrap();
    assert!(s.acquire_for_test(crate::MAIN), "{:?}", s.lease_state());
    let d = doubts(&mut s);
    assert!(d.contains(&"storageNotLocal"), "{d:?}");
}

#[test]
fn a_recorded_sync_kind_never_sweeps_on_a_folder_detected_local() {
    let (t, s) = store();
    let (data, dir) = (t.path().join("data"), t.path().join("p"));
    s.close().unwrap();
    let file = dir.join("finisher.project.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    v["storage"] = "sync:dropbox".into();
    std::fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
    let local = crate::storage_kind::StorageKind::Local;
    let mut s = Store::open_with(&data, &dir, opts_detecting(&dir, local)).unwrap();
    assert!(s.acquire_for_test(crate::MAIN), "{:?}", s.lease_state());
    let d = doubts(&mut s);
    assert!(d.contains(&"storageNotLocal"), "{d:?}");
}
