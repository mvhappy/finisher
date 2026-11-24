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
        claims: claims
            .iter()
            .map(|(e, o)| (*e, o.map(str::to_string)))
            .collect(),
    }
}

#[test]
fn the_chain_starts_and_follows_lone_acquisitions() {
    let c = meta_db();
    note_acquired(&c, "me", &previous(&[]), 1, false);
    assert_eq!(chain(&c).as_deref(), Some("1"), "starts");
    note_acquired(&c, "me", &previous(&[]), 2, false);
    assert_eq!(chain(&c).as_deref(), Some("2"), "+1");
    // A leftover claim of our own skipped epoch 3 (owner decision 2026-11-24).
    note_acquired(&c, "me", &previous(&[(3, Some("me"))]), 4, false);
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
        note_acquired(&c, "me", &previous(claims), epoch, wait);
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
    note_acquired(&c, "me", &previous(&[]), 1, false);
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
    note_acquired(&fresh, "me", &previous(&[]), 1, false);
    assert_eq!(chain(&fresh).as_deref(), Some(BROKEN));
    // A first acquisition that waits never starts it either.
    let waited = meta_db();
    note_acquired(&waited, "me", &previous(&[]), 1, true);
    note_acquired(&waited, "me", &previous(&[(1, Some("me"))]), 2, false);
    assert_eq!(chain(&waited).as_deref(), Some(BROKEN));
}

#[test]
fn a_failed_write_fails_this_lease_and_the_next_lone_one_extends_over_it() {
    let c = meta_db();
    note_acquired(&c, "me", &previous(&[]), 1, false);
    c.execute_batch("PRAGMA query_only = 1").unwrap();
    note_acquired(&c, "me", &previous(&[]), 2, false);
    assert_eq!(chain(&c).as_deref(), Some("1"));
    assert!(!sole_writer(&c, "me", Some(2)).unwrap());
    // Epoch 2 was a lone acquisition of ours: its claim lets the next one extend.
    c.execute_batch("PRAGMA query_only = 0").unwrap();
    note_acquired(&c, "me", &previous(&[(2, Some("me"))]), 3, false);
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
    assert_eq!(epoch(&s).as_deref(), Some("2"));
    assert!(!doubts(&mut s).contains(&"otherWriter"));
    s.close().unwrap();
    // Another server takes the released lease: its acquisition replaced our record.
    let data_b = t.path().join("data-b");
    let mut b = Store::open(&data_b, &dir).unwrap();
    assert!(b.lease().is_some(), "{:?}", b.lease_state());
    assert!(doubts(&mut b).contains(&"otherWriter"));
    b.close().unwrap();
    // Its own lone re-acquisition does not start a chain it never had.
    let mut b = Store::open(&data_b, &dir).unwrap();
    assert!(b.lease().is_some());
    assert!(doubts(&mut b).contains(&"otherWriter"));
    b.close().unwrap();
    // We, back after it, see its record replaced: broken, and still after a lone reopen.
    let mut s = Store::open(&data, &dir).unwrap();
    assert!(s.lease().is_some());
    assert!(doubts(&mut s).contains(&"otherWriter"));
    s.close().unwrap();
    let mut s = Store::open(&data, &dir).unwrap();
    assert!(s.lease().is_some());
    assert_eq!(epoch(&s).as_deref(), Some(BROKEN));
    assert!(doubts(&mut s).contains(&"otherWriter"));
}
