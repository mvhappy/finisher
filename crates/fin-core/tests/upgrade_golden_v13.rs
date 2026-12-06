//! Golden tests of the 13 → 14 step (`item.relink`, plan 6E Task 28, owner decision OD2d):
//! frozen schema-13 shapes in (`upgrade_golden/record_v13_merge.json`, a stored edit at 13 with
//! the floor its writer stamped; `snapshot_v13.json`), the expected schema-14 shapes out
//! (`record_v14_merge.json`, `snapshot_v14.json`). The step is breaking (the new op changes the
//! asset of an item older readers know) with the shared identity as its record and snapshot
//! steps: only the version moves, and a record keeps the floor its writer stamped. Records
//! written at 14 carry none, the floor being the version.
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
fn the_step_to_14_is_breaking_and_the_floor_is_the_version() {
    assert_eq!(SCHEMA_VERSION, 15);
    assert_eq!(step_class(13), Some(StepClass::Breaking));
    // The floor it set (14) holds through the additive 14 → 15.
    assert_eq!(step_class(14), Some(StepClass::Additive));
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
fn a_v13_record_upcasts_to_the_v14_golden() {
    let got = upcast_record(golden("record_v13_merge.json")).unwrap();
    assert_eq!((got.schema_version, got.upcast_from), (15, Some(13)));
    let bytes: Value = serde_json::from_slice(&encode_record(&got)).unwrap();
    assert_eq!(bytes, current("record_v14_merge.json"));
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn a_v13_snapshot_upcasts_to_the_v14_golden() {
    let got = upcast_snapshot(golden("snapshot_v13.json")).unwrap();
    assert_eq!(
        serde_json::to_value(&got).unwrap(),
        current("snapshot_v14.json")
    );
}
