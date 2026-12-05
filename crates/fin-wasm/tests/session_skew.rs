//! The client's copy of a branch one model step behind its server (#317, arch D39, D49): the
//! session reads what it can of a newer snapshot or record whose floor it meets, keeps
//! following, and is read-only (`Session::writable`) once it left anything out. A value whose
//! floor is above it is `NEWER_FORMAT` `class: "breaking"`, never damage.
//!
//! Synthetic future values, as fin-core's own tolerant tests make them: `schemaVersion` one past
//! this build's, the floor (`minSchemaVersion` on an item, `minModelSchemaVersion` on a
//! snapshot) this build's.
#![cfg(not(target_arch = "wasm32"))]

mod pending_support;

use fin_core::upgrade::{RECORD_FLOOR_KEY, SNAPSHOT_FLOOR_KEY};
use fin_core::{CoreError, MarkerAdd, Op, SCHEMA_VERSION};
use fin_wasm::core::session::Session;
use pending_support::{GENERATION, Server, proposal, secs, server};
use serde_json::{Value, json};

const NEXT: u32 = SCHEMA_VERSION + 1;

fn timeline(s: &Server) -> String {
    s.head().timelines[0].id.clone()
}

fn marker(s: &Server, placeholder: &str, at: i64) -> Op {
    MarkerAdd {
        id: placeholder.into(),
        timeline: timeline(s),
        at: secs(at),
        duration: None,
        label: format!("m{at}"),
        color: None,
    }
    .into()
}

/// The head's snapshot as `snapshot.get` would carry it at the next version: `floor`, when
/// given, is stamped beside it.
fn next_snapshot(s: &Server, floor: Option<u32>) -> Value {
    let mut p = serde_json::to_value(s.head()).unwrap();
    p["schemaVersion"] = json!(NEXT);
    if let Some(f) = floor {
        p[SNAPSHOT_FLOOR_KEY] = json!(f);
    }
    p
}

fn open(s: &Server, project: &Value) -> Result<Session, CoreError> {
    Session::from_snapshot(&project.to_string(), s.rev(), Some(GENERATION))
}

/// The server commits `ops`; its item as a newer writer would serve it (#637): `tx.schemaVersion`
/// the next version, the floor in the served `CommittedTx` field (`None`: absent, so the
/// version), and `extra` ops (unknown to this build) appended to the intent.
fn next_item(
    s: &mut Server,
    tx_id: &str,
    ops: Vec<Op>,
    floor: Option<u32>,
    extra: &[Value],
) -> String {
    let mut c = s.foreign(tx_id, ops);
    c.min_schema_version = floor;
    let mut v = serde_json::to_value(&c).unwrap();
    v["tx"]["schemaVersion"] = json!(NEXT);
    for op in extra {
        v["tx"]["ops"].as_array_mut().unwrap().push(op.clone());
    }
    v.to_string()
}

fn probe() -> Value {
    json!({"op": "skew.probe", "value": "seen"})
}

fn assert_newer(e: &CoreError, class: &str) {
    assert_eq!(e.code, "NEWER_FORMAT", "{e:?}");
    let d = &e.details;
    assert_eq!(d["class"], class, "{e:?}");
    assert_eq!(d["schemaVersion"], NEXT, "{e:?}");
    assert_eq!(d["supported"], SCHEMA_VERSION, "{e:?}");
}

#[test]
fn breaking_snapshot_is_newer_format_naming_both() {
    let s = server();
    let e = open(&s, &next_snapshot(&s, None)).unwrap_err();
    assert_newer(&e, "breaking");
}

#[test]
fn additive_snapshot_with_nothing_unknown_is_writable() {
    let s = server();
    let sess = open(&s, &next_snapshot(&s, Some(SCHEMA_VERSION))).unwrap();
    assert_eq!(sess.rev(), s.rev());
    sess.writable().unwrap();
}

#[test]
fn additive_snapshot_with_an_unknown_member_is_read_only() {
    let s = server();
    let mut p = next_snapshot(&s, Some(SCHEMA_VERSION));
    p["skewProbe"] = json!("new in the next model");
    let sess = open(&s, &p).unwrap();
    let e = sess.writable().unwrap_err();
    assert_newer(&e, "additive");
    assert_eq!(e.details["sinceRev"], s.rev());
}

#[test]
fn additive_record_of_known_ops_applies_in_full_and_stays_writable() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let op = marker(&s, "$m", 1);
    let item = next_item(&mut s, "n1", vec![op], Some(SCHEMA_VERSION), &[]);
    assert_eq!(sess.apply(&item).unwrap(), s.rev());
    assert_eq!(sess.project(), &s.head());
    sess.writable().unwrap();
}

#[test]
fn additive_record_with_an_unknown_op_applies_the_rest_and_is_read_only() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let op = marker(&s, "$m", 1);
    let item = next_item(&mut s, "n1", vec![op], Some(SCHEMA_VERSION), &[probe()]);
    let at = s.rev();
    assert_eq!(sess.apply(&item).unwrap(), at);
    // The known op applied: the server's state (which never saw the probe) is the session's.
    assert_eq!(sess.project(), &s.head());
    let e = sess.writable().unwrap_err();
    assert_newer(&e, "additive");
    assert_eq!(e.details["sinceRev"], at);
    // Proposing is refused the same way, and queues nothing.
    let refused = sess
        .propose(&proposal(
            "p1",
            &[serde_json::to_value(marker(&s, "$q", 2)).unwrap()],
        ))
        .unwrap_err();
    assert_eq!(refused.code, "NEWER_FORMAT");
    assert!(sess.pending().is_empty());
    // It keeps following: a later record (at this build's version) applies, still read-only.
    let op = marker(&s, "$n", 3);
    let later = s.foreign("n2", vec![op]);
    assert_eq!(
        sess.apply(&serde_json::to_string(&later).unwrap()).unwrap(),
        s.rev()
    );
    assert_eq!(sess.project(), &s.head());
    assert_eq!(sess.writable().unwrap_err().details["sinceRev"], at);
}

#[test]
fn additive_record_with_an_unknown_member_is_read_only() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let op = marker(&s, "$m", 1);
    let c = s.foreign("n1", vec![op]);
    let mut v = serde_json::to_value(&c).unwrap();
    v["tx"]["schemaVersion"] = json!(NEXT);
    v[RECORD_FLOOR_KEY] = json!(SCHEMA_VERSION);
    v["tx"]["ops"][0]["skewProbe"] = json!(true);
    sess.apply(&v.to_string()).unwrap();
    assert_eq!(sess.project(), &s.head());
    assert_newer(&sess.writable().unwrap_err(), "additive");
}

/// A newer record's diff names a change of a kind this build does not know, beside one it does
/// (a client at 14 meets the `project` entry a schema-15 record carries): the record applies as
/// any other, and the kind alone does not make the copy partial. A diff is derived data: the
/// entry is left out ([`fin_core::upgrade::read_diff`]), never refused.
#[test]
fn additive_record_whose_diff_names_an_unknown_kind_applies_and_stays_writable() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let op = marker(&s, "$m", 1);
    let item = next_item(&mut s, "n1", vec![op], Some(SCHEMA_VERSION), &[]);
    let mut v: Value = serde_json::from_str(&item).unwrap();
    let changes = v["diff"]["changes"].as_array_mut().unwrap();
    assert_eq!(changes.len(), 1, "the marker's entry: {changes:?}");
    changes.insert(
        0,
        json!({ "kind": "hologram", "id": "x1", "change": "added", "op": 0 }),
    );
    assert_eq!(sess.apply(&v.to_string()).unwrap(), s.rev());
    assert_eq!(sess.project(), &s.head());
    sess.writable().unwrap();
}

#[test]
fn breaking_record_is_newer_format_and_changes_nothing() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let before = sess.project().clone();
    let op = marker(&s, "$m", 1);
    let item = next_item(&mut s, "n1", vec![op], None, &[]);
    let e = sess.apply(&item).unwrap_err();
    assert_newer(&e, "breaking");
    assert_eq!(sess.rev(), s.rev() - 1);
    assert_eq!(sess.project(), &before);
}

/// The served shape (#637): the floor is the top-level `minSchemaVersion` beside `rev`, absent
/// when it equals `tx.schemaVersion`; this build reads exactly that key.
#[test]
fn served_record_floor_is_the_key_the_client_reads() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let op = marker(&s, "$m", 1);
    let item: Value = serde_json::from_str(&next_item(
        &mut s,
        "n1",
        vec![op],
        Some(SCHEMA_VERSION),
        &[],
    ))
    .unwrap();
    assert_eq!(item[RECORD_FLOOR_KEY], json!(SCHEMA_VERSION));
    assert!(item.get("rev").is_some());
    sess.apply(&item.to_string()).unwrap();
    sess.writable().unwrap();
    // A record at this build's version as served now: its floor, when present, read strictly.
    let op = marker(&s, "$n", 2);
    let own = serde_json::to_value(s.foreign("n2", vec![op])).unwrap();
    assert_eq!(own["tx"]["schemaVersion"], json!(SCHEMA_VERSION));
    assert!(
        own.get(RECORD_FLOOR_KEY)
            .is_none_or(|f| f.as_u64() <= Some(u64::from(SCHEMA_VERSION)))
    );
    assert_eq!(sess.apply(&own.to_string()).unwrap(), s.rev());
    assert_eq!(sess.project(), &s.head());
}

/// A tx queued while the copy was writable is not sent once it goes partial (the plan: the next
/// commit is refused by the client's own core before anything is sent): `mark_sent` and
/// `send_form` refuse as [`Session::writable`] does. The tx stays queued; a reconnect onto a
/// branch the copy reads in full, or the user, decides its fate.
#[test]
fn queued_tx_is_not_sent_once_the_copy_is_partial() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let q = serde_json::to_value(marker(&s, "$q", 2)).unwrap();
    sess.propose(&proposal("p1", &[q])).unwrap();
    sess.send_form("p1").unwrap();
    let op = marker(&s, "$m", 1);
    let item = next_item(&mut s, "n1", vec![op], Some(SCHEMA_VERSION), &[probe()]);
    let at = s.rev();
    sess.apply(&item).unwrap();
    let e = sess.mark_sent("p1").unwrap_err();
    assert_newer(&e, "additive");
    assert_eq!(e.details["sinceRev"], at);
    assert_newer(&sess.send_form("p1").unwrap_err(), "additive");
    let rows = sess.pending();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tx_id, "p1");
}

/// The client's key check differs from fin-core's `count_unread` (which probes every key the
/// decode lacks): a key the decode lacks whose value is `null` counts as read here, as an
/// optional member a newer writer left empty, so the copy stays writable. Any other value of
/// such a key is unread ([`additive_record_with_an_unknown_member_is_read_only`]).
#[test]
fn additive_record_with_an_unknown_null_member_stays_writable() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let op = marker(&s, "$m", 1);
    let c = s.foreign("n1", vec![op]);
    let mut v = serde_json::to_value(&c).unwrap();
    v["tx"]["schemaVersion"] = json!(NEXT);
    v[RECORD_FLOOR_KEY] = json!(SCHEMA_VERSION);
    v["tx"]["ops"][0]["skewProbe"] = Value::Null;
    v["tx"]["skewProbe"] = Value::Null;
    sess.apply(&v.to_string()).unwrap();
    assert_eq!(sess.project(), &s.head());
    sess.writable().unwrap();
}

/// A client one model step ahead of its server (#720): the older server serves its records at
/// its own version, below this build's. The session upcasts them (the tx through the record
/// steps, the diff by shape) as storage reads its own, and follows: no `REPLAY_FAILED`, the
/// copy stays writable, and a later record at this build's version applies after it.
#[test]
fn older_record_replays() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let op = marker(&s, "$m", 1);
    let mut v = serde_json::to_value(s.foreign("o1", vec![op])).unwrap();
    v["tx"]["schemaVersion"] = json!(SCHEMA_VERSION - 1);
    assert_eq!(sess.apply(&v.to_string()).unwrap(), s.rev());
    assert_eq!(sess.project(), &s.head());
    sess.writable().unwrap();
    let op = marker(&s, "$n", 2);
    let later = s.foreign("o2", vec![op]);
    assert_eq!(
        sess.apply(&serde_json::to_string(&later).unwrap()).unwrap(),
        s.rev()
    );
    assert_eq!(sess.project(), &s.head());
}

const FP: &str = "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1e";

/// A record two steps older, across the breaking 8 → 9 step: a schema-8 `asset.add` carries a
/// `path` where 9 has a `location`. The session upcasts it as storage reads the same record
/// ([`fin_core::upcast_record`]): its replay equals a twin's replay of the item carrying
/// `upcast_record`'s intent (a legacy-rooted location; no client may commit one, so the item
/// is made here, with the id the store mints for the same op project-rooted).
#[test]
fn older_record_with_an_asset_path_replays_as_upcast_record_reads_it() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let mut twin = pending_support::session(&s);
    let base = s.rev();
    let minted = s.foreign(
        "o0",
        vec![
            serde_json::from_value(json!({ "op": "asset.add", "id": "$b", "kind": "media",
                "location": { "root": { "kind": "project" }, "path": "media/b.mov" },
                "duration": "600", "fingerprint": FP,
                     "audio": { "sampleRate": 48000, "channels": 2 } }))
            .unwrap(),
        ],
    );
    let v8 = json!({ "op": "asset.add", "id": "$b", "kind": "media", "path": "media/b.mov",
                     "duration": "600", "fingerprint": FP,
                     "audio": { "sampleRate": 48000, "channels": 2 } });
    let intent = json!({ "txId": "o1", "author": "other", "branch": "main", "baseRev": base,
                         "schemaVersion": 8, "ops": [v8] });
    let bindings = serde_json::to_value(&minted.bindings).unwrap();
    let record = json!({ "txId": "o1", "seq": 3, "kind": "edit", "schemaVersion": 8,
                         "parentHash": null, "author": "other",
                         "committedAt": 1_700_000_000_000_i64, "intent": intent,
                         "resolved": [], "inverse": [], "bindings": bindings });
    let stored = fin_core::upcast_record(record).unwrap();
    let up = serde_json::to_value(&stored.intent).unwrap();
    assert_eq!(
        up["ops"][0]["location"],
        json!({ "root": { "kind": "legacy" }, "path": "media/b.mov" }),
        "{up}"
    );
    let item = |tx: &Value| {
        json!({ "rev": base + 1, "tx": tx, "bindings": bindings,
                "diff": serde_json::to_value(fin_core::Diff::default()).unwrap() })
        .to_string()
    };
    assert_eq!(sess.apply(&item(&intent)).unwrap(), base + 1);
    assert_eq!(twin.apply(&item(&up)).unwrap(), base + 1);
    assert_eq!(sess.project(), twin.project());
    let id = &minted.bindings["$b"];
    let asset = serde_json::to_value(&sess.project().assets[id]).unwrap();
    assert_eq!(
        asset["location"]["root"],
        json!({ "kind": "legacy" }),
        "{asset}"
    );
    sess.writable().unwrap();
}

/// An older record with no path up (below every step) is refused as it is (`SCHEMA_VERSION`
/// naming both), never replayed as damage, and changes nothing.
#[test]
fn record_older_than_every_step_is_refused_unchanged() {
    let mut s = server();
    let mut sess = pending_support::session(&s);
    let before = sess.project().clone();
    let op = marker(&s, "$m", 1);
    let mut v = serde_json::to_value(s.foreign("o1", vec![op])).unwrap();
    v["tx"]["schemaVersion"] = json!(0);
    let e = sess.apply(&v.to_string()).unwrap_err();
    assert_eq!(e.code, "SCHEMA_VERSION", "{e:?}");
    assert_eq!(e.details["supported"], SCHEMA_VERSION, "{e:?}");
    assert_eq!(sess.project(), &before);
    assert_eq!(sess.rev(), s.rev() - 1);
}

/// The head's snapshot as an older server at `version` serves it (#720): its own version, no
/// floor beside it (an older server's floor is its version, or omitted).
fn older_snapshot(s: &Server, version: u32) -> Value {
    let mut p = serde_json::to_value(s.head()).unwrap();
    p["schemaVersion"] = json!(version);
    p
}

/// A server below this build's reader floor (a breaking step ahead, #720) cannot read what this
/// build writes: the copy reads and follows but `writable()` refuses with the final
/// `SERVER_TOO_OLD {serverSchema, clientSchema}`, whose fix names the version to update to;
/// proposing is refused the same way and queues nothing.
#[test]
fn server_below_the_floor_is_server_too_old() {
    let older = fin_core::MIN_READER_SCHEMA - 1;
    let s = server();
    let mut sess = open(&s, &older_snapshot(&s, older)).unwrap();
    assert_eq!(sess.rev(), s.rev());
    let e = sess.writable().unwrap_err();
    assert_eq!(e.code, "SERVER_TOO_OLD", "{e:?}");
    assert_eq!(
        e.details,
        json!({ "serverSchema": older, "clientSchema": SCHEMA_VERSION })
    );
    let fix = e.fix.as_deref().unwrap_or_default();
    assert!(
        fix.contains(&format!(
            "update the server to model schema {SCHEMA_VERSION}"
        )),
        "{fix}"
    );
    let q = serde_json::to_value(marker(&s, "$q", 2)).unwrap();
    assert_eq!(
        sess.propose(&proposal("p1", &[q])).unwrap_err().code,
        "SERVER_TOO_OLD"
    );
    assert!(sess.pending().is_empty());
}

/// A server at or above the floor (an additive step ahead, or the same version) leaves the copy
/// writable: whether the server takes this build's edits is the server's to say.
#[test]
fn server_at_the_floor_stays_writable() {
    let s = server();
    for version in fin_core::MIN_READER_SCHEMA..=SCHEMA_VERSION {
        let sess = open(&s, &older_snapshot(&s, version)).unwrap();
        sess.writable().unwrap();
    }
}
