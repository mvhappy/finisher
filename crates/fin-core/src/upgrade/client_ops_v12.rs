//! Client-op step v12 → v13 (#728, owner decision 2026-11-27). **Frozen**: pinned by the
//! goldens in [`super::client_ops`].
//!
//! Every op but `caption.merge` passes unchanged. A client's merge at 12 or below meant "keep
//! one side's source"; at 13 a merge drops it, and the internal `keepSource` that keeps the old
//! meaning is refused from clients, so the step refuses the op rather than change what the
//! client asked for: `SCHEMA_VERSION {expected: 13, actual: 12, opIndex, op: "caption.merge",
//! reason: "mergeSource"}`. The runner ([`super::client_ops::upcast_client_ops`]) puts the
//! tx's own stamp in `actual`.

use serde_json::{Value, json};

use crate::error::CoreError;

pub(crate) fn run(ops: Value) -> Result<Value, CoreError> {
    let refused = ops
        .as_array()
        .into_iter()
        .flatten()
        .position(|op| op.get("op").and_then(Value::as_str) == Some("caption.merge"));
    let Some(index) = refused else {
        return Ok(ops);
    };
    Err(CoreError::new(
        "SCHEMA_VERSION",
        format!(
            "op {index} (caption.merge) of model schema 12 keeps a source; at schema 13 a merged caption has none"
        ),
    )
    .with_details(json!({
        "expected": 13, "actual": 12, "opIndex": index, "op": "caption.merge",
        "reason": "mergeSource",
    }))
    .with_fix("send the transaction at schema 13: the merged caption will have no source"))
}
