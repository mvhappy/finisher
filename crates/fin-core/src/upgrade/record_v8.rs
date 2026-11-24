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
//! mislabelled): `INVALID_FORMAT`, as `record_v7` does for v8 shapes. So is an intent that holds
//! a member new in 9 (`seenRev`, `stack`, `subject`: the riders of D1 Q1, owner 2026-11-23), and
//! an op that holds, at any depth, a member arch D47 added in 9 ([`d47_member`]: a generator
//! item, or a transition with `params` or a kind other than `crossfade` and `dissolve`).

use serde_json::{Value, json};

use crate::error::CoreError;

const LISTS: [&str; 3] = ["/intent/ops", "/resolved", "/inverse"];
/// Intent members new in 9; a schema-8 encoder never wrote them, not even as null.
const INTENT_V9: [&str; 3] = ["seenRev", "stack", "subject"];

pub(crate) fn run(mut v: Value) -> Result<Value, CoreError> {
    if LISTS
        .iter()
        .filter_map(|at| v.pointer(at).and_then(Value::as_array))
        .flatten()
        .any(holds_v9)
        || INTENT_V9
            .iter()
            .any(|key| v.pointer("/intent").and_then(|i| i.get(key)).is_some())
    {
        return Err(CoreError::new(
            "INVALID_FORMAT",
            "a schema 8 record holds a shape new in 9 (asset.hash, an asset location, seenRev, stack, subject, a generator item or a transition kind or params)",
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
    d47_member(op)
        || match op.get("op").and_then(Value::as_str) {
            Some("asset.hash") => true,
            Some("asset.add" | "asset.update") => {
                op.get("location").is_some() || op.get("contentHash").is_some()
            }
            _ => false,
        }
}

/// Whether `v` holds, at any depth, a member arch D47 added in 9 (#314): a generator item (an
/// object with `kind: "generator"` and a `generator` key: an item, or an `item.insert`'s
/// flattened body), or a transition (an object with `between`: a track's, or a
/// `transition.set`'s) with `params` or a kind other than `crossfade` and `dissolve`. At 8 no
/// other object has `between`, and no item kind is `generator`. Shared with `snapshot_v8`.
pub(super) fn d47_member(v: &Value) -> bool {
    match v {
        Value::Object(map) => {
            let kind = map.get("kind").and_then(Value::as_str);
            let generator = kind == Some("generator") && map.contains_key("generator");
            let transition = map.contains_key("between")
                && (map.contains_key("params")
                    || !matches!(kind, Some("crossfade" | "dissolve")));
            generator || transition || map.values().any(d47_member)
        }
        Value::Array(list) => list.iter().any(d47_member),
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
