//! Snapshot step v8 → v9 (arch D40, plan arch-schema9 Task 8). **Frozen**: pinned by
//! `tests/upgrade_golden_v8.rs`; it never changes once it ships, whatever later models look
//! like.
//!
//! Each `assets.<id>` loses `path` and gains
//! `location: {"root": {"kind": "legacy"}, "path": <the string>}`, the string kept verbatim
//! (absolute or relative, as schema 8 stored it). `fingerprint` stays as it is (`fp1:…`) and no
//! `contentHash` is made. Nothing else changes; the runner stamps `schemaVersion: 9`. No path
//! is interpreted and no root guessed: the step cannot know the project folder (D5).
//!
//! A snapshot labelled v8 that holds a member arch D47 added in 9 (a generator item, or a
//! transition with `params` or a kind other than `crossfade` and `dissolve`) was never written by
//! a v8 Finisher: `INVALID_FORMAT`, as `record_v8` refuses it in a record.

use serde_json::{Value, json};

use crate::error::CoreError;

pub(crate) fn run(mut v: Value) -> Result<Value, CoreError> {
    if super::record_v8::d47_member(&v) {
        return Err(CoreError::new(
            "INVALID_FORMAT",
            "a schema 8 snapshot holds a shape new in 9 (a generator item or a transition kind or params)",
        )
        .with_details(json!({ "kind": "snapshot", "schemaVersion": 8 })));
    }
    if let Some(Value::Object(assets)) = v.get_mut("assets") {
        for asset in assets.values_mut() {
            if let Value::Object(map) = asset
                && let Some(path) = map.remove("path")
            {
                map.insert(
                    "location".into(),
                    json!({ "root": { "kind": "legacy" }, "path": path }),
                );
            }
        }
    }
    Ok(v)
}
