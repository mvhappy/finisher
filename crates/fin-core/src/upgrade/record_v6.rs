//! Record step v6 → v7 (sub-project 6 spec §4.4, plan 6D Task 4). **Frozen**: written on
//! `serde_json::Value` and pinned by `tests/upgrade_golden.rs`.
//!
//! Schema 7 adds the `matte` asset kind, the `fit` item parameter and the `animation` style
//! parameter, and no field a v6 op holds changes meaning: a v6 record is a valid v7 record as it
//! is, so the step is the identity, and the runner stamps `schemaVersion: 7` (and
//! `intent.schemaVersion`). The bump exists so an older reader refuses a v7 record
//! (`NEWER_FORMAT`) instead of failing on a `matte` asset or an unknown `fit` path.

use serde_json::Value;

use crate::error::CoreError;

pub(crate) fn run(v: Value) -> Result<Value, CoreError> {
    Ok(v)
}
