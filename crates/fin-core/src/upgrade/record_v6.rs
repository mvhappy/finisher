//! Record step v6 → v7 (sub-project 6 spec §4.4, plan 6D Task 4). **Frozen**: written on
//! `serde_json::Value` with literal names and pinned by `tests/upgrade_golden.rs`.
//!
//! Schema 7 adds the `matte` asset kind, the `fit` and `frameBlend` item parameters (the
//! latter by plan 6D Task 4b, Decision 26, before v7 shipped) and the `animation` style
//! parameter, and no field a v6 op holds changes meaning: a v6 record is a valid v7 record as
//! it is, so the step is the identity, and the runner stamps `schemaVersion: 7` (and
//! `intent.schemaVersion`). The bump exists so an older reader refuses a v7 record
//! (`NEWER_FORMAT`) instead of failing on a `matte` asset or an unknown `fit` path.
//!
//! A record labelled v6 that holds an `asset.add` of kind `matte`, a `param.set` or `keyframe.*`
//! of the item path `fit` or `frameBlend`, a `style.set` of `animation`, a `style.add` that sets
//! `animation`, or a `mask.set`/`mask.remove` (op kinds schema 7 adds, plan 6D Task 5) was never
//! written by a v6 Finisher (damage, or a v7 record mislabelled): `INVALID_FORMAT`, rather than
//! reading it as v7, as `record_v4` does for v5 shapes. Only the ops themselves are looked at,
//! in `intent.ops`, `resolved` and `inverse`; a value inside an op is left as it is.

use serde_json::{Value, json};

use crate::error::CoreError;

pub(crate) fn run(v: Value) -> Result<Value, CoreError> {
    if ["/intent/ops", "/resolved", "/inverse"]
        .iter()
        .filter_map(|at| v.pointer(at).and_then(Value::as_array))
        .flatten()
        .any(holds_v7)
    {
        return Err(CoreError::new(
            "INVALID_FORMAT",
            "a schema 6 record holds a matte asset, the fit or frameBlend parameter, caption animation or a mask op, which schema 6 never wrote",
        )
        .with_details(json!({
            "kind": "record",
            "schemaVersion": 6,
            "txId": v.get("txId").cloned().unwrap_or(Value::Null),
        })));
    }
    Ok(v)
}

/// Whether the op `op` is a v7-only shape.
fn holds_v7(op: &Value) -> bool {
    let path = op.get("path").and_then(Value::as_str);
    match op.get("op").and_then(Value::as_str) {
        Some("asset.add") => op.get("kind").and_then(Value::as_str) == Some("matte"),
        Some("param.set" | "keyframe.set" | "keyframe.remove" | "keyframe.restore") => {
            matches!(path, Some("fit" | "frameBlend"))
        }
        Some("style.set") => path == Some("animation"),
        Some("mask.set" | "mask.remove") => true,
        Some("style.add") => op
            .get("set")
            .and_then(Value::as_object)
            .is_some_and(|set| set.contains_key("animation")),
        _ => false,
    }
}
