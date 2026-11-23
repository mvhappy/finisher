//! Arch D47 (#314, plan arch-vocabularies Task 3): the generator item kind rides the breaking
//! 8 → 9 step. A ripple insert of one, then its ripple remove, a ripple trim and a move each
//! change known items too, so an older reader that skipped them would show known items at
//! wrong times: a schema-8 reader refuses every such record as `NEWER_FORMAT {class:
//! "breaking"}` and never builds a partial state, while this code reads them in full. A
//! committed undo of a track removal (a `track.restore` holding the generator) is covered too.

mod common;

use common::memlog::MemLog;
use common::moves::move_to;
use common::*;
use fin_core::history::LogRec;
use fin_core::upgrade::{
    MIN_READER_SCHEMA, RECORD_FLOOR_KEY, StepClass, floor_for, newer_format, read_record,
    step_class,
};
use fin_core::{
    CoreError, DeleteMode, Edge, InsertMode, ItemDelete, Link, SCHEMA_VERSION, TrackRemove,
    encode_record,
};
use serde_json::{Value, json};

/// A schema-8 reader's answer to a stored record (the refusal `upgrade::upcast` makes with
/// target 8, plan arch-schema9 test 8.5): the record's version and floor, the floor absent
/// read as the version.
fn reader_at_8(v: &Value) -> CoreError {
    let version = v["schemaVersion"].as_u64().unwrap() as u32;
    let floor = v
        .get(RECORD_FLOOR_KEY)
        .and_then(Value::as_u64)
        .map_or(version, |f| f as u32);
    assert!(version > 8, "a schema-8 reader reads its own records");
    newer_format("record", version, floor, 8)
}

fn stored(rec: &LogRec) -> Value {
    serde_json::from_slice(&encode_record(&rec.record)).unwrap()
}

fn holds_generator(v: &Value) -> bool {
    match v {
        Value::Object(m) => {
            m.get("kind") == Some(&json!("generator")) && m.contains_key("generator")
                || m.values().any(holds_generator)
        }
        Value::Array(a) => a.iter().any(holds_generator),
        _ => false,
    }
}

/// Each record is refused by a schema-8 reader as breaking and read in full by this code.
fn breaking_for_8_whole_for_9(rec: &LogRec) {
    let v = stored(rec);
    assert!(
        v.get(RECORD_FLOOR_KEY).is_none(),
        "the floor is the version"
    );
    let e = reader_at_8(&v);
    assert_eq!(e.code, "NEWER_FORMAT");
    assert_eq!(
        e.details,
        json!({ "kind": "record", "schemaVersion": 9, "minSchemaVersion": 9, "supported": 8,
                "class": "breaking" }),
        "{}",
        rec.record.tx_id
    );
    let (read, partial) = read_record(v).unwrap();
    assert_eq!(partial, None, "{}: read in full", rec.record.tx_id);
    assert_eq!(read, rec.record);
}

#[test]
fn the_8_to_9_step_is_breaking_and_9_writes_no_lower_floor() {
    assert_eq!(SCHEMA_VERSION, 9);
    assert_eq!(step_class(8), Some(StepClass::Breaking));
    assert_eq!((MIN_READER_SCHEMA, floor_for(SCHEMA_VERSION)), (9, None));
}

#[test]
fn ripple_edits_of_a_generator_are_breaking_for_a_schema_8_reader() {
    let mut log = MemLog::new(with_clips(&[4, 4]));
    let insert = log.append_link(
        "main",
        "tx-gen",
        "ann",
        Link::Edit,
        vec![generator_insert(
            "$g",
            "t1",
            secs(0),
            secs(2),
            InsertMode::Ripple,
        )],
    );
    assert_eq!(
        starts(&log.state("main"), 0),
        vec![
            ("gen1".to_string(), secs(0)),
            ("c1".to_string(), secs(2)),
            ("c2".to_string(), secs(6)),
        ],
        "both clips moved by the generator's insert"
    );
    let trim = log.commit(
        "main",
        "tx-trim",
        "ann",
        vec![trim("gen1", Edge::End, secs(1))],
    );
    let moved = log.commit(
        "main",
        "tx-move",
        "ann",
        vec![move_to("gen1", "t1", secs(7), InsertMode::Ripple)],
    );
    let removed = log.commit(
        "main",
        "tx-remove",
        "ann",
        vec![
            ItemDelete {
                item: "gen1".into(),
                mode: DeleteMode::Ripple,
            }
            .into(),
        ],
    );
    let left: Vec<String> = starts(&log.state("main"), 0)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(left, ["c1", "c2"]);
    for rec in [&insert, &trim, &moved, &removed] {
        breaking_for_8_whole_for_9(rec);
    }
    assert!(holds_generator(&stored(&insert)));
    assert!(
        holds_generator(&stored(&removed)),
        "the remove's inverse restores it"
    );
}

#[test]
fn a_committed_undo_of_a_track_removal_holding_a_generator_is_breaking_for_8() {
    let mut p = with_clips(&[4]);
    p.timelines[0]
        .tracks
        .push(fin_core::Track::new("t3", fin_core::TrackKind::Video, "V2"));
    let mut log = MemLog::new(p);
    log.append_link(
        "main",
        "tx-gen",
        "ann",
        Link::Edit,
        vec![generator_insert(
            "$g",
            "t3",
            secs(1),
            secs(2),
            InsertMode::Ripple,
        )],
    );
    let before = log.state("main");
    let removed = log.commit(
        "main",
        "tx-drop",
        "ann",
        vec![
            TrackRemove {
                track: "t3".into(),
                with_items: true,
            }
            .into(),
        ],
    );
    let undone = log.undo("main", "ann", "tx-undo").unwrap();
    assert_eq!(log.state("main"), before, "the undo rebuilds the generator");
    let v = stored(&undone);
    assert!(
        holds_generator(&v),
        "the undo's track.restore embeds the generator"
    );
    for rec in [&removed, &undone] {
        breaking_for_8_whole_for_9(rec);
    }
}

/// Schema 9 plan test 8.7: no value at 8 holds the member, so a schema-8 record or snapshot
/// that carries a generator item is damage (`INVALID_FORMAT`), not a shape to upcast. Needs
/// `record_v8` and `snapshot_v8` to refuse the shape (A1's step files).
#[test]
#[ignore = "needs the schema 9 stream's record_v8/snapshot_v8 refusal of a generator item"]
fn a_schema_8_value_holding_a_generator_is_invalid_format() {
    let item = json!({ "id": "gen1", "start": "0", "duration": "2", "kind": "generator",
                       "generator": "noise" });
    let mut rec = json!({
        "txId": "tx-1", "seq": 1, "kind": "edit", "schemaVersion": 8, "author": "ann",
        "committedAt": 0,
        "intent": { "txId": "tx-1", "author": "ann", "branch": "main", "baseRev": 0,
                    "schemaVersion": 8, "ops": [] },
        "resolved": [], "inverse": [], "bindings": {}
    });
    let op = json!({ "op": "item.restore", "item": item, "track": "t1", "mode": "lift" });
    rec["intent"]["ops"] = json!([op.clone()]);
    rec["resolved"] = json!([op]);
    let e = fin_core::upcast_record(rec).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT");
    let mut snap = serde_json::to_value(project()).unwrap();
    snap["schemaVersion"] = json!(8);
    snap["timelines"][0]["tracks"][0]["items"] = json!([item]);
    let e = fin_core::upcast_snapshot(snap).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT");
}

/// Plan arch-schema9 test 8.5 runs the record runner itself with target 8
/// (`upgrade::upcast(v, RECORD_STEPS, 8, "record")`); that runner is `pub(crate)`, so this
/// file mirrors its refusal with the public `newer_format` ([`reader_at_8`]). The pinned
/// runner case belongs beside test 8.5 in `upgrade/mod.rs` (the schema 9 stream's file).
#[test]
#[ignore = "upgrade::upcast with a target is pub(crate); the case belongs beside test 8.5"]
fn the_pinned_schema_8_runner_refuses_a_generator_record() {
    panic!("run upgrade::upcast(record, RECORD_STEPS, 8, \"record\") on a generator record");
}
