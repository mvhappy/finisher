//! Client-op step v8 → v9 (arch D40, plan arch-schema9 Task 8 point 6; plugins-first-class
//! §3.14). **Frozen**: pinned by the goldens in [`super::client_ops`].
//!
//! Every op but `asset.add`, `asset.update` and `asset.hash` passes unchanged, so ops a plugin
//! stamped with schema 2 to 8 keep applying. An `asset.add` or `asset.update` is refused:
//! `SCHEMA_VERSION {expected: 9, actual: 8, opIndex, op, reason: "assetLocation"}`. A pure step
//! cannot make a root or an `fp2` fingerprint from an absolute path, and the `legacy` root it
//! could write is refused from clients anyway. An `asset.hash` is new in 9, so no schema-8
//! client wrote one: `SCHEMA_VERSION {…, reason: "newInSchema9"}`. The runner
//! ([`super::client_ops::upcast_client_ops`]) puts the tx's own stamp in `actual`.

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
            matches!(name, "asset.add" | "asset.update" | "asset.hash")
                .then(|| (i, name.to_string()))
        });
    let Some((index, name)) = refused else {
        return Ok(ops);
    };
    let (message, reason, fix) = if name == "asset.hash" {
        (
            format!(
                "op {index} (asset.hash) is new in model schema 9; a schema 8 client never wrote it"
            ),
            "newInSchema9",
            "send the transaction at schema 9",
        )
    } else {
        (
            format!(
                "op {index} ({name}) of model schema 8 names its file by path; schema 9 names it by location"
            ),
            "assetLocation",
            "probe the file again and send the schema-9 shape",
        )
    };
    Err(CoreError::new("SCHEMA_VERSION", message)
        .with_details(json!({
            "expected": 9, "actual": 8, "opIndex": index, "op": name, "reason": reason,
        }))
        .with_fix(fix))
}
