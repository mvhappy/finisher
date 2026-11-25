//! The floor a reader needs (arch D39): written beside a value's version, read when the value
//! is newer than this code, and the one `NEWER_FORMAT` error for such a value.
//!
//! A writer stamps the floor ([`floor_for`]) as `minSchemaVersion` on a record
//! ([`RECORD_FLOOR_KEY`]) and `minModelSchemaVersion` on a snapshot ([`SNAPSHOT_FLOOR_KEY`]: a
//! DB snapshot row's JSON, a `.fsnap` header), omitted when it equals the version. A reader
//! meeting a value above its own version reads the floor (absent: the version): above the
//! reader the newer step was breaking, at or below it additive. Either way the value is
//! "update needed", never damage: damage codes are for values at or below this version.

use serde_json::{Value, json};

use super::MIN_READER_SCHEMA;
use crate::error::CoreError;
use crate::model::{Project, SCHEMA_VERSION};

/// A record's floor key.
pub const RECORD_FLOOR_KEY: &str = "minSchemaVersion";
/// A snapshot's floor key, in a DB snapshot row's JSON (a `.fsnap` carries it in its header).
pub const SNAPSHOT_FLOOR_KEY: &str = "minModelSchemaVersion";

/// The floor to write beside a value this code writes at `version`: `None` (omitted) when it
/// equals the version, which it does for every version but the current one after an additive
/// step.
pub fn floor_for(version: u32) -> Option<u32> {
    (version == SCHEMA_VERSION && MIN_READER_SCHEMA < version).then_some(MIN_READER_SCHEMA)
}

/// The floor served beside a record stored at `version` with floor `stored` (#637): a record
/// above this code is served as stored, so with its stored floor (omitted: the version); one
/// at or below it is served decoded, upcast to this version (`intent.schemaVersion` too), so
/// with the floor this code writes beside a value of this version ([`floor_for`]).
pub fn served_floor(version: u32, stored: Option<u32>) -> Option<u32> {
    if version > SCHEMA_VERSION {
        stored
    } else {
        floor_for(SCHEMA_VERSION)
    }
}

/// `project` as a snapshot carries it (arch D39, #637, #730): its JSON with the reader floor under
/// [`SNAPSHOT_FLOOR_KEY`] when it is below the version ([`floor_for`]), omitted otherwise. The
/// one marking of a stored snapshot row, of the project `snapshot.get` serves and of the
/// `project.snapshot` a plugin host (real or `fin-plugin-test`'s fake) serves, so none drift.
pub fn served_project(project: &Project) -> serde_json::Result<Value> {
    let mut v = serde_json::to_value(project)?;
    if let (Some(floor), Value::Object(map)) = (floor_for(project.schema_version), &mut v) {
        map.insert(SNAPSHOT_FLOOR_KEY.into(), floor.into());
    }
    Ok(v)
}

/// The floor `v` (a record or snapshot at `version`) names under `key`; the version itself
/// when it names none.
pub(crate) fn read_floor(v: &Value, key: &str, version: u32) -> u32 {
    v.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(version)
}

/// `NEWER_FORMAT` for a `what` (`record`, `snapshot`) at `version` with floor `floor`, which a
/// reader of `supported` meets: `class` `breaking` when the floor is above the reader,
/// `additive` otherwise (plan arch-schema9 Task 3 reads such a value tolerantly).
pub fn newer_format(what: &str, version: u32, floor: u32, supported: u32) -> CoreError {
    let class = if floor > supported {
        "breaking"
    } else {
        "additive"
    };
    CoreError::new(
        "NEWER_FORMAT",
        format!("the {what} was written by Finisher model {version}; this Finisher reads up to {supported}"),
    )
    .with_details(json!({ "kind": what, "schemaVersion": version, "minSchemaVersion": floor,
                          "supported": supported, "class": class }))
    .with_fix("update Finisher to open this project")
}
