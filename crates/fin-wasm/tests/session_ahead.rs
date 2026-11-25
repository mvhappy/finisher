//! The client one additive model step ahead of its server (#720, owner ruling 2026-11-25, option
//! 1): its edits go at its own version with its floor (`minSchemaVersion` in the sent tx), which
//! the older server meets and judges by its strict read. A per-edit refusal (`EDIT_TOO_NEW`)
//! drops that edit only; the copy stays writable. At the server's own version nothing is added:
//! the send form is what it always was.
//!
//! The server one step behind is the real additive step below this build (its snapshot served
//! at `SCHEMA_VERSION - 1`, which meets this build's reader floor).
#![cfg(not(target_arch = "wasm32"))]

mod pending_support;

use fin_core::upgrade::{RECORD_FLOOR_KEY, floor_for};
use fin_core::{CoreError, MIN_READER_SCHEMA, SCHEMA_VERSION};
use fin_wasm::core::pending::Event;
use fin_wasm::core::session::Session;
use pending_support::{GENERATION, Server, commit_form, proposal, server};
use serde_json::{Value, json};

/// The floor this build writes beside its version: below it, as after an additive step.
fn floor() -> u32 {
    floor_for(SCHEMA_VERSION).expect("the last step is additive: the floor is below the version")
}

/// A session on the head as a server at `version` serves it (its own version, #720).
fn at(s: &Server, version: u32) -> Session {
    let mut p = serde_json::to_value(s.head()).unwrap();
    p["schemaVersion"] = json!(version);
    Session::from_snapshot(&p.to_string(), s.rev(), Some(GENERATION)).unwrap()
}

fn marker(s: &Server, placeholder: &str) -> Value {
    json!({ "op": "marker.add", "id": placeholder, "timeline": s.head().timelines[0].id,
            "at": "1", "label": placeholder })
}

fn older() -> u32 {
    let older = SCHEMA_VERSION - 1;
    assert!(
        older >= MIN_READER_SCHEMA,
        "the server one step behind reads this build's edits"
    );
    older
}

#[test]
fn a_send_form_to_an_older_server_carries_the_floor() {
    let s = server();
    let mut sess = at(&s, older());
    assert_eq!(sess.send_floor(SCHEMA_VERSION), Some(floor()));
    assert_eq!(
        sess.send_floor(older()),
        None,
        "only a tx at this build's version"
    );
    sess.propose(&proposal("t1", &[marker(&s, "$m")])).unwrap();
    let before = serde_json::to_value(sess.send_form("t1").unwrap()).unwrap();
    let form = sess.mark_sent("t1").unwrap();
    let sent = serde_json::to_value(&form).unwrap();
    for v in [&before, &sent] {
        assert_eq!(v["tx"]["schemaVersion"], json!(SCHEMA_VERSION), "{v}");
        assert_eq!(v["tx"][RECORD_FLOOR_KEY], json!(floor()), "{v}");
    }
    // Every retry sends the same bytes.
    assert_eq!(
        serde_json::to_value(sess.send_form("t1").unwrap()).unwrap(),
        sent
    );
}

#[test]
fn a_send_form_to_a_server_at_this_version_carries_no_floor() {
    let s = server();
    let mut sess = at(&s, SCHEMA_VERSION);
    assert_eq!(sess.send_floor(SCHEMA_VERSION), None);
    sess.propose(&proposal("t1", &[marker(&s, "$m")])).unwrap();
    let sent = serde_json::to_value(sess.mark_sent("t1").unwrap()).unwrap();
    assert!(sent["tx"].get(RECORD_FLOOR_KEY).is_none(), "{sent}");
}

fn edit_too_new() -> CoreError {
    CoreError::new("EDIT_TOO_NEW", "server update needed for this edit")
        .with_details(
            json!({ "serverSchema": older(), "clientSchema": SCHEMA_VERSION,
                              "op": "style.setSafeArea" }),
        )
        .with_fix(format!(
            "update the server to model schema {SCHEMA_VERSION}"
        ))
}

/// A per-edit refusal drops that edit with the server's error (`dropped`); the copy stays
/// writable, and the next edit is proposed, sent and committed.
#[test]
fn a_per_edit_refusal_drops_that_edit_and_the_copy_stays_writable() {
    let mut s = server();
    let mut sess = at(&s, older());
    sess.propose(&proposal("t1", &[marker(&s, "$a")])).unwrap();
    sess.mark_sent("t1").unwrap();
    sess.reject("t1", edit_too_new()).unwrap();
    let dropped: Vec<_> = sess
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Dropped { tx_id, error, .. } => Some((tx_id, error.code)),
            _ => None,
        })
        .collect();
    assert_eq!(dropped, [("t1".to_owned(), "EDIT_TOO_NEW".to_owned())]);
    assert!(sess.pending().is_empty());
    sess.writable().unwrap();
    sess.propose(&proposal("t2", &[marker(&s, "$b")])).unwrap();
    let form = sess.mark_sent("t2").unwrap();
    assert_eq!(form.floor, Some(floor()));
    let c = commit_form(&mut s, form).unwrap();
    assert_eq!(c.tx.schema_version, SCHEMA_VERSION);
}
