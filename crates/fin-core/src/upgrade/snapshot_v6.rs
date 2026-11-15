//! Snapshot step v6 → v7 (sub-project 6 spec §4.4, plan 6D Task 4). **Frozen**: pinned by
//! `tests/upgrade_golden.rs`; it never changes once it ships, whatever later models look like.
//!
//! Schema 7 adds the `matte` asset kind, the `fit` item field (absent = `contain`), the clip
//! field `frameBlend` (absent = `none`; plan 6D Task 4b) and `CaptionStyle.animation` (absent =
//! `none`), and reads a mask's `matte` as an asset id. Each
//! new field is omitted at its default, so a v6 project is a valid v7 project as it is: the step
//! is the identity, and the runner stamps `schemaVersion: 7`. An old free-string matte that
//! names no asset stays as it was (it renders `MATTE_MISSING` until relinked; plan 6D
//! Decision 2): no matte asset is guessed.

use serde_json::Value;

use crate::error::CoreError;

pub(crate) fn run(v: Value) -> Result<Value, CoreError> {
    Ok(v)
}
