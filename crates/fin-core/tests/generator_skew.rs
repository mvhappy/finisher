//! Arch D47 (#314, plan arch-vocabularies Task 3): the generator item kind rides the breaking
//! 8 → 9 step. A ripple insert of one, then its ripple remove, a ripple trim and a move each
//! change known items too, so an older reader that skipped them would show known items at
//! wrong times: a schema-8 reader refuses every such record as `NEWER_FORMAT {class:
//! "breaking"}` and never builds a partial state, while this code reads them in full. A
//! committed undo of a track removal (a `track.restore` holding the generator) is covered too.
// Some tests here pin the real schema's bytes and are off in the test-only skew builds (#317),
// which leaves their helpers unused there.
#![cfg_attr(
    any(feature = "test-skew-additive", feature = "test-skew-breaking"),
    allow(unused_imports, dead_code)
)]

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
/// read as the version. It refuses **every** record above 8 by its version number alone, a
/// record without a generator as much as one with (the control in
/// [`the_8_to_9_step_is_breaking_and_9_writes_no_lower_floor`]): what these tests prove is
/// that a generator never rides a lower floor, not anything about the generator's shape.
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
    // Written at 12, past the breaking 10 → 11 (#724) and the additive 11 → 12 (#314): the
    // floor is 11 (omitted only where it equals the version); never below the breaking 8 → 9.
    assert_eq!(
        v.get(RECORD_FLOOR_KEY).and_then(Value::as_u64),
        floor_for(SCHEMA_VERSION).map(u64::from),
        "the floor is the reader floor"
    );
    let e = reader_at_8(&v);
    assert_eq!(e.code, "NEWER_FORMAT");
    assert_eq!(
        e.details,
        json!({ "kind": "record", "schemaVersion": SCHEMA_VERSION, "minSchemaVersion": MIN_READER_SCHEMA,
                "supported": 8,
                "class": "breaking" }),
        "{}",
        rec.record.tx_id
    );
    let (read, partial) = read_record(v).unwrap();
    assert_eq!(partial, None, "{}: read in full", rec.record.tx_id);
    assert_eq!(read, rec.record);
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn the_8_to_9_step_is_breaking_and_9_writes_no_lower_floor() {
    assert_eq!(SCHEMA_VERSION, 12);
    assert_eq!(step_class(8), Some(StepClass::Breaking));
    assert_eq!(
        (MIN_READER_SCHEMA, floor_for(SCHEMA_VERSION)),
        (11, Some(11))
    );
    // Control: a schema-9 record with no generator is refused by a schema-8 reader the same way.
    let mut log = MemLog::new(with_clips(&[4, 4]));
    let plain = log.commit(
        "main",
        "tx-plain",
        "ann",
        vec![trim("c1", Edge::End, secs(-1))],
    );
    assert!(!holds_generator(&stored(&plain)));
    breaking_for_8_whole_for_9(&plain);
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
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

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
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
/// that carries a generator item is damage (`INVALID_FORMAT`), not a shape to upcast
/// (`record_v8`, `snapshot_v8`). The record holds it embedded (`item.restore`) and flattened
/// (`item.insert`).
#[test]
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
    let e = fin_core::upcast_record(rec.clone()).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT");
    let insert = json!({ "op": "item.insert", "id": "$g", "track": "t1", "at": "0",
                         "duration": "2", "mode": "ripple", "kind": "generator",
                         "generator": "noise" });
    rec["intent"]["ops"] = json!([insert.clone()]);
    rec["resolved"] = json!([insert]);
    let e = fin_core::upcast_record(rec).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT");
    let mut snap = serde_json::to_value(project()).unwrap();
    snap["schemaVersion"] = json!(8);
    snap["timelines"][0]["tracks"][0]["items"] = json!([item]);
    let e = fin_core::upcast_snapshot(snap).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT");
}

// Records a later release writes one schema up with this reader's floor (arch D39's tolerant
// read; written for 9 reading 10, kept one above the current version since #316): the wide
// kind-name grammar and policy-only generator params mean this code reads and replays every
// op of them in full; nothing is skipped (plan arch-vocabularies Task 3 review, design G).

/// `rec` as the next schema's writer would store it, readable by this code.
fn at_schema_10(rec: &LogRec) -> Value {
    let mut v = stored(rec);
    v["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    v["intent"]["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    v[RECORD_FLOOR_KEY] = json!(SCHEMA_VERSION);
    v
}

/// Reads `v` and replays it over `base` the way a branch open does; asserts nothing was left
/// out and returns the state.
fn replays_whole(base: &fin_core::Project, v: Value) -> fin_core::Applied {
    let (read, partial) = read_record(v).unwrap();
    assert_eq!(partial, None, "{}: read in full", read.tx_id);
    let (applied, skipped) =
        fin_core::apply_committed_tolerant(base, &read.intent, &read.bindings, &[]).unwrap();
    assert!(skipped.is_empty(), "{}: no op skipped", read.tx_id);
    applied
}

fn gen_op(generator: &str, params: Value) -> fin_core::Op {
    serde_json::from_value(json!({
        "op": "item.insert", "id": "$g", "track": "t1", "at": "4", "duration": "4",
        "mode": "ripple", "kind": "generator", "generator": generator, "params": params,
        "seed": 7
    }))
    .unwrap()
}

#[test]
fn a_schema_10_insert_of_a_wide_grammar_generator_is_read_whole() {
    let base = with_clips(&[4]);
    let mut log = MemLog::new(base.clone());
    let rec = log.append_link(
        "main",
        "tx-glow",
        "ann",
        Link::Edit,
        vec![gen_op("@acme/fx:Glow", json!({ "scale": 2 }))],
    );
    let applied = replays_whole(&base, at_schema_10(&rec));
    assert_eq!(applied.project, log.state("main"));
}

#[test]
fn a_schema_10_param_edit_of_a_generator_is_stored_inverted_and_keyframed() {
    let mut log = MemLog::new(with_clips(&[4]));
    log.append_link(
        "main",
        "tx-gen",
        "ann",
        Link::Edit,
        vec![gen_op("@acme/fx:noise", json!({ "scale": 2 }))],
    );
    let before = log.state("main");
    let set = log.append_link(
        "main",
        "tx-set",
        "ann",
        Link::Edit,
        vec![
            fin_core::ParamSet {
                item: "gen1".into(),
                path: "params.scale".into(),
                value: Some(fin_core::ParamValue::Number(9.0)),
            }
            .into(),
        ],
    );
    let after = replays_whole(&before, at_schema_10(&set));
    assert_eq!(after.project, log.state("main"), "stored");
    let back = fin_core::apply_internal(
        &after.project,
        &tx(set.record.inverse.clone()),
        &mut fin_core::MemIds::after(&after.project),
    )
    .unwrap();
    assert_eq!(back.project, before, "the inverse restores");
    let key = log.append_link(
        "main",
        "tx-key",
        "ann",
        Link::Edit,
        vec![
            fin_core::KeyframeSet {
                item: "gen1".into(),
                path: "params.scale".into(),
                key: Some("$k".into()),
                at: Some(secs(1)),
                value: fin_core::ParamValue::Number(4.0),
                interp: fin_core::Interp::Linear,
            }
            .into(),
        ],
    );
    let keyed = replays_whole(&after.project, at_schema_10(&key));
    assert_eq!(keyed.project, log.state("main"));
    for t in ["4", "5", "6"] {
        let f = fin_core::eval::eval_frame(
            &keyed.project,
            "tl1",
            fin_core::Rational::from_int(t.parse().unwrap()),
            None,
        )
        .unwrap();
        assert_eq!(f.layers.len(), 1, "{t}");
    }
}

#[test]
fn a_schema_10_generator_over_the_structural_bounds_fails_replay() {
    let base = with_clips(&[4]);
    let mut many = serde_json::Map::new();
    for i in 0..257 {
        many.insert(format!("p{i}"), json!(1));
    }
    for params in [json!(many), json!({ "n".repeat(65): 1 })] {
        let mut log = MemLog::new(base.clone());
        // Written within the bounds, then widened as a buggy writer's record would be.
        let rec = log.append_link(
            "main",
            "tx-gen",
            "ann",
            Link::Edit,
            vec![gen_op("@acme/fx:noise", json!({}))],
        );
        let mut v = at_schema_10(&rec);
        v["intent"]["ops"][0]["params"] = params.clone();
        v["resolved"][0]["params"] = params;
        let (read, partial) = read_record(v).unwrap();
        assert_eq!(partial, None, "it decodes");
        let e = fin_core::apply_committed(
            &base,
            &{
                let mut t = read.intent.clone();
                t.schema_version = SCHEMA_VERSION;
                t
            },
            &read.bindings,
        )
        .unwrap_err();
        assert_eq!(e.details["cause"]["code"], "INVALID_OP", "{e:?}");
    }
}
