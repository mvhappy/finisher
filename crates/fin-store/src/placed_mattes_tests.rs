//! The record of mattes this server placed (#363, owner decision 2026-11-26).

use fin_core::{AssetLocation, Rational, SCHEMA_VERSION, Tx, VideoInfo};

use super::*;
use crate::MAIN;

const D: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const E: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let s = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    (tmp, s)
}

fn set(digests: &[&str]) -> BTreeSet<String> {
    digests.iter().map(|d| (*d).to_string()).collect()
}

fn add_matte(s: &mut Store, tx_id: &str, digest: &str) {
    let op = fin_core::AssetAdd::media(
        "$m",
        AssetLocation::project(format!("assets/matte-{digest}.mp4")),
        Rational::from_int(10),
        Some(VideoInfo {
            width: 64,
            height: 64,
            rate: Rational::from_int(30),
            display: None,
            rotation: None,
            pixel_aspect: None,
        }),
        None,
        format!("blake3:{}", "a".repeat(64)),
    );
    s.commit(Tx {
        tx_id: tx_id.into(),
        author: "ann".into(),
        branch: MAIN.into(),
        base_rev: s.head(MAIN),
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![op.into()],
    })
    .unwrap();
}

#[test]
fn a_noted_digest_is_recorded_once_and_survives_a_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let s = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    assert!(s.placed_mattes().unwrap().is_empty());
    s.note_placed_matte(E).unwrap();
    s.note_placed_matte(D).unwrap();
    s.note_placed_matte(D).unwrap();
    assert_eq!(s.placed_mattes().unwrap(), set(&[D, E]));
    let raw: serde_json::Value =
        serde_json::from_str(&meta(&s.conn, PLACED_MATTES).unwrap().unwrap()).unwrap();
    assert_eq!(
        raw,
        serde_json::json!({ "server": s.server_id(), "digests": [D, E] })
    );
    s.close().unwrap();
    let s = Store::open(&data, &dir).unwrap();
    assert_eq!(s.placed_mattes().unwrap(), set(&[D, E]));
}

#[test]
fn only_a_digest_is_recorded() {
    let (_t, s) = store();
    for bad in [
        "",
        &D[1..],
        &D.to_uppercase(),
        &format!("{D}0"),
        &format!("../{}", &D[3..]),
    ] {
        let e = s.note_placed_matte(bad).unwrap_err();
        assert_eq!(e.code(), "INVALID_REQUEST", "{bad}");
    }
    assert!(s.placed_mattes().unwrap().is_empty());
}

#[test]
fn forgotten_digests_leave_the_record() {
    let (_t, s) = store();
    s.note_placed_matte(D).unwrap();
    s.note_placed_matte(E).unwrap();
    s.forget_placed_mattes(&set(&[D])).unwrap();
    assert_eq!(s.placed_mattes().unwrap(), set(&[E]));
    s.forget_placed_mattes(&set(&[E, D])).unwrap();
    assert!(s.placed_mattes().unwrap().is_empty());
}

#[test]
fn a_value_that_does_not_parse_is_no_entry() {
    let (_t, s) = store();
    for raw in ["{", r#"["nothex"]"#, "[1]"] {
        set_meta(&s.conn, PLACED_MATTES, raw).unwrap();
        assert!(s.placed_mattes().unwrap().is_empty(), "{raw}");
    }
    s.note_placed_matte(D).unwrap();
    assert_eq!(s.placed_mattes().unwrap(), set(&[D]));
}

#[test]
fn a_commit_naming_a_recorded_digest_forgets_it_and_no_other() {
    let (_t, mut s) = store();
    s.note_placed_matte(D).unwrap();
    s.note_placed_matte(E).unwrap();
    add_matte(&mut s, "m1", D);
    assert_eq!(s.placed_mattes().unwrap(), set(&[E]));
    // A commit naming nothing recorded leaves the record as it is.
    add_matte(&mut s, "m2", &"b".repeat(64));
    assert_eq!(s.placed_mattes().unwrap(), set(&[E]));
    // The same digest committed again, recorded again meanwhile: forgotten again.
    s.note_placed_matte(D).unwrap();
    add_matte(&mut s, "m3", D);
    assert_eq!(s.placed_mattes().unwrap(), set(&[E]));
}

#[test]
fn a_commit_that_fails_forgets_nothing() {
    let (_t, mut s) = store();
    s.note_placed_matte(D).unwrap();
    // A base ahead of the head: refused, no record written.
    let op = fin_core::AssetAdd::media(
        "$m",
        AssetLocation::project(format!("assets/matte-{D}.mp4")),
        Rational::from_int(10),
        None,
        None,
        format!("blake3:{}", "a".repeat(64)),
    );
    let r = s.commit(Tx {
        tx_id: "m9".into(),
        author: "ann".into(),
        branch: MAIN.into(),
        base_rev: 99,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![op.into()],
    });
    assert!(r.is_err());
    assert_eq!(s.placed_mattes().unwrap(), set(&[D]));
}

#[test]
fn a_record_written_under_another_server_id_is_no_entry() {
    let (_t, s) = store();
    // Another server's database copied in: its record names that server.
    let other = serde_json::json!({ "server": "srv-other", "digests": [D] }).to_string();
    set_meta(&s.conn, PLACED_MATTES, &other).unwrap();
    assert!(s.placed_mattes().unwrap().is_empty());
    // A new entry starts this server's own record; the other's entries are gone.
    s.note_placed_matte(E).unwrap();
    assert_eq!(s.placed_mattes().unwrap(), set(&[E]));
    // A commit naming the other's digest changes nothing of ours.
    let mut s = s;
    s.note_placed_matte(D).unwrap();
    add_matte(&mut s, "m1", D);
    assert_eq!(s.placed_mattes().unwrap(), set(&[E]));
}

#[test]
fn forgetting_past_server_ids_clears_the_record() {
    let (_t, s) = store();
    s.note_placed_matte(D).unwrap();
    let id = s.server_id().to_owned();
    crate::history::forget_past_server_ids(&s.conn, &id).unwrap();
    assert_eq!(meta(&s.conn, PLACED_MATTES).unwrap(), None);
    assert!(s.placed_mattes().unwrap().is_empty());
}

#[test]
fn a_database_copied_to_another_server_holds_none_of_its_entries() {
    let (_t, mut s) = store();
    s.note_placed_matte(D).unwrap();
    // The same database under another server's id (copied into its server data).
    s.server_id = "srv-b".into();
    assert!(s.placed_mattes().unwrap().is_empty());
    s.forget_placed_mattes(&set(&[E])).unwrap();
    assert!(s.placed_mattes().unwrap().is_empty());
}
