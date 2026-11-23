//! Record step v8 → v9 (arch D40, plan arch-schema9 Task 8). **Frozen**: written on
//! `serde_json::Value` with literal names and pinned by `tests/upgrade_golden_v8.rs`.
//!
//! Schema 9 names an asset's file by `location` (a root and a path relative to it) in place of
//! the absolute or project-relative `path` string. Every `asset.add` and `asset.update` in
//! `intent.ops`, `resolved` and `inverse` loses `path` and gains
//! `location: {"root": {"kind": "legacy"}, "path": <the string>}`, the string kept verbatim.
//! Nothing else changes: `fingerprint` stays as stored (`fp1:…`), no `contentHash` is made, an
//! update's internal `pins` are untouched, and ids, times and bindings stay as they were. The
//! step cannot know the project folder or any root, so it does not interpret the path (D5).
//! The runner stamps `schemaVersion: 9` (and `intent.schemaVersion`).
//!
//! A record labelled v8 that holds an `asset.hash`, or an asset op that already carries
//! `location` or `contentHash`, was never written by a v8 Finisher (damage, or a v9 record
//! mislabelled): `INVALID_FORMAT`, as `record_v7` does for v8 shapes.

use serde_json::{Value, json};

use crate::error::CoreError;

const LISTS: [&str; 3] = ["/intent/ops", "/resolved", "/inverse"];

pub(crate) fn run(mut v: Value) -> Result<Value, CoreError> {
    if LISTS
        .iter()
        .filter_map(|at| v.pointer(at).and_then(Value::as_array))
        .flatten()
        .any(holds_v9)
    {
        return Err(CoreError::new(
            "INVALID_FORMAT",
            "a schema 8 record holds an asset.hash or an asset location, which schema 8 never wrote",
        )
        .with_details(json!({
            "kind": "record",
            "schemaVersion": 8,
            "txId": v.get("txId").cloned().unwrap_or(Value::Null),
        })));
    }
    for at in LISTS {
        if let Some(Value::Array(ops)) = v.pointer_mut(at) {
            ops.iter_mut().for_each(locate);
        }
    }
    Ok(v)
}

/// Whether `op` is a v9-only shape.
fn holds_v9(op: &Value) -> bool {
    match op.get("op").and_then(Value::as_str) {
        Some("asset.hash") => true,
        Some("asset.add" | "asset.update") => {
            op.get("location").is_some() || op.get("contentHash").is_some()
        }
        _ => false,
    }
}

/// An `asset.add` or `asset.update`'s `path` as a `legacy` location; any other op as it is.
fn locate(op: &mut Value) {
    if !matches!(
        op.get("op").and_then(Value::as_str),
        Some("asset.add" | "asset.update")
    ) {
        return;
    }
    if let Value::Object(map) = op
        && let Some(path) = map.remove("path")
    {
        map.insert(
            "location".into(),
            json!({ "root": { "kind": "legacy" }, "path": path }),
        );
    }
}
