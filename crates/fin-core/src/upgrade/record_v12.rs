//! Record step v12 → v13 (#728, owner decision 2026-11-27). **Frozen**: written on
//! `serde_json::Value` with literal names and pinned by `tests/upgrade_golden_v12.rs`.
//!
//! Schema 13's `caption.merge` drops the source: the merged caption has none. A merge stored
//! at 12 or below kept one side's (both of one transcript joined into one word range), so every
//! `caption.merge` in `intent.ops`, `resolved` and `inverse` gains `keepSource: true`, the
//! internal member that keeps that meaning: replay, redo and a copy of it build what a v12
//! reader built. Nothing else changes (ids, times and bindings stay as they were). The runner
//! stamps `schemaVersion: 13` (and `intent.schemaVersion`).
//!
//! A record labelled v12 whose `caption.merge` already carries `keepSource` was never written
//! by a v12 Finisher (damage, or a v13 record mislabelled): `INVALID_FORMAT`, as `record_v7`
//! does for v8 shapes.

use serde_json::{Value, json};

use crate::error::CoreError;

const LISTS: [&str; 3] = ["/intent/ops", "/resolved", "/inverse"];

fn is_merge(op: &Value) -> bool {
    op.get("op").and_then(Value::as_str) == Some("caption.merge")
}

pub(crate) fn run(mut v: Value) -> Result<Value, CoreError> {
    if LISTS
        .iter()
        .filter_map(|at| v.pointer(at).and_then(Value::as_array))
        .flatten()
        .any(|op| is_merge(op) && op.get("keepSource").is_some())
    {
        return Err(CoreError::new(
            "INVALID_FORMAT",
            "a schema 12 record holds a caption.merge with keepSource, which schema 12 never wrote",
        )
        .with_details(json!({
            "kind": "record",
            "schemaVersion": 12,
            "txId": v.get("txId").cloned().unwrap_or(Value::Null),
        })));
    }
    for at in LISTS {
        if let Some(Value::Array(ops)) = v.pointer_mut(at) {
            for op in ops.iter_mut().filter(|op| is_merge(op)) {
                if let Some(o) = op.as_object_mut() {
                    o.insert("keepSource".into(), Value::Bool(true));
                }
            }
        }
    }
    Ok(v)
}
