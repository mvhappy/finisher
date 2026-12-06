//! Golden tests of the 10 → 11 step (`track.closeRange` and its internal inverse
//! `track.openRange`, #724): frozen schema-10 shapes in (`upgrade_golden/{record,snapshot}_v10
//! .json`, each with the floor 9 a v10 writer stamped), the expected schema-11 shapes out
//! (`…_v11.json`). The step is breaking (the op moves and trims items a reader at 10 knows) and
//! the shared identity: only the version changes. A record keeps the floor its writer stamped
//! (an upcast adds or drops none); a snapshot's floor is not part of the model; records written
//! at 11 carry none, the floor being the version.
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
fn the_step_to_11_is_breaking_and_the_floor_is_the_version() {
    assert_eq!(SCHEMA_VERSION, 15);
    assert_eq!(step_class(10), Some(StepClass::Breaking));
    // The floor it set (11) held through the additive 11 → 12 (#314); the breaking 12 → 13
    // (#728) raised it to 13.
    assert_eq!(step_class(11), Some(StepClass::Additive));
    assert_eq!(MIN_READER_SCHEMA, 14);
}

/// The frozen v11 golden `name`, then the additive 11 → 12 (#314) and the 12 → 13 (#728), which
/// for values holding no `caption.merge` only stamp the version (the record's intent's too).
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
fn a_v10_record_upcasts_to_the_v11_golden() {
    let got = upcast_record(golden("record_v10.json")).unwrap();
    assert_eq!(got.schema_version, 15);
    let bytes: Value = serde_json::from_slice(&encode_record(&got)).unwrap();
    assert_eq!(bytes, current("record_v11.json"));
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn a_v10_snapshot_upcasts_to_the_v11_golden() {
    let got = upcast_snapshot(golden("snapshot_v10.json")).unwrap();
    assert_eq!(
        serde_json::to_value(&got).unwrap(),
        current("snapshot_v11.json")
    );
}
