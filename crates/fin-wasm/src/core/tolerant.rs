//! The client's read of an `ops.subscribe` item one model step newer than this build (arch
//! D39, #317), as fin-core's [`fin_core::upgrade::read_record`] reads a stored record: an item
//! whose floor (`minSchemaVersion`, beside `rev`) this build meets is read, not refused.
//!
//! - Each op of `tx.ops` decodes on its own; one that does not (an unknown op, an unknown enum
//!   member) is dropped and its stored index kept, for [`fin_core::apply_committed_tolerant`].
//! - The envelope decodes with unknown keys ignored; the diff is read as
//!   [`fin_core::upgrade::read_diff`] reads one (derived data, never refused).
//! - `unread`: whether decoding ignored a key anywhere in the item but its diff (a member of a
//!   known op this build does not know is one). The session is read-only once it left anything
//!   out ([`crate::core::session::Session::writable`]).
//!
//! An item at or below this build's version never comes here: it reads strictly.

use fin_core::upgrade::{RECORD_FLOOR_KEY, newer_format, read_diff};
use fin_core::{CommittedTx, CoreError, Diff, Op, SCHEMA_VERSION};
use serde_json::Value;

/// An item read past what this build knows.
pub(crate) struct Read {
    pub(crate) committed: CommittedTx,
    /// The stored indices of the ops that did not decode, ascending.
    pub(crate) dropped: Vec<usize>,
    /// Whether decoding ignored a key (module docs).
    pub(crate) unread: bool,
    /// The item's schema version.
    pub(crate) version: u32,
}

fn as_u32(v: Option<&Value>) -> Option<u32> {
    v.and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

/// The item's version when it is above this build's (else `None`); `NEWER_FORMAT`
/// `class: "breaking"` when its floor (absent: its version) is above this build too.
pub(crate) fn newer(item: &Value) -> Result<Option<u32>, CoreError> {
    let Some(version) = as_u32(item.pointer("/tx/schemaVersion")).filter(|&v| v > SCHEMA_VERSION)
    else {
        return Ok(None);
    };
    let floor = as_u32(item.get(RECORD_FLOOR_KEY)).unwrap_or(version);
    if floor > SCHEMA_VERSION {
        return Err(newer_format("record", version, floor, SCHEMA_VERSION));
    }
    Ok(Some(version))
}

/// Whether `item`'s `tx.schemaVersion` is below this build's: an older server's record, upcast
/// before it replays (#720).
pub(crate) fn older(item: &Value) -> bool {
    as_u32(item.pointer("/tx/schemaVersion")).is_some_and(|v| v < SCHEMA_VERSION)
}

/// Reads `item` (above this build, its floor met: [`newer`]). `NEWER_FORMAT` `class:
/// "additive"` when even the lenient decode fails.
pub(crate) fn read(mut item: Value, version: u32) -> Result<Read, CoreError> {
    let cannot = || newer_format("record", version, SCHEMA_VERSION, SCHEMA_VERSION);
    let obj = item.as_object_mut().ok_or_else(cannot)?;
    obj.remove(RECORD_FLOOR_KEY);
    let diff = obj.remove("diff").map(read_diff).unwrap_or_default();
    let mut dropped = Vec::new();
    if let Some(Value::Array(ops)) = item.pointer_mut("/tx/ops") {
        let mut i = 0;
        ops.retain(|op| {
            let keep = serde_json::from_value::<Op>(op.clone()).is_ok();
            if !keep {
                dropped.push(i);
            }
            i += 1;
            keep
        });
    }
    let empty = serde_json::to_value(Diff::default()).map_err(|_| cannot())?;
    let mut committed: CommittedTx =
        serde_json::from_value(with_diff(item.clone(), &empty)).map_err(|_| cannot())?;
    let decoded = serde_json::to_value(&committed).map_err(|_| cannot())?;
    let unread = unread(&item, &decoded);
    committed.diff = diff;
    Ok(Read {
        committed,
        dropped,
        unread,
        version,
    })
}

fn with_diff(mut v: Value, diff: &Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.insert("diff".into(), diff.clone());
    }
    v
}

/// Whether `input` (the item without its diff) holds a key `decoded` (its decoded value,
/// re-encoded) does not. Lists are compared item by item.
fn unread(input: &Value, decoded: &Value) -> bool {
    match (input, decoded) {
        (Value::Object(a), Value::Object(b)) => a.iter().any(|(k, v)| match b.get(k) {
            None => !v.is_null(),
            Some(w) => unread(v, w),
        }),
        (Value::Array(a), Value::Array(b)) => a.iter().zip(b).any(|(v, w)| unread(v, w)),
        _ => false,
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use serde_json::json;

    use super::*;

    /// A newer item's diff is read entry by entry: one of a kind this build does not know is
    /// left out, and the entries around it are kept in their order.
    #[test]
    fn a_diff_entry_of_an_unknown_kind_is_left_out_and_the_rest_kept() {
        let next = SCHEMA_VERSION + 1;
        let item = json!({
            "rev": 1,
            RECORD_FLOOR_KEY: SCHEMA_VERSION,
            "tx": { "txId": "n1", "author": "other", "branch": "main", "baseRev": 0,
                    "schemaVersion": next, "ops": [] },
            "bindings": {},
            "diff": { "changes": [
                { "kind": "marker", "id": "m1", "change": "added", "op": 0 },
                { "kind": "hologram", "id": "x1", "change": "added", "op": 0 },
                { "kind": "marker", "id": "m2", "change": "added", "op": 0 } ], "shifts": [] },
        });
        let read = read(item, next).unwrap_or_else(|e| panic!("{e:?}"));
        let kept: Vec<&str> = read
            .committed
            .diff
            .changes
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(kept, ["m1", "m2"]);
    }
}
