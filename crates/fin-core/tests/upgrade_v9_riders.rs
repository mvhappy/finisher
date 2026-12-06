//! The schema-9 riders (arch D41 #303, D44 #309): `Tx.seenRev`, `Tx.stack` and `Tx.subject`
//! ride the breaking 8 → 9 step, with the undo stacks keyed per person. Frozen fixtures in
//! `upgrade_golden/riders/`: a schema-8 record upgrades to 9 without any rider; a schema-9
//! record keeps its bytes with or without `seenRev`; a schema-8 log written by two of the
//! owner's devices derives one owner stack once upgraded.
// Some tests here pin the real schema's bytes and are off in the test-only skew builds (#317),
// which leaves their helpers unused there.
#![cfg_attr(
    any(feature = "test-skew-additive", feature = "test-skew-breaking"),
    allow(unused_imports, dead_code)
)]

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::history::{StackKey, stack_key};
use fin_core::{Record, SCHEMA_VERSION, encode_record, upcast_record};
use serde_json::Value;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/upgrade_golden/riders/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&fixture(name)).unwrap()
}

/// The schema-8 records of the fixtures, each upgraded.
fn upgraded_v8() -> Vec<(Value, Record)> {
    let Value::Array(log) = json("log_v8_two_devices.json") else {
        panic!("the log fixture is an array of records")
    };
    log.into_iter()
        .chain([json("record_v8_undo.json")])
        .map(|v| (v.clone(), upcast_record(v).unwrap()))
        .collect()
}

#[test]
fn a_schema_8_record_upgrades_without_a_rider() {
    for (v8, r) in upgraded_v8() {
        assert_eq!(v8["schemaVersion"], 8);
        assert_eq!(r.schema_version, SCHEMA_VERSION);
        let i = &r.intent;
        assert_eq!(
            (i.seen_rev, &i.stack, &i.subject),
            (None, &None, &None),
            "{}",
            r.tx_id
        );
        let bytes = String::from_utf8(encode_record(&r)).unwrap();
        for member in ["seenRev", "\"stack\"", "subject"] {
            assert!(!bytes.contains(member), "{member} in {bytes}");
        }
    }
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn a_schema_9_record_keeps_its_bytes_with_or_without_seen_rev() {
    for (name, seen) in [
        ("record_v9_seen_rev.json", Some(2)),
        ("record_v9_plain.json", None),
    ] {
        let bytes = fixture(name);
        let r = upcast_record(serde_json::from_slice(&bytes).unwrap()).unwrap();
        assert_eq!(r.schema_version, SCHEMA_VERSION, "{name}");
        assert_eq!(r.intent.seen_rev, seen, "{name}");
        // Byte for byte but the version the steps 9 → 10 (#316), 10 → 11 (#724), 11 → 12
        // (#314), 12 → 13 (#728, no merge here), 13 → 14 and 14 → 15 stamp (the record's and its intent's); an
        // upcast adds no floor (a writer's stamp, not a reader's).
        let want = String::from_utf8(bytes)
            .unwrap()
            .replace(r#""schemaVersion":9,"#, r#""schemaVersion":15,"#);
        assert_eq!(
            String::from_utf8(encode_record(&r)).unwrap(),
            want,
            "{name}: byte for byte"
        );
    }
}

#[test]
fn a_schema_8_log_by_two_devices_is_one_owner_stack() {
    let mut log = MemLog::new(with_clips(&[10, 10, 10]));
    let genesis = log.state("main");
    let recs: Vec<Record> = upgraded_v8().into_iter().take(2).map(|(_, r)| r).collect();
    let authors: Vec<&str> = recs.iter().map(|r| r.intent.author.as_str()).collect();
    assert_eq!(authors, ["fin", "device:d1"]);
    assert!(authors.iter().all(|a| stack_key(a) == StackKey::Owner));
    let ids: Vec<String> = recs.iter().map(|r| r.tx_id.clone()).collect();
    let after_fin = {
        log.import("main", recs[0].clone());
        log.state("main")
    };
    log.import("main", recs[1].clone());
    let stacks = log.stacks_of("main", &StackKey::Owner);
    let undo: Vec<&str> = stacks.undo.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(undo, [ids[0].as_str(), ids[1].as_str()]);
    assert_eq!(log.stacks("main", "fin"), log.stacks("main", "device:d1"));
    // Undo as the device takes the device's edit, then `fin`'s.
    let u1 = log.undo("main", "device:d1", "u1").unwrap();
    assert_eq!(u1.record.undoes.as_deref(), Some(&ids[1..2]));
    assert_eq!(log.state("main"), after_fin);
    let u2 = log.undo("main", "device:d1", "u2").unwrap();
    assert_eq!(u2.record.undoes.as_deref(), Some(&ids[0..1]));
    assert_eq!(log.state("main"), genesis);
    assert_eq!(u2.record.intent.stack, None, "the device's own stack");
}
