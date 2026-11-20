//! Record step v7 → v8 (plan 7G Task 9, Decision 11). **Frozen**: written on
//! `serde_json::Value` with literal names and pinned by `tests/upgrade_golden.rs`.
//!
//! Schema 8 adds the `asset.update` op and no field a v7 op holds changes meaning: a v7 record
//! is a valid v8 record as it is, so the step is the identity, and the runner stamps
//! `schemaVersion: 8` (and `intent.schemaVersion`). The bump exists so an older reader refuses a
//! v8 record (`NEWER_FORMAT`) instead of failing on an unknown op.
//!
//! A record labelled v7 that holds an `asset.update` was never written by a v7 Finisher
//! (damage, or a v8 record mislabelled): `INVALID_FORMAT`, rather than reading it as v8, as
//! `record_v6` does for v7 shapes. Only the ops themselves are looked at, in `intent.ops`,
//! `resolved` and `inverse`.

use serde_json::{Value, json};

use crate::error::CoreError;

pub(crate) fn run(v: Value) -> Result<Value, CoreError> {
    if ["/intent/ops", "/resolved", "/inverse"]
        .iter()
        .filter_map(|at| v.pointer(at).and_then(Value::as_array))
        .flatten()
        .any(|op| op.get("op").and_then(Value::as_str) == Some("asset.update"))
    {
        return Err(CoreError::new(
            "INVALID_FORMAT",
            "a schema 7 record holds an asset.update, which schema 7 never wrote",
        )
        .with_details(json!({
            "kind": "record",
            "schemaVersion": 7,
            "txId": v.get("txId").cloned().unwrap_or(Value::Null),
        })));
    }
    Ok(v)
}
