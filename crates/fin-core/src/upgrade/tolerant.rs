//! Readers keep what they do not know (arch D39, plan arch-schema9 Task 3): a record or
//! snapshot above this code's version whose floor (`minSchemaVersion`,
//! `minModelSchemaVersion`) it meets is read, not refused.
//!
//! Preservation is by bytes: stored records are never re-encoded, and a branch whose reader
//! met something it does not know writes no state-derived output past that point (the store's
//! partial mark). So no model type carries unknown members.
//!
//! - **Records** ([`read_record`]): each op of `intent.ops`, `resolved` and `inverse` decodes
//!   on its own and one that does not (an unknown op, an unknown enum member) is dropped; the
//!   envelope decodes with unknown keys ignored, and the keys ignored are counted by the strict
//!   walk in its counting mode (`strict::count_unread`). Ops are then replayed with
//!   [`crate::apply_committed_tolerant`].
//! - **Snapshots** ([`read_snapshot`]): decoded with unknown keys ignored and stamped this
//!   version; whether anything was ignored is returned. One that does not decode (an unknown
//!   enum member) stays `NEWER_FORMAT`: the store passes it over for an older one.
//!
//! A value at or below this version reads strictly ([`super::upcast_record`],
//! [`super::upcast_snapshot`]); new input (a client's tx) is never read here (plan point 7).

use serde::Serialize;
use serde_json::Value;

use super::floor::read_floor;
use super::{RECORD_FLOOR_KEY, SNAPSHOT_FLOOR_KEY, newer_format, upcast_record, upcast_snapshot};
use crate::error::CoreError;
use crate::model::{Project, SCHEMA_VERSION};
use crate::ops::Op;
use crate::record::{Record, decode_record};
use crate::strict::count_unread;
use crate::tx::Diff;

/// What the tolerant read of one record left out: `skipped_ops` of its intent (that did not
/// decode, or, counted by the caller, did not apply) and `ignored_keys` anywhere in its
/// envelope or intent. Present only when either is non-zero.
///
/// `dropped`: where the ops that did not decode sat in the stored `intent.ops`, ascending.
/// The tolerant replay names each op it applies by its stored index
/// ([`crate::apply_committed_tolerant`]), so a diff it computes is the newer writer's,
/// less the entries of the ops it dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Partial {
    pub seq: u64,
    pub schema_version: u32,
    pub skipped_ops: usize,
    pub ignored_keys: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<usize>,
}

fn version(v: &Value) -> Option<u32> {
    v.get("schemaVersion")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

/// Whether `v` (at a version above this code's) names a floor this code meets.
fn readable(v: &Value, key: &str) -> Option<u32> {
    let version = version(v)?;
    (version > SCHEMA_VERSION && read_floor(v, key, version) <= SCHEMA_VERSION).then_some(version)
}

/// A stored record of any version this code reads: [`upcast_record`] at or below this
/// version; above it with a floor this code meets, the tolerant read (module docs), with the
/// [`Partial`] it made when it left anything out. A floor above this code, an unknown record
/// kind, or a newer envelope that does not decode even leniently is `NEWER_FORMAT`.
pub fn read_record(v: Value) -> Result<(Record, Option<Partial>), CoreError> {
    let Some(version) = readable(&v, RECORD_FLOOR_KEY) else {
        return upcast_record(v).map(|r| (r, None));
    };
    super::known_kind(&v)?;
    let cannot = || {
        newer_format(
            "record",
            version,
            read_floor(&v, RECORD_FLOOR_KEY, version),
            SCHEMA_VERSION,
        )
    };
    let mut doc = v.clone();
    let dropped = keep_ops(doc.pointer_mut("/intent/ops"));
    let skipped_ops = dropped.len();
    keep_ops(doc.get_mut("resolved"));
    keep_ops(doc.get_mut("inverse"));
    // Placements are ignored by replay: ones this code cannot read are dropped, not refused.
    let mut ignored_keys = 0;
    let record = match decode_record(doc.clone()) {
        Ok(r) => r,
        Err(_) => {
            let removed = doc.as_object_mut().and_then(|m| m.remove("placements"));
            ignored_keys += usize::from(removed.is_some());
            decode_record(doc.clone()).map_err(|_| cannot())?
        }
    };
    record.link().map_err(|_| cannot())?;
    let decoded = serde_json::to_value(&record).map_err(|_| cannot())?;
    // Keys inside `resolved` and `inverse` repeat the intent's: counted once, there.
    ignored_keys += count_unread::<Record>(&doc, &decoded, &["resolved", "inverse"]);
    let partial = (skipped_ops + ignored_keys > 0).then_some(Partial {
        seq: record.seq,
        schema_version: version,
        skipped_ops,
        ignored_keys,
        dropped,
    });
    Ok((record, partial))
}

/// Drops the ops of the list at `ops` that do not decode; the indices they had, ascending.
fn keep_ops(ops: Option<&mut Value>) -> Vec<usize> {
    let Some(Value::Array(ops)) = ops else {
        return Vec::new();
    };
    let dropped: Vec<usize> = (0..ops.len())
        .filter(|&i| serde_json::from_value::<Op>(ops[i].clone()).is_err())
        .collect();
    let mut i = 0;
    ops.retain(|_| {
        i += 1;
        dropped.binary_search(&(i - 1)).is_err()
    });
    dropped
}

/// A snapshot of any version this code reads, and whether reading it ignored anything:
/// [`upcast_snapshot`] at or below this version (never ignoring); above it with a floor this
/// code meets, decoded leniently and stamped this version. One that does not decode is
/// `NEWER_FORMAT` (`class: "additive"`), as is any snapshot whose floor is above this code
/// (`class: "breaking"`).
pub fn read_snapshot(v: Value) -> Result<(Project, bool), CoreError> {
    let Some(version) = readable(&v, SNAPSHOT_FLOOR_KEY) else {
        return upcast_snapshot(v).map(|p| (p, false));
    };
    let floor = read_floor(&v, SNAPSHOT_FLOOR_KEY, version);
    let cannot = || newer_format("snapshot", version, floor, SCHEMA_VERSION);
    let mut project: Project = serde_json::from_value(v.clone()).map_err(|_| cannot())?;
    let decoded = serde_json::to_value(&project).map_err(|_| cannot())?;
    let dropped = count_unread::<Project>(&v, &decoded, &[SNAPSHOT_FLOOR_KEY]) > 0;
    project.schema_version = SCHEMA_VERSION;
    Ok((project, dropped))
}

/// The stored diff of a record one model version up: [`super::upcast_diff`] when it reads,
/// else the entries of `changes` and `shifts` that decode on their own (a change of a kind
/// this code does not know is left out, never `INVALID_FORMAT`). A diff is derived data.
pub fn read_diff(diff: Value) -> Diff {
    if let Ok(d) = super::upcast_diff(diff.clone(), &[]) {
        return d;
    }
    let keep = |key: &str| -> Vec<Value> {
        diff.get(key)
            .and_then(Value::as_array)
            .map(|xs| xs.to_vec())
            .unwrap_or_default()
    };
    Diff {
        changes: keep("changes")
            .into_iter()
            .filter_map(|c| serde_json::from_value(c).ok())
            .collect(),
        shifts: keep("shifts")
            .into_iter()
            .filter_map(|c| serde_json::from_value(c).ok())
            .collect(),
    }
}

/// `diff`, in a newer record's stored op indices (what its writer stored, what the tolerant
/// replay computes), as its decoded intent indexes its ops: the entries of an op the read
/// dropped ([`Partial::dropped`]) are left out and the others renumbered, so a decoded tx's
/// diff and ops agree (`split_diff`).
pub fn decoded_diff(mut diff: Diff, dropped: &[usize]) -> Diff {
    if dropped.is_empty() {
        return diff;
    }
    let decoded = |op: &mut u32| -> bool {
        let i = usize::try_from(*op).unwrap_or(usize::MAX);
        if dropped.binary_search(&i).is_ok() {
            return false;
        }
        let before = dropped.partition_point(|&d| d < i);
        *op = u32::try_from(i - before).unwrap_or(u32::MAX);
        true
    };
    diff.changes.retain_mut(|c| decoded(&mut c.op));
    diff.shifts.retain_mut(|s| decoded(&mut s.op));
    diff
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::steps::{RECORD_STEPS, Step, StepClass, identity};
    use super::super::upcast;
    use super::*;

    /// Plan step 3.3 (core half): a record this code writes at its own version after an
    /// additive step is read by the newer reader through the identity step: the same value,
    /// stamped the newer version.
    #[test]
    fn a_newer_reader_upcasts_an_older_record_by_identity() {
        let mut steps: Vec<Step> = RECORD_STEPS
            .iter()
            .map(|s| Step {
                from: s.from,
                class: s.class,
                run: s.run,
            })
            .collect();
        steps.push(Step {
            from: SCHEMA_VERSION,
            class: StepClass::Additive,
            run: identity,
        });
        let v = json!({ "txId": "t1", "seq": 1, "kind": "edit", "schemaVersion": SCHEMA_VERSION,
            "parentHash": null, "author": "a", "committedAt": 1,
            "intent": { "txId": "t1", "author": "a", "branch": "main", "baseRev": 0,
                        "schemaVersion": SCHEMA_VERSION,
                        "ops": [{ "op": "marker.remove", "marker": "m1" }] },
            "resolved": [{ "op": "marker.remove", "marker": "m1" }], "inverse": [],
            "bindings": {} });
        let out = upcast(v.clone(), &steps, SCHEMA_VERSION + 1, "record").unwrap();
        let mut expected = v;
        expected["schemaVersion"] = json!(SCHEMA_VERSION + 1);
        expected["intent"]["schemaVersion"] = json!(SCHEMA_VERSION + 1);
        assert_eq!(out, expected);
    }
}
