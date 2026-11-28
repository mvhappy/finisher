//! Client-op step v13 → v14 (`item.relink`, plan 6E Task 28, owner decision OD2d). **Frozen**:
//! pinned by the goldens in [`super::client_ops`].
//!
//! Every op but `item.relink` passes unchanged. No client at 13 or below could write an
//! `item.relink` (new in 14), so a tx stamped below 14 that holds one is refused rather than
//! read as a 14 one: `SCHEMA_VERSION {expected: 14, actual: 13, opIndex, op: "item.relink",
//! reason: "newInSchema14"}`, as the step from 8 refuses an `asset.hash` (new in 9). The runner
//! ([`super::client_ops::upcast_client_ops`]) puts the tx's own stamp in `actual`.

use serde_json::{Value, json};

use crate::error::CoreError;

pub(crate) fn run(ops: Value) -> Result<Value, CoreError> {
    let refused = ops
        .as_array()
        .into_iter()
        .flatten()
        .position(|op| op.get("op").and_then(Value::as_str) == Some("item.relink"));
    let Some(index) = refused else {
        return Ok(ops);
    };
    Err(CoreError::new(
        "SCHEMA_VERSION",
        format!(
            "op {index} (item.relink) is new in model schema 14; a schema 13 client never wrote it"
        ),
    )
    .with_details(json!({
        "expected": 14, "actual": 13, "opIndex": index, "op": "item.relink",
        "reason": "newInSchema14",
    }))
    .with_fix("send the transaction at schema 14"))
}
