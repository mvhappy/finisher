//! Snapshot step v8 → v9 (arch D40, plan arch-schema9 Task 8). **Frozen**: pinned by
//! `tests/upgrade_golden_v8.rs`; it never changes once it ships, whatever later models look
//! like.
//!
//! Each `assets.<id>` loses `path` and gains
//! `location: {"root": {"kind": "legacy"}, "path": <the string>}`, the string kept verbatim
//! (absolute or relative, as schema 8 stored it). `fingerprint` stays as it is (`fp1:…`) and no
//! `contentHash` is made. Nothing else changes; the runner stamps `schemaVersion: 9`. No path
//! is interpreted and no root guessed: the step cannot know the project folder (D5).

use serde_json::{Value, json};

use crate::error::CoreError;

pub(crate) fn run(mut v: Value) -> Result<Value, CoreError> {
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
