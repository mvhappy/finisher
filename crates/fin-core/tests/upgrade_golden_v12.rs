//! Golden tests of the 12 → 13 step (`caption.merge` drops the source, #728, owner decision
//! 2026-11-27): frozen schema-12 shapes in (`upgrade_golden/record_v12_merge.json`, a merge
//! edit as a v12 writer stored it, with the floor 11 it stamped; `snapshot_v12.json`), the expected schema-13 shapes out (`record_v13_merge.json`,
//! `snapshot_v13.json`). The step is
//! breaking (an existing op changes meaning): the record step writes `keepSource: true` on every
//! stored merge (intent and resolved; an inverse holds none), so it replays as written; the
//! snapshot step is the identity. A record keeps the floor its writer stamped (an upcast adds or
//! drops none); records written at 13 carry none, the floor being the version. A v12 record already holding `keepSource` is damage.
// These pin the real schema's bytes and are off in the test-only skew builds (#317), which
// leaves their helpers unused there.
#![cfg_attr(
    any(feature = "test-skew-additive", feature = "test-skew-breaking"),
    allow(unused_imports, dead_code)
)]

use fin_core::upgrade::{MIN_READER_SCHEMA, StepClass, step_class};
use fin_core::{SCHEMA_VERSION, encode_record, upcast_record, upcast_snapshot};
use serde_json::{Value, json};

fn golden(name: &str) -> Value {
    let path = format!("{}/tests/upgrade_golden/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn the_step_to_13_is_breaking_and_the_floor_is_the_version() {
    assert_eq!(SCHEMA_VERSION, 15);
    assert_eq!(step_class(12), Some(StepClass::Breaking));
    // The floor is the breaking 13 → 14's; the additive 14 → 15 kept it.
    assert_eq!(MIN_READER_SCHEMA, 14);
}

/// The frozen v14 golden `name`, then the additive 14 → 15 (the content language, sub-project 9
/// O19), an identity that only stamps the version (the record's intent's too).
fn current(name: &str) -> Value {
    let mut v = golden(name);
    v["schemaVersion"] = json!(SCHEMA_VERSION);
    if v.get("intent").is_some() {
        v["intent"]["schemaVersion"] = json!(SCHEMA_VERSION);
    }
    v
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn a_v12_merge_record_upcasts_to_the_v13_golden() {
    let got = upcast_record(golden("record_v12_merge.json")).unwrap();
    assert_eq!((got.schema_version, got.upcast_from), (15, Some(12)));
    let bytes: Value = serde_json::from_slice(&encode_record(&got)).unwrap();
    // Then the 13 → 14 (`item.relink`) and 14 → 15 identities stamp the version.
    assert_eq!(bytes, current("record_v14_merge.json"));
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn a_v12_snapshot_upcasts_to_the_v13_golden() {
    let got = upcast_snapshot(golden("snapshot_v12.json")).unwrap();
    assert_eq!(
        serde_json::to_value(&got).unwrap(),
        current("snapshot_v14.json")
    );
}

/// A record labelled 12 whose merge already says `keepSource` was never written at 12.
#[test]
fn a_v12_record_holding_keep_source_is_invalid_format() {
    let mut v = golden("record_v12_merge.json");
    v["intent"]["ops"][0]["keepSource"] = json!(true);
    let e = upcast_record(v).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT");
    assert_eq!(
        e.details,
        json!({"kind": "record", "schemaVersion": 12, "txId": "01JC0000000000000000000120"})
    );
}

/// A record of another op stored at 11 upcasts (through 12) with its ops as they were.
#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn an_older_record_without_a_merge_keeps_its_ops() {
    let stored = golden("record_v11.json");
    let got = upcast_record(stored.clone()).unwrap();
    let bytes: Value = serde_json::from_slice(&encode_record(&got)).unwrap();
    for at in ["/intent/ops", "/resolved", "/inverse"] {
        assert_eq!(bytes.pointer(at), stored.pointer(at), "{at}");
    }
    assert_eq!(bytes["schemaVersion"], json!(15));
}
