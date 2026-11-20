//! Upcasters (sub-project 4 spec §3.2): old records and snapshots are upgraded in memory, on
//! read, by pure one-step converters on `serde_json::Value`, so old Rust types need not be
//! kept. A step must not change ids, timestamps or bindings.
//!
//! Schema version 1 is the first. Version 2 (plan 4C) has a snapshot step
//! ([`snapshot_v1`]) and a record step ([`record_v1`]), both frozen. Version 3 (stable
//! keyframe ids, spec §5.12) has [`snapshot_v2`] and [`record_v2`], frozen too. Version 4
//! (a graphic's `sourceIn`, the audio fade offsets; spec §5.13) has [`snapshot_v3`] and
//! [`record_v3`], frozen identities: the new fields default to 0 and are omitted at 0, so every
//! v3 value is a valid v4 value, and the bump only makes older readers refuse v4 values
//! (`NEWER_FORMAT`) rather than drop the new fields. Version 5 (`VideoInfo` display, rotation
//! and pixel aspect, and `asset.reprobe`; sub-project 6 spec §6.3) has [`snapshot_v4`] and
//! [`record_v4`], frozen identities on the same terms (absent means unknown). Version 6 (the
//! audio effect kinds; plan 6C Task 5) has [`snapshot_v5`] and [`record_v5`], frozen
//! identities: the registry grows, the model's shape does not. Version 7 (`matte` assets, the
//! `fit` item parameter, `CaptionStyle.animation`; plan 6D Task 4) has [`snapshot_v6`] and
//! [`record_v6`], frozen identities: each new field is absent at its default. Version 8 (the
//! `asset.update` op; plan 7G Task 9) has [`snapshot_v7`] and [`record_v7`], frozen identities:
//! a new op kind, and no model field. Adding version
//! `n + 1` means bumping `SCHEMA_VERSION` and appending a `Step { from: n, .. }` to each
//! table, with a golden test (frozen old shape in, expected new shape out).
//!
//! Stored diffs (`txs.diff`) are not versioned themselves: [`upcast_diff`] reads their shape
//! (plan 4C Decision 5, [`diff_v1`]).

pub mod client_ops;
mod diff_v1;
mod record_v1;
mod record_v2;
mod record_v3;
mod record_v4;
mod record_v5;
mod record_v6;
mod record_v7;
mod snapshot_v1;
mod snapshot_v2;
mod snapshot_v3;
mod snapshot_v4;
mod snapshot_v5;
mod snapshot_v6;
mod snapshot_v7;

use serde_json::{Value, json};

use crate::error::CoreError;
use crate::model::{Project, SCHEMA_VERSION};
use crate::record::{Record, RecordKind, decode_record, invalid_format};
use crate::tx::Diff;

/// Converts a value at schema version `from` to `from + 1`. The runner stamps the new version.
pub(crate) struct Step {
    pub(crate) from: u32,
    pub(crate) run: fn(Value) -> Result<Value, CoreError>,
}

const RECORD_STEPS: &[Step] = &[
    Step {
        from: 1,
        run: record_v1::run,
    },
    Step {
        from: 2,
        run: record_v2::run,
    },
    Step {
        from: 3,
        run: record_v3::run,
    },
    Step {
        from: 4,
        run: record_v4::run,
    },
    Step {
        from: 5,
        run: record_v5::run,
    },
    Step {
        from: 6,
        run: record_v6::run,
    },
    Step {
        from: 7,
        run: record_v7::run,
    },
];
const SNAPSHOT_STEPS: &[Step] = &[
    Step {
        from: 1,
        run: snapshot_v1::run,
    },
    Step {
        from: 2,
        run: snapshot_v2::run,
    },
    Step {
        from: 3,
        run: snapshot_v3::run,
    },
    Step {
        from: 4,
        run: snapshot_v4::run,
    },
    Step {
        from: 5,
        run: snapshot_v5::run,
    },
    Step {
        from: 6,
        run: snapshot_v6::run,
    },
    Step {
        from: 7,
        run: snapshot_v7::run,
    },
];

/// The schema versions `n` whose step to `n + 1` is an identity for a *client* transaction:
/// every client tx valid at `n` is valid, with the same meaning, at `n + 1` (CORE-3). 1 → 2 is
/// not (`ops::normalize` upgrades it); 2 → 3 is, for clients (a client's keyframe ops keep
/// their time form, spec §5.12), though the stored record step is not; 3 → 4 through 7 → 8 are
/// identities for records and snapshots too (the module docs). A bump adds its `from` here, or
/// leaves it out when the step changes what a client tx means (then such a tx is
/// `SCHEMA_VERSION`, as is any version above the current one).
const CLIENT_TX_IDENTITY_FROM: &[u32] = &[2, 3, 4, 5, 6, 7];

/// Whether a client tx at `version` is accepted as one at `SCHEMA_VERSION`: it is older and
/// every step from it up is declared an identity ([`CLIENT_TX_IDENTITY_FROM`]). A plugin's ops
/// stamped with an older schema are accepted by the same rule (audit PLUG-1).
pub fn client_tx_upgrades(version: u32) -> bool {
    version < SCHEMA_VERSION
        && (version..SCHEMA_VERSION).all(|v| CLIENT_TX_IDENTITY_FROM.contains(&v))
}

/// A record value of any known schema version, upgraded to `SCHEMA_VERSION`. Upgrading also
/// stamps `intent.schemaVersion`, which follows the record's. Above `SCHEMA_VERSION`, or an
/// unknown string `kind`, is `NEWER_FORMAT`; an older version with no step is `SCHEMA_VERSION`;
/// a value that is not a record, or whose kind fields do not match its kind
/// ([`Record::link`]), is `INVALID_FORMAT`.
pub fn upcast_record(v: Value) -> Result<Record, CoreError> {
    let v = upcast(v, RECORD_STEPS, SCHEMA_VERSION, "record")?;
    // An unknown kind was written by a newer Finisher; a non-string kind is damage.
    if let Some(kind @ Value::String(name)) = v.get("kind")
        && serde_json::from_value::<RecordKind>(kind.clone()).is_err()
    {
        return Err(CoreError::new(
            "NEWER_FORMAT",
            format!("record kind {name:?} is not known to this Finisher"),
        )
        .with_details(json!({ "kind": "record", "recordKind": name }))
        .with_fix("update Finisher to open this project"));
    }
    let record = decode_record(v)?;
    // The kind fields must match the kind (`INVALID_FORMAT`).
    record.link()?;
    Ok(record)
}

/// A snapshot (model state) value of any known schema version, upgraded to `SCHEMA_VERSION`.
/// Errors as [`upcast_record`].
pub fn upcast_snapshot(v: Value) -> Result<Project, CoreError> {
    let v = upcast(v, SNAPSHOT_STEPS, SCHEMA_VERSION, "snapshot")?;
    serde_json::from_value(v).map_err(|e| invalid_format("snapshot", e))
}

/// A stored diff in the current shape. A v1-shaped diff (no entry has `op`) of a record whose
/// raw v1 ops are `v1_ops` (its `intent.ops` as stored) is upgraded ([`diff_v1`]); a v2 diff
/// is returned unchanged, and an empty one reads the same in both shapes. A diff where some
/// entries have `op` and some do not, or that does not match `v1_ops`, is `INVALID_FORMAT`.
pub fn upcast_diff(diff: Value, v1_ops: &[Value]) -> Result<Diff, CoreError> {
    let entries = ["changes", "shifts"]
        .iter()
        .filter_map(|k| diff.get(k).and_then(Value::as_array))
        .flatten();
    let (mut with, mut without) = (0, 0);
    for e in entries {
        if e.get("op").is_some() {
            with += 1;
        } else {
            without += 1;
        }
    }
    let diff = match (with, without) {
        (_, 0) => diff,
        (0, _) => diff_v1::run(diff, v1_ops)?,
        _ => {
            return Err(invalid_format(
                "diff",
                "some entries name their op and some do not",
            ));
        }
    };
    serde_json::from_value(diff).map_err(|e| invalid_format("diff", e))
}

/// Runs `steps` in order from `v`'s `schemaVersion` up to `target`.
pub(crate) fn upcast(
    mut v: Value,
    steps: &[Step],
    target: u32,
    what: &str,
) -> Result<Value, CoreError> {
    let mut version = schema_version(&v, what)?;
    if version > target {
        return Err(CoreError::new(
            "NEWER_FORMAT",
            format!("the {what} has schema version {version}; this Finisher reads up to {target}"),
        )
        .with_details(json!({ "kind": what, "schemaVersion": version, "supported": target }))
        .with_fix("update Finisher to open this project"));
    }
    while version < target {
        let Some(step) = steps.iter().find(|s| s.from == version) else {
            return Err(CoreError::new(
                "SCHEMA_VERSION",
                format!("no upgrade from {what} schema version {version}"),
            )
            .with_details(json!({ "kind": what, "schemaVersion": version, "supported": target })));
        };
        v = (step.run)(v)?;
        version += 1;
        stamp(&mut v, version);
    }
    Ok(v)
}

fn schema_version(v: &Value, what: &str) -> Result<u32, CoreError> {
    v.get("schemaVersion")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| invalid_format(what, "schemaVersion is missing or not a version number"))
}

fn stamp(v: &mut Value, version: u32) {
    if let Value::Object(map) = v {
        map.insert("schemaVersion".into(), json!(version));
        if let Some(Value::Object(intent)) = map.get_mut("intent") {
            intent.insert("schemaVersion".into(), json!(version));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A schema bump decides whether its step is an identity for client txs: the table names
    /// every step from 2 up but the new one, which fails here until it is added (or this test
    /// is changed to leave it out on purpose).
    #[test]
    fn client_identity_table_decides_every_step() {
        assert_eq!(
            CLIENT_TX_IDENTITY_FROM,
            (2..SCHEMA_VERSION).collect::<Vec<_>>().as_slice()
        );
        assert!(!client_tx_upgrades(1) && !client_tx_upgrades(SCHEMA_VERSION));
        assert!(!client_tx_upgrades(SCHEMA_VERSION + 1) && client_tx_upgrades(2));
    }

    /// Synthetic v0 → v1: v0 called `author` `actor` and stored `committedAt` in seconds.
    fn v0_to_v1(mut v: Value) -> Result<Value, CoreError> {
        let map = v
            .as_object_mut()
            .ok_or_else(|| invalid_format("record", "not an object"))?;
        if let Some(actor) = map.remove("actor") {
            map.insert("author".into(), actor);
        }
        if let Some(s) = map.get("committedAt").and_then(Value::as_i64) {
            map.insert("committedAt".into(), json!(s * 1000));
        }
        Ok(v)
    }

    /// Synthetic v1 → v2: adds a `note`.
    fn v1_to_v2(mut v: Value) -> Result<Value, CoreError> {
        assert_eq!(v["schemaVersion"], 1, "v1 → v2 runs after v0 → v1");
        v["note"] = json!("added in v2");
        Ok(v)
    }

    const STEPS: &[Step] = &[
        Step {
            from: 1,
            run: v1_to_v2,
        },
        Step {
            from: 0,
            run: v0_to_v1,
        },
    ];

    fn golden_v0() -> Value {
        json!({
            "txId": "01JC0000000000000000000001", "seq": 1, "kind": "edit", "schemaVersion": 0,
            "parentHash": null, "actor": "fixture", "committedAt": 1_700_000_000,
            "intent": { "txId": "01JC0000000000000000000001", "author": "fixture",
                        "branch": "main", "baseRev": 0, "schemaVersion": 0,
                        "ops": [{ "op": "clip.delete", "clip": "c1" }] },
            "resolved": [{ "op": "clip.delete", "clip": "c1" }],
            "inverse": [], "bindings": {}
        })
    }

    #[test]
    fn upcast_chain_runs_steps_in_order() {
        let out = upcast(golden_v0(), STEPS, 2, "record").unwrap();
        let mut expected = golden_v0();
        let map = expected.as_object_mut().unwrap();
        map.remove("actor");
        map.insert("author".into(), json!("fixture"));
        map.insert("committedAt".into(), json!(1_700_000_000_000_i64));
        map.insert("schemaVersion".into(), json!(2));
        map.insert("note".into(), json!("added in v2"));
        expected["intent"]["schemaVersion"] = json!(2);
        assert_eq!(out, expected);
    }

    #[test]
    fn upcast_to_v1_decodes_as_a_record() {
        let out = upcast(golden_v0(), STEPS, 1, "record").unwrap();
        let record = decode_record(out).unwrap();
        assert_eq!(record.author, "fixture");
        assert_eq!(record.committed_at, 1_700_000_000_000);
        assert_eq!(
            (record.schema_version, record.intent.schema_version),
            (1, 1)
        );
    }

    /// Spec §5.13: a record that sets a fade offset (`param.set audio.fadeInOffset`, a path
    /// schema 3 does not have) is stamped schema 4 or later, and a schema-3 reader (the same runner with
    /// target 3) refuses it with `NEWER_FORMAT` instead of reading it.
    #[test]
    fn older_reader_refuses_v4_fields() {
        let ops = json!([{ "op": "param.set", "item": "c1", "path": "audio.fadeInOffset",
                           "value": "2" }]);
        let mut v = golden_v0();
        v["schemaVersion"] = json!(SCHEMA_VERSION);
        v["author"] = json!("fixture");
        v["committedAt"] = json!(1_700_000_000_000_i64);
        v["intent"]["schemaVersion"] = json!(SCHEMA_VERSION);
        v["intent"]["ops"] = ops.clone();
        v["resolved"] = ops;
        v.as_object_mut().unwrap().remove("actor");
        let record = upcast_record(v.clone()).unwrap();
        assert_eq!(record.schema_version, SCHEMA_VERSION);
        let e = upcast(v, RECORD_STEPS, 3, "record").unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["schemaVersion"]),
            ("NEWER_FORMAT", &json!(SCHEMA_VERSION))
        );
    }

    /// 6B-1 Task 11: a record holding `asset.reprobe` is stamped schema 5 or later, and a schema-4
    /// reader (the same runner with target 4, as review batch J shipped it) refuses it with
    /// `NEWER_FORMAT` instead of reading it without the op's fields.
    #[test]
    fn older_reader_refuses_reprobe_op() {
        let ops = json!([{ "op": "asset.reprobe", "asset": "a1",
            "video": { "width": 1920, "height": 1080, "rate": "30", "rotation": 90,
                       "display": { "width": 1080, "height": 1920 }, "pixelAspect": "1" } }]);
        let mut v = golden_v0();
        v["schemaVersion"] = json!(SCHEMA_VERSION);
        v["author"] = json!("fixture");
        v["committedAt"] = json!(1_700_000_000_000_i64);
        v["intent"]["schemaVersion"] = json!(SCHEMA_VERSION);
        v["intent"]["ops"] = ops.clone();
        v["resolved"] = ops;
        v.as_object_mut().unwrap().remove("actor");
        let record = upcast_record(v.clone()).unwrap();
        assert_eq!(record.schema_version, SCHEMA_VERSION);
        assert_eq!(record.resolved[0].name(), "asset.reprobe");
        let e = upcast(v, RECORD_STEPS, 4, "record").unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["schemaVersion"]),
            ("NEWER_FORMAT", &json!(SCHEMA_VERSION))
        );
    }

    /// Plan 6C Task 5: a record holding an audio effect is stamped schema 6, and a schema-5
    /// reader (the same runner with target 5, as 6B-1 shipped it) refuses it with
    /// `NEWER_FORMAT` instead of reading the compressor as an unknown kind.
    #[test]
    fn older_schema_refused_by_older_reader() {
        let ops = json!([{ "op": "effect.add", "item": "c2", "id": "fx1", "kind": "compressor",
                           "params": { "ratio": 8.0 } }]);
        let mut v = golden_v0();
        v["schemaVersion"] = json!(SCHEMA_VERSION);
        v["author"] = json!("fixture");
        v["committedAt"] = json!(1_700_000_000_000_i64);
        v["intent"]["schemaVersion"] = json!(SCHEMA_VERSION);
        v["intent"]["ops"] = ops.clone();
        v["resolved"] = ops;
        v.as_object_mut().unwrap().remove("actor");
        let record = upcast_record(v.clone()).unwrap();
        assert_eq!(record.schema_version, SCHEMA_VERSION);
        assert_eq!(record.resolved[0].name(), "effect.add");
        let e = upcast(v, RECORD_STEPS, 5, "record").unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["schemaVersion"]),
            ("NEWER_FORMAT", &json!(SCHEMA_VERSION))
        );
    }

    /// Plan 6D Task 4: a record setting `fit` (a path schema 6 does not have) and a style's
    /// `animation` is stamped schema 7, and a schema-6 reader (the same runner with target 6,
    /// as 6C shipped it) refuses it with `NEWER_FORMAT` instead of reading it.
    #[test]
    fn newer_format_refused_by_older_reader() {
        let ops = json!([
            { "op": "param.set", "item": "c1", "path": "fit", "value": "cover" },
            { "op": "style.set", "style": "st1", "path": "animation", "value": "pop" },
            { "op": "param.set", "item": "c1", "path": "frameBlend", "value": "blend" }
        ]);
        let mut v = golden_v0();
        v["schemaVersion"] = json!(SCHEMA_VERSION);
        v["author"] = json!("fixture");
        v["committedAt"] = json!(1_700_000_000_000_i64);
        v["intent"]["schemaVersion"] = json!(SCHEMA_VERSION);
        v["intent"]["ops"] = ops.clone();
        v["resolved"] = ops;
        v.as_object_mut().unwrap().remove("actor");
        let record = upcast_record(v.clone()).unwrap();
        assert_eq!(record.schema_version, SCHEMA_VERSION);
        let e = upcast(v, RECORD_STEPS, 6, "record").unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["schemaVersion"]),
            ("NEWER_FORMAT", &json!(SCHEMA_VERSION))
        );
    }

    /// Plan 7G Task 9: a record holding `asset.update` is stamped schema 8 (or later), and a
    /// schema-7 reader (the same runner with target 7, as 6D shipped it) refuses it with
    /// `NEWER_FORMAT` instead of failing on an unknown op.
    #[test]
    fn older_reader_refuses_asset_update() {
        let ops = json!([{ "op": "asset.update", "id": "a1", "kind": "media", "path": "media/v2.mov",
                           "fingerprint": "fp2", "duration": "10",
                           "video": { "width": 1280, "height": 720, "rate": "25" } }]);
        let mut v = golden_v0();
        v["schemaVersion"] = json!(SCHEMA_VERSION);
        v["author"] = json!("fixture");
        v["committedAt"] = json!(1_700_000_000_000_i64);
        v["intent"]["schemaVersion"] = json!(SCHEMA_VERSION);
        v["intent"]["ops"] = ops.clone();
        v["resolved"] = ops;
        v.as_object_mut().unwrap().remove("actor");
        let record = upcast_record(v.clone()).unwrap();
        assert_eq!(SCHEMA_VERSION, 8);
        assert_eq!(record.resolved[0].name(), "asset.update");
        let e = upcast(v, RECORD_STEPS, 7, "record").unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["schemaVersion"]),
            ("NEWER_FORMAT", &json!(8))
        );
    }

    #[test]
    fn a_missing_step_is_refused() {
        let e = upcast(golden_v0(), &STEPS[..1], 2, "record").unwrap_err();
        assert_eq!(e.code, "SCHEMA_VERSION");
    }
}
