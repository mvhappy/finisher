//! Arch D39 (#298, plan arch-schema9 Task 2): a value written by a newer Finisher is "update
//! needed" (`NEWER_FORMAT`, naming both versions and the step's class), never damage
//! (`REPLAY_FAILED`, `INVALID_FORMAT`); the floor a writer stamps beside the version is
//! omitted while it equals the version: written at 10 (the first additive step, 9 → 10, #316)
//! and 12 (the additive 11 → 12, #314), omitted at 11 and 13 (the breaking 10 → 11, #724, and
//! 12 → 13, #728, raise the floor to the version).
// Some tests here pin the real schema's bytes and are off in the test-only skew builds (#317),
// which leaves their helpers unused there.
#![cfg_attr(
    any(feature = "test-skew-additive", feature = "test-skew-breaking"),
    allow(unused_imports, dead_code)
)]

use crate::common;

use std::collections::BTreeMap;

use common::*;
use fin_core::upgrade::{SNAPSHOT_FLOOR_KEY, floor_for, newer_format};
use fin_core::{
    CoreError, MIN_READER_SCHEMA, Record, SCHEMA_VERSION, apply_committed, encode_record,
    resolve_ops, upcast_record, upcast_snapshot,
};
use serde_json::{Value, json};

const S: u32 = SCHEMA_VERSION;

fn sample() -> Record {
    let intent = tx(vec![av_asset("$a", secs(100))]);
    let b: BTreeMap<String, String> = [("$a".to_string(), "a1".to_string())].into();
    let resolved = resolve_ops(&intent.ops, &b).unwrap();
    Record::new_edit(
        intent.tx_id.clone(),
        1,
        S,
        None,
        intent.author.clone(),
        1_700_000_000_000,
        intent,
        resolved,
        vec![fin_core::Op::AssetRemove { id: "a1".into() }],
        b,
    )
}

fn record_value() -> Value {
    serde_json::from_slice(&encode_record(&sample())).unwrap()
}

fn newer(e: &CoreError, kind: &str, version: u32, floor: u32, class: &str) {
    assert_eq!(e.code, "NEWER_FORMAT", "{e:?}");
    assert_eq!(
        e.details,
        json!({ "kind": kind, "schemaVersion": version, "minSchemaVersion": floor,
                "supported": S, "class": class })
    );
    assert_eq!(
        e.message,
        format!(
            "the {kind} was written by Finisher model {version}; this Finisher reads up to {S}"
        )
    );
    assert!(
        e.fix
            .as_deref()
            .is_some_and(|f| f.contains("update Finisher"))
    );
}

/// One version up with no floor: the floor is the version, above the reader.
#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn newer_record_without_a_floor_is_breaking() {
    let mut v = record_value();
    v["schemaVersion"] = json!(S + 1);
    v.as_object_mut().unwrap().remove("minSchemaVersion");
    newer(
        &upcast_record(v).unwrap_err(),
        "record",
        S + 1,
        S + 1,
        "breaking",
    );
}

/// A floor above the reader is breaking, whatever the version.
#[test]
fn newer_record_with_a_floor_above_the_reader_is_breaking() {
    let mut v = record_value();
    v["schemaVersion"] = json!(S + 2);
    v["minSchemaVersion"] = json!(S + 1);
    newer(
        &upcast_record(v).unwrap_err(),
        "record",
        S + 2,
        S + 1,
        "breaking",
    );
}

/// A floor at or below the reader: an additive step. The strict read still refuses it, as
/// `NEWER_FORMAT` with `class: "additive"`; the tolerant read
/// (`fin_core::upgrade::read_record`, plan Task 3) takes it from here.
#[test]
fn newer_record_with_a_floor_at_the_reader_is_additive() {
    let mut v = record_value();
    v["schemaVersion"] = json!(S + 1);
    v["minSchemaVersion"] = json!(S);
    newer(
        &upcast_record(v).unwrap_err(),
        "record",
        S + 1,
        S,
        "additive",
    );
}

/// Damage stays damage at or below the reader's version: a floor never hides it.
#[test]
fn a_current_record_that_does_not_decode_is_still_damage() {
    let mut v = record_value();
    v["seq"] = json!("one");
    assert_eq!(upcast_record(v).unwrap_err().code, "INVALID_FORMAT");
}

/// A snapshot names its floor as `minModelSchemaVersion`.
#[test]
fn newer_snapshot_names_both_versions() {
    let mut p = serde_json::to_value(project()).unwrap();
    p["schemaVersion"] = json!(S + 1);
    newer(
        &upcast_snapshot(p.clone()).unwrap_err(),
        "snapshot",
        S + 1,
        S + 1,
        "breaking",
    );
    p[SNAPSHOT_FLOOR_KEY] = json!(S);
    newer(
        &upcast_snapshot(p).unwrap_err(),
        "snapshot",
        S + 1,
        S,
        "additive",
    );
}

/// An unknown record kind is structure of the log: breaking.
#[test]
fn unknown_record_kind_is_breaking() {
    let mut v = record_value();
    v["kind"] = json!("squash");
    let e = upcast_record(v).unwrap_err();
    assert_eq!(e.code, "NEWER_FORMAT");
    assert_eq!(e.details["recordKind"], "squash");
    assert_eq!(e.details["class"], "breaking");
    assert_eq!(e.details["supported"], S);
}

/// Replaying a committed tx from a newer model is `NEWER_FORMAT`, never `REPLAY_FAILED`.
#[test]
fn replaying_a_newer_intent_is_newer_format() {
    let r = sample();
    let mut intent = r.intent.clone();
    intent.schema_version = S + 1;
    let e = apply_committed(&project(), &intent, &r.bindings).unwrap_err();
    newer(&e, "record", S + 1, S + 1, "breaking");
    // The same intent at the current version replays.
    apply_committed(&project(), &r.intent, &r.bindings).unwrap();
}

/// The breaking 13 → 14 (`item.relink`, 6E Task 28) raised the floor to 14, and the additive
/// 14 → 15 (the content language, sub-project 9 O19) keeps it there, so a record written now
/// carries 14 right after `schemaVersion` (as it carried 11 at 12, after the additive 11 → 12,
/// #314, and 9 at 10, after the additive 9 → 10, #316); a record at the floor carries none, and
/// an older version's floor is not this code's to write. The
/// project JSON never holds one: a snapshot's floor is beside it (`SNAPSHOT_FLOOR_KEY`, in the
/// store's row or a `.fsnap` header).
#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn the_floor_is_omitted_while_it_equals_the_version() {
    assert_eq!((MIN_READER_SCHEMA, S), (14, 15));
    assert_eq!((floor_for(S), floor_for(S - 1)), (Some(14), None));
    let r = sample();
    assert_eq!(r.min_schema_version, Some(14));
    let text = String::from_utf8(encode_record(&r)).unwrap();
    assert!(
        text.contains("\"schemaVersion\":15,\"minSchemaVersion\":14,\"parentHash\""),
        "{text}"
    );
    // So a reader at 13 refuses what this code writes as breaking (the floor is above it),
    // though 14 → 15 alone was additive.
    let e = newer_format(
        "record",
        r.schema_version,
        r.min_schema_version.unwrap_or(r.schema_version),
        13,
    );
    assert_eq!(
        e.details,
        json!({ "kind": "record", "schemaVersion": 15, "minSchemaVersion": 14, "supported": 13,
                "class": "breaking" })
    );
    let snap = serde_json::to_string(&project()).unwrap();
    assert!(!snap.contains(SNAPSHOT_FLOOR_KEY), "{snap}");

    // A record that carries one keeps it right after `schemaVersion`, and round-trips.
    let mut r = sample();
    r.min_schema_version = Some(S - 1);
    let bytes = encode_record(&r);
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(
        text.contains(&format!(
            "\"schemaVersion\":{S},\"minSchemaVersion\":{}",
            S - 1
        )),
        "{text}"
    );
    assert_eq!(serde_json::from_slice::<Record>(&bytes).unwrap(), r);
}
