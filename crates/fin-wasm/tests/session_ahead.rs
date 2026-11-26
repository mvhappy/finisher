//! The client one additive model step ahead of its server (#720, owner ruling 2026-11-25, option
//! 1): its edits go at its own version with its floor (`minSchemaVersion` in the sent tx), which
//! the older server meets and judges by its strict read. A per-edit refusal (`EDIT_TOO_NEW`)
//! drops that edit only; the copy stays writable. At the server's own version nothing is added:
//! the send form is what it always was.
//!
//! The server one step behind serves its snapshot at `SCHEMA_VERSION - 1`. After an additive
//! last step it meets this build's reader floor; after a breaking one (schema 11, #724) there is
//! no floor ([`floor`] is `None`) and the send form is the plain one: these checks hold for
//! either kind of last step.
#![cfg(not(target_arch = "wasm32"))]

mod pending_support;

use fin_core::upgrade::{RECORD_FLOOR_KEY, floor_for};
use fin_core::{CommittedTx, CoreError, MIN_READER_SCHEMA, SCHEMA_VERSION};
use fin_wasm::core::pending::Event;
use fin_wasm::core::session::Session;
use pending_support::{GENERATION, Server, commit_form, op, proposal, server, trim};
use serde_json::{Value, json};

/// The floor this build writes beside its version: below it after an additive last step,
/// `None` after a breaking one.
fn floor() -> Option<u32> {
    floor_for(SCHEMA_VERSION)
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

/// After a breaking last step (schema 11, #724) a copy at the server one step behind can follow
/// but not edit: the checks above that need a server reading this build's edits return early,
/// and this one holds instead.
#[test]
fn after_a_breaking_step_a_copy_behind_follows_but_does_not_edit() {
    if floor().is_some() {
        return;
    }
    let s = server();
    let mut sess = at(&s, older());
    assert_eq!(sess.send_floor(SCHEMA_VERSION), None);
    let e = sess
        .propose(&proposal("t1", &[marker(&s, "$m")]))
        .unwrap_err();
    assert_server_too_old(&e);
    assert!(sess.pending().is_empty());
}

/// The server one step behind; it reads this build's edits exactly when the last step is
/// additive (the floor is its version or below).
fn older() -> u32 {
    let older = SCHEMA_VERSION - 1;
    assert_eq!(
        older >= MIN_READER_SCHEMA,
        floor().is_some_and(|f| f <= older)
    );
    older
}

#[test]
fn a_send_form_to_an_older_server_carries_the_floor() {
    if floor().is_none() {
        return;
    }
    let s = server();
    let mut sess = at(&s, older());
    assert_eq!(sess.send_floor(SCHEMA_VERSION), floor());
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

/// The form as a client before #720 serialized it (a derived `SendForm {tx, generation?,
/// seenGeneration?}`): the tx's own bytes, keys in its field order.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PreFloorForm<'a, G: serde::Serialize> {
    tx: &'a fin_core::Tx,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation: Option<&'a G>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seen_generation: Option<&'a G>,
}

/// Review finding 2: a server at this build's version gets the pre-#720 form byte for byte (not
/// only JSON-equal: no re-sorted keys); a server behind gets the same bytes with the floor after
/// the tx's own fields.
#[test]
fn the_send_form_is_the_pre_floor_bytes_plus_the_floor() {
    if floor().is_none() {
        return;
    }
    let s = server();
    for (version, floor) in [(SCHEMA_VERSION, None), (older(), floor())] {
        let mut sess = at(&s, version);
        sess.propose(&proposal("t1", &[marker(&s, "$m")])).unwrap();
        let form = sess.mark_sent("t1").unwrap();
        let pre = serde_json::to_string(&PreFloorForm {
            tx: &form.tx,
            generation: form.generation.as_ref(),
            seen_generation: form.seen_generation.as_ref(),
        })
        .unwrap();
        let want = match floor {
            None => pre,
            Some(f) => {
                let tx = serde_json::to_string(&form.tx).unwrap();
                let with = format!("{},\"{RECORD_FLOOR_KEY}\":{f}}}", &tx[..tx.len() - 1]);
                pre.replacen(&tx, &with, 1)
            }
        };
        assert_eq!(serde_json::to_string(&form).unwrap(), want, "{version}");
    }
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
    if floor().is_none() {
        return;
    }
    let mut s = server();
    let mut sess = at(&s, older());
    sess.propose(&proposal("t1", &[marker(&s, "$a")])).unwrap();
    sess.mark_sent("t1").unwrap();
    sess.reject("t1", edit_too_new()).unwrap();
    assert_eq!(sess.server_refused(&edit_too_new(), SCHEMA_VERSION), None);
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
    assert_eq!(form.floor, floor());
    let c = commit_form(&mut s, form).unwrap();
    assert_eq!(c.tx.schema_version, SCHEMA_VERSION);
}

/// The `SCHEMA_VERSION` a server built before #720's write path answers a tx at this build's
/// version with: `expected` is its own.
fn older_schema_refusal() -> CoreError {
    CoreError::new("SCHEMA_VERSION", "ops of a newer model cannot be read")
        .with_details(json!({ "expected": older(), "actual": SCHEMA_VERSION }))
}

fn assert_server_too_old(e: &CoreError) {
    assert_eq!(e.code, "SERVER_TOO_OLD", "{e:?}");
    assert_eq!(
        e.details,
        json!({ "serverSchema": older(), "clientSchema": SCHEMA_VERSION })
    );
}

/// A final refusal of a sent tx (the older server cannot read this build's edits at all) makes
/// the copy read-only in its own core: the queued tx behind it is neither sent nor frozen, and
/// nothing new is proposed, each refused `SERVER_TOO_OLD`.
#[test]
fn a_final_refusal_of_a_sent_tx_refuses_every_later_write() {
    if floor().is_none() {
        return;
    }
    let s = server();
    let mut sess = at(&s, older());
    sess.propose(&proposal("t1", &[marker(&s, "$a")])).unwrap();
    sess.propose(&proposal("t2", &[marker(&s, "$b")])).unwrap();
    sess.mark_sent("t1").unwrap();
    sess.reject("t1", older_schema_refusal()).unwrap();
    assert_server_too_old(&sess.writable().unwrap_err());
    assert_server_too_old(&sess.mark_sent("t2").unwrap_err());
    assert_server_too_old(&sess.send_form("t2").unwrap_err());
    assert_server_too_old(
        &sess
            .propose(&proposal("t3", &[marker(&s, "$c")]))
            .unwrap_err(),
    );
    let left: Vec<_> = sess.pending().into_iter().map(|r| r.tx_id).collect();
    assert_eq!(left, ["t2"], "t2 stays queued, unsent; t3 was not queued");
}

/// `server_refused` (what `commitGuarded` calls): a final refusal returns `SERVER_TOO_OLD` and
/// the copy refuses later writes with it; a per-edit or unrelated refusal changes nothing.
#[test]
fn server_refused_is_final_only_for_a_server_that_reads_no_edit() {
    if floor().is_none() {
        return;
    }
    let s = server();
    let not_final = [
        edit_too_new(),
        CoreError::new("SCHEMA_VERSION", "m")
            .with_details(json!({ "expected": SCHEMA_VERSION, "actual": SCHEMA_VERSION })),
        CoreError::new("CONFLICT", "m").with_details(json!({})),
    ];
    let mut sess = at(&s, older());
    for e in &not_final {
        assert_eq!(sess.server_refused(e, SCHEMA_VERSION), None, "{e:?}");
        sess.writable().unwrap();
    }
    sess.propose(&proposal("t1", &[marker(&s, "$a")])).unwrap();
    sess.mark_sent("t1").unwrap();
    let e = sess
        .server_refused(&older_schema_refusal(), SCHEMA_VERSION)
        .expect("final");
    assert_server_too_old(&e);
    assert_server_too_old(&sess.writable().unwrap_err());
    assert_server_too_old(
        &sess
            .propose(&proposal("t2", &[marker(&s, "$b")]))
            .unwrap_err(),
    );
    // The client-side SERVER_TOO_OLD, passed back, is final the same way.
    let mut again = at(&s, older());
    let e = again.server_refused(&e, SCHEMA_VERSION).expect("final");
    assert_server_too_old(&e);
    assert_server_too_old(&again.writable().unwrap_err());
}

/// The head as a server at `version` serves it, at the store's own generation, stamped `test`
/// (the proposals' author): it sends `seenRev` and judges (arch D41).
fn stamped_at(s: &Server, version: u32) -> Session {
    let mut p = serde_json::to_value(s.head()).unwrap();
    p["schemaVersion"] = json!(version);
    let g = s.store.generation_token("main");
    let g = json!({ "incarnation": g.incarnation, "n": g.n }).to_string();
    let mut sess = Session::from_snapshot(&p.to_string(), s.rev(), Some(&g)).unwrap();
    sess.set_author(Some("test")).unwrap();
    sess
}

/// An older server's foreign record arriving while txs are queued (#720): upcast, it feeds the
/// seen-rev judgment and the rebase exactly as the same record at this build's version does for
/// a twin session; the queue then sends (with the floor), resolves on the older server's own
/// records, and ends at the server's head with nothing untracked.
#[test]
fn an_older_foreign_record_while_queued_is_judged_and_rebased_as_at_this_version() {
    if floor().is_none() {
        return;
    }
    let mut s = server();
    let mut sess = stamped_at(&s, older());
    let mut twin = stamped_at(&s, SCHEMA_VERSION);
    let (c1, c2) = (s.id("c1"), s.id("c2"));
    for x in [&mut sess, &mut twin] {
        x.propose(&proposal("t1", &[op(trim(&c1, -1))])).unwrap();
        x.propose(&proposal("t2", &[marker(&s, "$m")])).unwrap();
        x.take_events();
    }
    let item = |c: &CommittedTx, version: u32| {
        let mut v = serde_json::to_value(c).unwrap();
        v["tx"]["schemaVersion"] = json!(version);
        v.to_string()
    };
    let other = s.foreign("o1", vec![trim(&c1, -1), trim(&c2, -1)]);
    assert_eq!(sess.apply(&item(&other, older())).unwrap(), s.rev());
    assert_eq!(twin.apply(&item(&other, SCHEMA_VERSION)).unwrap(), s.rev());
    let events = sess.take_events();
    assert!(!events.is_empty(), "the queue was judged and rebased");
    assert_eq!(events, twin.take_events());
    assert_eq!(sess.pending(), twin.pending());
    while let Some(head) = sess.pending().first().map(|r| r.tx_id.clone()) {
        let form = sess.mark_sent(&head).unwrap();
        let other = twin.mark_sent(&head).unwrap();
        assert_eq!(form.tx, other.tx, "the same tx, seenRev included");
        assert_eq!((form.floor, other.floor), (floor(), None));
        match commit_form(&mut s, form) {
            Ok(c) => {
                sess.apply(&item(&c, older())).unwrap();
                twin.apply(&item(&c, SCHEMA_VERSION)).unwrap();
            }
            Err(e) => {
                sess.reject(&head, e.clone()).unwrap();
                twin.reject(&head, e).unwrap();
            }
        }
        assert_eq!(sess.take_events(), twin.take_events());
    }
    assert!(twin.pending().is_empty());
    assert_eq!(sess.project(), &s.head());
    assert_eq!(twin.project(), &s.head());
    assert!(sess.pending_untracked().is_empty());
    sess.writable().unwrap();
}
