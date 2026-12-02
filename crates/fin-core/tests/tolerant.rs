//! Arch D39 (#298, plan arch-schema9 Task 3): a reader keeps reading a record or snapshot one
//! version up whose floor it meets. What it knows applies; an op it cannot decode or apply is
//! skipped, a key it does not read is counted, and either makes the result `Partial`. New input
//! stays strict.
//!
//! The values are synthetic (`schemaVersion = SCHEMA_VERSION + 1`, floor `SCHEMA_VERSION`): no
//! real additive step exists yet.

use crate::common;

use std::collections::BTreeMap;

use common::*;
use fin_core::upgrade::{Partial, SNAPSHOT_FLOOR_KEY, read_record, read_snapshot};
use fin_core::{
    MemIds, Op, Project, Record, SCHEMA_VERSION, apply_committed, apply_committed_tolerant,
    apply_tx, check_tx_fields, encode_record, resolve_ops,
};
use proptest::prelude::*;
use serde_json::{Value, json};

const S: u32 = SCHEMA_VERSION;

fn marker(id: &str, at: i64, label: &str) -> Op {
    serde_json::from_value(json!({ "op": "marker.add", "id": id, "timeline": "tl1",
                                   "at": at.to_string(), "label": label }))
    .unwrap()
}

/// `ops` committed at seq `seq` on `base` as a record at the current version, and the state
/// after it.
fn committed(base: &Project, seq: u64, ops: Vec<Op>) -> Option<(Record, Project)> {
    let intent = tx(ops);
    let applied = apply_tx(base, &intent, &mut MemIds::after(base)).ok()?;
    let resolved = resolve_ops(&intent.ops, &applied.bindings).ok()?;
    let record = Record::new_edit(
        format!("tx{seq}"),
        seq,
        S,
        None,
        intent.author.clone(),
        1_700_000_000_000,
        intent,
        resolved,
        applied.inverse,
        applied.bindings,
    );
    Some((record, applied.project))
}

/// `r` as a value one version up whose floor is this reader's.
fn future(r: &Record) -> Value {
    let mut v: Value = serde_json::from_slice(&encode_record(r)).unwrap();
    v["schemaVersion"] = json!(S + 1);
    v["minSchemaVersion"] = json!(S);
    v["intent"]["schemaVersion"] = json!(S + 1);
    v
}

/// Inserts `op` at `at` of the intent's ops and of `resolved`.
fn inject(v: &mut Value, at: usize, op: &Value) {
    for ptr in ["/intent/ops", "/resolved"] {
        let ops = v.pointer_mut(ptr).unwrap().as_array_mut().unwrap();
        let at = at.min(ops.len());
        ops.insert(at, op.clone());
    }
}

fn unknown_op() -> Value {
    json!({ "op": "future.op", "target": "tl1", "amount": 3 })
}

/// Plan step 3.1: a known op, an unknown op, and a known op with a key this reader does not
/// know. Both known ops apply; the record is `Partial {skippedOps: 1, ignoredKeys: 1}`.
#[test]
fn a_newer_record_applies_what_it_knows() {
    let (r, after) = committed(
        &project(),
        1,
        vec![marker("$m", 1, "one"), marker("$n", 2, "two")],
    )
    .unwrap();
    let mut v = future(&r);
    inject(&mut v, 1, &unknown_op());
    for ptr in ["/intent/ops/2", "/resolved/2"] {
        v.pointer_mut(ptr).unwrap()["novel"] = json!(true);
    }

    let (record, partial) = read_record(v).unwrap();
    assert_eq!(
        partial,
        Some(Partial {
            seq: 1,
            schema_version: S + 1,
            skipped_ops: 1,
            ignored_keys: 1,
            dropped: vec![1],
        })
    );
    assert_eq!(record.intent.ops, r.intent.ops, "the unknown op is skipped");
    let (applied, skipped) =
        apply_committed_tolerant(&project(), &record.intent, &record.bindings, &[1]).unwrap();
    assert_eq!((applied.project, skipped), (after, vec![]));
    // Third review of batch 1, blocker 4: each op keeps its stored index in the diff.
    let ops: Vec<u32> = applied.diff.changes.iter().map(|c| c.op).collect();
    assert_eq!(ops, [0, 2], "the stored indices of the two marker adds");
    let decoded = fin_core::upgrade::decoded_diff(applied.diff, &[1]);
    let ops: Vec<u32> = decoded.changes.iter().map(|c| c.op).collect();
    assert_eq!(ops, [0, 1], "as the decoded intent indexes them");
}

/// Plan step 3.1, the other half: nothing unknown, so the record applies in full with no
/// `Partial`, exactly as the same record at this version.
#[test]
fn a_newer_record_with_nothing_unknown_is_read_in_full() {
    let (r, after) = committed(&project(), 1, vec![marker("$m", 1, "one")]).unwrap();
    let (record, partial) = read_record(future(&r)).unwrap();
    assert_eq!(partial, None);
    assert_eq!(record.intent.ops, r.intent.ops);
    assert_eq!(record.bindings, r.bindings);
    let (applied, skipped) =
        apply_committed_tolerant(&project(), &record.intent, &record.bindings, &[]).unwrap();
    assert_eq!((applied.project, skipped), (after.clone(), vec![]));
    // At this version the strict and tolerant replays agree.
    assert_eq!(
        apply_committed(&project(), &r.intent, &r.bindings)
            .unwrap()
            .project,
        after
    );
}

/// An op that decodes but does not apply (it names what a skipped op would have made) is
/// skipped too, and the ops after it still apply.
#[test]
fn an_op_that_does_not_apply_is_skipped() {
    let (r, _) = committed(&project(), 1, vec![marker("$m", 1, "one")]).unwrap();
    let mut v = future(&r);
    let orphan = json!({ "op": "marker.remove", "marker": "m99" });
    inject(&mut v, 0, &orphan);
    let (record, partial) = read_record(v).unwrap();
    assert_eq!(partial, None, "every op decodes");
    let (applied, skipped) =
        apply_committed_tolerant(&project(), &record.intent, &record.bindings, &[]).unwrap();
    assert_eq!(
        skipped,
        [0],
        "the stored index of the op that did not apply"
    );
    let (_, after) = committed(&project(), 1, vec![marker("$m", 1, "one")]).unwrap();
    assert_eq!(applied.project, after);
}

/// A floor above the reader is still refused, and so is an unknown record kind: the tolerant
/// read is for additive steps only.
#[test]
fn the_tolerant_read_keeps_the_refusals() {
    let (r, _) = committed(&project(), 1, vec![marker("$m", 1, "one")]).unwrap();
    let mut v = future(&r);
    v["minSchemaVersion"] = json!(S + 1);
    let e = read_record(v).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["class"]),
        ("NEWER_FORMAT", &json!("breaking"))
    );
    let mut v = future(&r);
    v["kind"] = json!("squash");
    let e = read_record(v).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["class"]),
        ("NEWER_FORMAT", &json!("breaking"))
    );
    // A record at this version reads as before, with no `Partial`.
    let v: Value = serde_json::from_slice(&encode_record(&r)).unwrap();
    assert_eq!(read_record(v).unwrap(), (r, None));
}

/// Plan point 7: new input stays strict. A client tx carrying the same unknown key is
/// `INVALID_OP`, whatever the tolerant read does with stored records.
#[test]
fn new_input_stays_strict() {
    let input = json!({ "txId": "t", "author": "a", "branch": "main", "baseRev": 0,
        "schemaVersion": S,
        "ops": [{ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1",
                  "label": "x", "novel": true }] });
    let decoded: fin_core::Tx = serde_json::from_value(input.clone()).unwrap();
    let e = check_tx_fields(&input, &serde_json::to_value(decoded).unwrap()).unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
}

/// Plan step 3.4 (core half): a snapshot one version up with a field this reader does not
/// know decodes leniently and says it dropped something; with nothing unknown it is read in
/// full. Either way it is stamped this reader's version, so what it writes from it is its own.
#[test]
fn a_newer_snapshot_decodes_leniently() {
    let mut p = serde_json::to_value(project()).unwrap();
    p["schemaVersion"] = json!(S + 1);
    p[SNAPSHOT_FLOOR_KEY] = json!(S);
    let (read, dropped) = read_snapshot(p.clone()).unwrap();
    assert_eq!((read, dropped), (project(), false));

    p["novel"] = json!({ "x": 1 });
    let (read, dropped) = read_snapshot(p.clone()).unwrap();
    assert_eq!((read, dropped), (project(), true));

    // An unknown enum member does not decode: the snapshot is not read (`NEWER_FORMAT`).
    p["timelines"][0]["tracks"][0]["kind"] = json!("hologram");
    let e = read_snapshot(p).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["class"]),
        ("NEWER_FORMAT", &json!("additive"))
    );
}

/// Review blocker 1: a key this reader does not know inside an object that decodes to its
/// default (`fonts`, omitted again on encode) is still found: the walk descends into keys the
/// re-encoded value lacks, so the snapshot is not taken as fully understood.
#[test]
fn an_unknown_key_inside_a_defaulted_object_counts() {
    let mut p = serde_json::to_value(project()).unwrap();
    p["schemaVersion"] = json!(S + 1);
    p[SNAPSHOT_FLOOR_KEY] = json!(S);
    p["fonts"] = json!({ "futureSetting": true });
    let (read, dropped) = read_snapshot(p.clone()).unwrap();
    assert_eq!((read, dropped), (project(), true));
    // A known object written at its default hides nothing.
    p["fonts"] = json!({});
    assert!(!read_snapshot(p).unwrap().1);

    // The same inside a record: an op's defaulted object holding an unknown key.
    let (r, _) = committed(&project(), 1, vec![marker("$m", 1, "one")]).unwrap();
    let mut v = future(&r);
    v["intent"]["novelBlock"] = json!({ "x": 1 });
    let (_, partial) = read_record(v).unwrap();
    assert_eq!(partial.map(|p| p.ignored_keys), Some(1));
}

/// One tx of a random log: markers added, and later ones set or removed by index.
#[derive(Debug, Clone)]
enum Step {
    Add(i64),
    Remove(usize),
    Rename(usize),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0i64..20).prop_map(Step::Add),
        (0usize..8).prop_map(Step::Remove),
        (0usize..8).prop_map(Step::Rename),
    ]
}

fn op_of(s: &Step, p: &Project, n: usize) -> Option<Op> {
    let ids: Vec<String> = p.timelines[0]
        .markers
        .iter()
        .map(|m| m.id.clone())
        .collect();
    let v = match s {
        Step::Add(at) => return Some(marker(&format!("$m{n}"), *at, "m")),
        Step::Remove(i) => json!({ "op": "marker.remove", "marker": ids.get(*i)? }),
        Step::Rename(i) => json!({ "op": "marker.set", "marker": ids.get(*i)?, "path": "label",
                                   "value": format!("r{n}") }),
    };
    serde_json::from_value(v).ok()
}

proptest! {
    #![proptest_config(prop_config(64))]

    /// Plan step 3.5: for random logs with unknown ops injected into newer records, the
    /// tolerant replay's state equals the log replayed with those ops removed.
    #[test]
    fn known_projection_equals_the_log_without_the_unknown_ops(
        log in prop::collection::vec((prop::collection::vec(step(), 1..4), 0usize..4, any::<bool>()), 1..12),
    ) {
        let (mut strict, mut tolerant) = (project(), project());
        let mut seq = 0;
        for (steps, at, newer) in &log {
            let ops: Vec<Op> = steps.iter().enumerate()
                .filter_map(|(i, s)| op_of(s, &strict, seq as usize * 8 + i)).collect();
            let Some((record, after)) = committed(&strict, seq + 1, ops) else { continue };
            seq += 1;
            strict = after;
            let mut v = if *newer {
                future(&record)
            } else {
                serde_json::from_slice(&encode_record(&record)).unwrap()
            };
            if *newer {
                inject(&mut v, *at, &unknown_op());
            }
            let (read, partial) = read_record(v).unwrap();
            prop_assert_eq!(partial.is_some(), *newer);
            let bindings: BTreeMap<String, String> = read.bindings.clone();
            let (applied, skipped) =
                apply_committed_tolerant(&tolerant, &read.intent, &bindings, &[]).unwrap();
            prop_assert!(skipped.is_empty());
            tolerant = applied.project;
        }
        prop_assert_eq!(tolerant, strict);
    }
}

/// Model-owner review of U2 stage 2, change 1: records evolve only by arch D39's floors, so a
/// later additive member of a `{seq, hash}` position (a `branchSet`'s `at`, a `merge`'s
/// `sourceAt`) is read like any other unknown key: the record one version up decodes, the
/// member is counted (`Partial`), and the position reads as `{seq, hash}`. At this version
/// stored records stay lenient (`strict` module) and decode the same.
#[test]
fn an_unknown_member_of_a_log_position_is_counted_not_refused() {
    use fin_core::{Link, LogPos};
    let pos = LogPos {
        seq: 4,
        hash: "ab".repeat(32),
    };
    let mut set = committed(&project(), 5, vec![]).unwrap().0;
    set.set_link(Link::BranchSet {
        branch_id: "br1".into(),
        name: None,
        archived: Some(true),
        recovers: None,
        appender: None,
        from: None,
        at: Some(pos.clone()),
    });
    let mut merge = committed(&project(), 5, vec![marker("$m", 1, "one")])
        .unwrap()
        .0;
    merge.set_link(Link::Merge {
        merge_id: "m1".into(),
        from: "br1".into(),
        origin: "tx2".into(),
        source_at: Some(pos.clone()),
    });
    for (r, key) in [(&set, "at"), (&merge, "sourceAt")] {
        let mut v = future(r);
        v[key]["novel"] = json!(1);
        let (read, partial) = read_record(v).unwrap();
        assert_eq!(partial.map(|p| p.ignored_keys), Some(1), "{key}");
        assert_eq!(read.link().unwrap(), r.link().unwrap(), "{key}");

        let mut now: Value = serde_json::from_slice(&encode_record(r)).unwrap();
        now[key]["novel"] = json!(1);
        assert_eq!(read_record(now).unwrap(), (r.clone(), None), "{key}");
    }
}
