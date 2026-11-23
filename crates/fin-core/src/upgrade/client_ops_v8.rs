//! Client-op step v8 → v9 (arch D40, plan arch-schema9 Task 8 point 6; plugins-first-class
//! §3.14). **Frozen**: pinned by the goldens in [`super::client_ops`].
//!
//! Every op but `asset.add` and `asset.update` passes unchanged, so ops a plugin stamped with
//! schema 2 to 8 keep applying. An `asset.add` or `asset.update` is refused:
//! `SCHEMA_VERSION {expected: 9, actual: 8, opIndex, op, reason: "assetLocation"}`. A pure step
//! cannot make a root or an `fp2` fingerprint from an absolute path, and the `legacy` root it
//! could write is refused from clients anyway.

use serde_json::{Value, json};

use crate::error::CoreError;

pub(crate) fn run(ops: Value) -> Result<Value, CoreError> {
    let refused = ops
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .find_map(|(i, op)| {
            let name = op.get("op").and_then(Value::as_str)?;
            matches!(name, "asset.add" | "asset.update").then(|| (i, name.to_string()))
        });
    if let Some((index, name)) = refused {
        return Err(CoreError::new(
            "SCHEMA_VERSION",
            format!(
                "op {index} ({name}) of model schema 8 names its file by path; schema 9 names it by location"
            ),
        )
        .with_details(json!({
            "expected": 9, "actual": 8, "opIndex": index, "op": name, "reason": "assetLocation",
        }))
        .with_fix("probe the file again and send the schema-9 shape"));
    }
    Ok(ops)
}
