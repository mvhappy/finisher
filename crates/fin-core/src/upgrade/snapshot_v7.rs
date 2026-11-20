//! Snapshot step v7 → v8 (plan 7G Task 9, Decision 11). **Frozen**: pinned by
//! `tests/upgrade_golden.rs`; it never changes once it ships, whatever later models look like.
//!
//! Schema 8 adds the `asset.update` op and nothing to the model's shape: an updated asset is
//! an asset with other field values. So a v7 project is a valid v8 project as it is: the step
//! is the identity, and the runner stamps `schemaVersion: 8`.

use serde_json::Value;

use crate::error::CoreError;

pub(crate) fn run(v: Value) -> Result<Value, CoreError> {
    Ok(v)
}
