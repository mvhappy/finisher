//! Golden tests of the frozen v8 → v9 steps (arch D40, plan arch-schema9 Task 8.1): frozen
//! schema-8 shapes in (`upgrade_golden/{snapshot,record}_v8*.json`), the expected schema-9
//! shapes out (`…_v9*.json`). An asset's `path` becomes a `legacy` location, verbatim; nothing
//! else changes.
// Some tests here pin the real schema's bytes and are off in the test-only skew builds (#317),
// which leaves their helpers unused there.
#![cfg_attr(
    any(feature = "test-skew-additive", feature = "test-skew-breaking"),
    allow(unused_imports, dead_code)
)]

use fin_core::upgrade::{MIN_READER_SCHEMA, StepClass, step_class};
use fin_core::{AssetRoot, SCHEMA_VERSION, upcast_diff, upcast_record, upcast_snapshot};
use serde_json::{Value, json};

fn golden(name: &str) -> Value {
    let path = format!("{}/tests/upgrade_golden/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn the_step_to_9_is_breaking() {
    assert_eq!(SCHEMA_VERSION, 15);
    assert_eq!(step_class(8), Some(StepClass::Breaking));
    // The floor it set (9) held through the additive 9 → 10 (#316); the breaking 10 → 11
    // (#724) raised it to 11, the additive 11 → 12 (#314) kept it, and the breaking 12 → 13
    // (#728) raised it to 13.
    assert_eq!(MIN_READER_SCHEMA, 14);
}

/// A schema-8 snapshot with an absolute-path asset (in a bin), a relative one, a Windows path
/// and a font: each `path` becomes `location: {root: legacy, path}` as it was, the `fp1:`
/// fingerprints stay, no `contentHash` is made.
#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn snapshot_v8_upcasts_to_the_v9_golden() {
    let v8 = golden("snapshot_v8.json");
    let want = golden("snapshot_v9.json");
    let got = upcast_snapshot(v8.clone()).unwrap();
    // The frozen v9 golden, then the additive 9 → 10 (#316) and the breaking 10 → 11 (#724),
    // both identities that only stamp the version.
    let mut current = want.clone();
    current["schemaVersion"] = json!(SCHEMA_VERSION);
    assert_eq!(serde_json::to_value(&got).unwrap(), current);
    for (id, asset) in &got.assets {
        assert_eq!(asset.location.root, AssetRoot::Legacy, "{id}");
        assert_eq!(
            json!(asset.location.path),
            v8["assets"][id]["path"],
            "{id}: verbatim"
        );
        assert!(asset.fingerprint.starts_with("fp1:"), "{id}");
        assert_eq!(asset.content_hash, None, "{id}");
    }
    // Only the assets' path and the version differ.
    let mut back = want;
    back["schemaVersion"] = json!(8);
    for asset in back["assets"].as_object_mut().unwrap().values_mut() {
        let loc = asset.as_object_mut().unwrap().remove("location").unwrap();
        asset["path"] = loc["path"].clone();
    }
    assert_eq!(back, v8);
}

/// A schema-8 record with `asset.add`, one with `asset.update` (and their inverses, an
/// update's internal `pins` included), and one with neither: each comes out as its v9 golden,
/// ids, times and bindings untouched.
#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn records_v8_upcast_to_the_v9_goldens() {
    for name in ["add", "update", "other"] {
        let v8 = golden(&format!("record_v8_{name}.json"));
        let mut want = golden(&format!("record_v9_{name}.json"));
        // The steps after 9 (#316, #724) only stamp the version, the intent's too.
        want["schemaVersion"] = json!(SCHEMA_VERSION);
        want["intent"]["schemaVersion"] = json!(SCHEMA_VERSION);
        let got = serde_json::to_value(upcast_record(v8).unwrap()).unwrap();
        for key in [
            "txId",
            "seq",
            "kind",
            "schemaVersion",
            "author",
            "committedAt",
            "intent",
            "resolved",
            "inverse",
            "bindings",
        ] {
            assert_eq!(got[key], want[key], "{name}: {key}");
        }
    }
}

/// A record without asset ops comes out with its ops byte-identical.
#[test]
fn ops_without_assets_are_byte_identical() {
    let v8 = golden("record_v8_other.json");
    let got = serde_json::to_value(upcast_record(v8.clone()).unwrap()).unwrap();
    for key in ["resolved", "inverse"] {
        assert_eq!(
            serde_json::to_string(&got[key]).unwrap(),
            serde_json::to_string(&v8[key]).unwrap(),
            "{key}"
        );
    }
    assert_eq!(
        serde_json::to_string(&got["intent"]["ops"]).unwrap(),
        serde_json::to_string(&v8["intent"]["ops"]).unwrap()
    );
}

/// A record labelled 8 that holds a schema-9 shape (an `asset.hash`, an asset op with a
/// `location` or a `contentHash`) is damage or mislabelled: `INVALID_FORMAT`, in each op list.
#[test]
fn a_v8_record_with_v9_shapes_is_invalid_format() {
    let hash = json!({ "op": "asset.hash", "id": "a1", "fingerprint": "fp1:x",
                       "contentHash": format!("blake3:{}", "a".repeat(64)) });
    let mut located = golden("record_v9_add.json")["resolved"][0].clone();
    located["location"] = json!({ "root": { "kind": "project" }, "path": "a.mov" });
    let mut hashed = golden("record_v8_add.json")["resolved"][0].clone();
    hashed["contentHash"] = json!(format!("blake3:{}", "b".repeat(64)));
    for op in [hash, located, hashed] {
        for at in ["/intent/ops", "/resolved", "/inverse"] {
            let mut r = golden("record_v8_other.json");
            *r.pointer_mut(at).unwrap() = json!([op.clone()]);
            let e = upcast_record(r).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details["schemaVersion"]),
                ("INVALID_FORMAT", &json!(8)),
                "{at}: {op}"
            );
        }
    }
}

/// The riders of 9 (owner, 2026-11-23, D1 Q1): `seenRev`, `stack` and `subject` are intent
/// members new in 9, so a record labelled 8 that holds one is damage or mislabelled.
#[test]
fn a_v8_record_with_a_v9_intent_member_is_invalid_format() {
    for (key, value) in [
        ("seenRev", json!(3)),
        ("stack", json!("person:p1")),
        ("subject", json!("s1")),
    ] {
        let mut r = golden("record_v8_other.json");
        r["intent"][key] = value;
        let e = upcast_record(r).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["schemaVersion"]),
            ("INVALID_FORMAT", &json!(8)),
            "{key}"
        );
    }
    // A null is still a member the v8 encoder never wrote.
    let mut r = golden("record_v8_other.json");
    r["intent"]["seenRev"] = Value::Null;
    assert_eq!(upcast_record(r).unwrap_err().code, "INVALID_FORMAT");
}

/// Stored diffs are not versioned: a schema-8 `asset.update` diff names its `path` parameter,
/// and reads as it was stored.
#[test]
fn a_stored_v8_asset_update_diff_reads() {
    let diff = json!({ "shifts": [], "changes": [
        { "op": 0, "kind": "asset", "id": "a2", "change": "updated", "path": "path" },
        { "op": 0, "kind": "asset", "id": "a2", "change": "updated", "path": "fingerprint" },
        { "op": 0, "kind": "asset", "id": "a2", "change": "updated", "path": "duration" },
    ] });
    let got = upcast_diff(diff, &[]).unwrap();
    let params: Vec<_> = got
        .changes
        .iter()
        .map(|c| c.path.as_deref().unwrap())
        .collect();
    assert_eq!(params, ["path", "fingerprint", "duration"]);
}
