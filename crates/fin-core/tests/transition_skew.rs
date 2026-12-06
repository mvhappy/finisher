//! Arch D47 (#314, plan arch-vocabularies Task 5): a transition's kind is an open kind name
//! with parameters, and it rides the breaking 8 → 9 step. `track.restore` and
//! `timeline.restore` embed whole tracks with their transitions, so a reader with the closed
//! kind would fail to decode such a restore, skip the whole op and lose every known item of the
//! track. At 9 every reader decodes any well-formed kind name: committed undos of a track and a
//! timeline removal holding a pack transition rebuild everything, and a reader given a record one
//! schema later (with its floor) that holds an unknown pack kind inside a restore applies it in
//! full (written for 9 reading 10; one above the current version since #316).

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::history::LogRec;
use fin_core::upgrade::{RECORD_FLOOR_KEY, read_record};
use fin_core::{
    ApplyMode, Link, MemIds, Op, Project, Resolution, SCHEMA_VERSION, TimelineAdd, TimelineRemove,
    TrackAdd, TrackKind, TrackRemove, apply_tx_mode, encode_record,
};
use serde_json::{Value, json};

/// A `transition.set` of pack kind `@acme/fx:wipe` with one parameter, from JSON as a record
/// carries it.
fn pack_set(track: &str, a: &str, b: &str) -> Op {
    serde_json::from_value(json!({
        "op": "transition.set", "id": "$tr", "track": track, "between": [a, b],
        "kind": "@acme/fx:wipe", "duration": "1", "params": { "angle": 45.0 }
    }))
    .expect("a pack transition.set decodes")
}

fn stored(rec: &LogRec) -> Value {
    serde_json::from_slice(&encode_record(&rec.record)).unwrap()
}

/// Whether `v` holds a transition of a non-built-in kind or with `params`: the shapes that are
/// new in schema 9.
fn holds_pack_transition(v: &Value) -> bool {
    match v {
        Value::Object(m) => {
            let transition = m.contains_key("between") && m.contains_key("duration");
            let new_kind = m
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|k| k.starts_with('@'));
            transition && (new_kind || m.contains_key("params"))
                || m.values().any(holds_pack_transition)
        }
        Value::Array(a) => a.iter().any(holds_pack_transition),
        _ => false,
    }
}

/// The ids of the items on track `track` of `p`.
fn items_on(p: &Project, track: &str) -> Vec<String> {
    p.timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .find(|t| t.id == track)
        .map(|t| t.items.iter().map(|i| i.id.clone()).collect())
        .unwrap_or_default()
}

/// `p` with track `t3` (video, above `t1`) holding two touching clips with handles.
fn with_second_video_track() -> (MemLog, String) {
    let p = with_sourced(&[(4, 0), (4, 10)]);
    let mut log = MemLog::new(p);
    log.commit(
        "main",
        "tx-track",
        "ann",
        vec![
            TrackAdd {
                id: "$v".into(),
                timeline: "tl1".into(),
                kind: TrackKind::Video,
                index: None,
                name: Some("V2".into()),
            }
            .into(),
            insert("$x", "$v", secs(0), "a1", secs(30), secs(4)),
            insert("$y", "$v", secs(4), "a1", secs(50), secs(4)),
        ],
    );
    let track = log.state("main").timelines[0]
        .tracks
        .last()
        .unwrap()
        .id
        .clone();
    (log, track)
}

/// Places the pack transition between the two items of `track` (an internal apply: a client
/// is refused until 8H).
fn place_pack(log: &mut MemLog, track: &str) {
    let items = items_on(&log.state("main"), track);
    log.append_link(
        "main",
        "tx-wipe",
        "ann",
        Link::Edit,
        vec![pack_set(track, &items[0], &items[1])],
    );
    let s = log.state("main");
    let t = s
        .timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .find(|t| t.id == track)
        .unwrap();
    assert_eq!(t.transitions[0].kind.as_str(), "@acme/fx:wipe");
}

/// The resolved ops of `rec` replayed on `before` give `after`.
fn replays_to(rec: &LogRec, before: &Project, after: &Project) {
    let mut tx = rec.record.intent.clone();
    tx.ops = rec.record.resolved.clone();
    let a = apply_tx_mode(before, &tx, &mut MemIds::after(before), ApplyMode::Replay)
        .unwrap_or_else(|e| panic!("{}: {e:?}", rec.record.tx_id));
    assert_eq!(&a.project, after, "{}", rec.record.tx_id);
}

#[test]
fn track_with_a_pack_transition_removed_then_restored() {
    let (mut log, track) = with_second_video_track();
    place_pack(&mut log, &track);
    let before = log.state("main");
    let removed = log.commit(
        "main",
        "tx-drop",
        "ann",
        vec![
            TrackRemove {
                track: track.clone(),
                with_items: true,
            }
            .into(),
        ],
    );
    let gone = log.state("main");
    assert!(items_on(&gone, &track).is_empty());
    let undone = log.undo("main", "ann", "tx-undo").unwrap();
    assert_eq!(
        log.state("main"),
        before,
        "the undo rebuilds every item and the transition"
    );
    assert!(holds_pack_transition(&stored(&removed)), "the inverse");
    assert!(holds_pack_transition(&stored(&undone)), "the track.restore");
    replays_to(&removed, &before, &gone);
    replays_to(&undone, &gone, &before);
}

#[test]
fn timeline_with_a_pack_transition_removed_then_restored() {
    let mut log = MemLog::new(with_sourced(&[(4, 0)]));
    log.commit(
        "main",
        "tx-timeline",
        "ann",
        vec![
            TimelineAdd {
                id: "$tl".into(),
                name: "B".into(),
                rate: secs(30),
                resolution: Resolution {
                    width: 1920,
                    height: 1080,
                },
            }
            .into(),
            TrackAdd {
                id: "$v".into(),
                timeline: "$tl".into(),
                kind: TrackKind::Video,
                index: None,
                name: None,
            }
            .into(),
            insert("$x", "$v", secs(0), "a1", secs(30), secs(4)),
            insert("$y", "$v", secs(4), "a1", secs(50), secs(4)),
        ],
    );
    let s = log.state("main");
    let (timeline, track) = (
        s.timelines[1].id.clone(),
        s.timelines[1].tracks[0].id.clone(),
    );
    place_pack(&mut log, &track);
    let before = log.state("main");
    let removed = log.commit(
        "main",
        "tx-drop",
        "ann",
        vec![TimelineRemove { timeline }.into()],
    );
    let gone = log.state("main");
    assert_eq!(gone.timelines.len(), 1);
    let undone = log.undo("main", "ann", "tx-undo").unwrap();
    assert_eq!(log.state("main"), before);
    assert!(
        holds_pack_transition(&stored(&undone)),
        "the timeline.restore"
    );
    replays_to(&removed, &before, &gone);
    replays_to(&undone, &gone, &before);
}

/// The skew: a later, additive record (one schema up, with this reader's floor) whose `track.restore`
/// holds a pack kind this reader has never seen is read with no op skipped, and replays the
/// whole track. A schema-8 reader refuses the 9 record as breaking.
#[test]
fn this_reader_keeps_a_track_restore_holding_an_unknown_pack_kind() {
    let (mut log, track) = with_second_video_track();
    place_pack(&mut log, &track);
    let before = log.state("main");
    log.commit(
        "main",
        "tx-drop",
        "ann",
        vec![
            TrackRemove {
                track: track.clone(),
                with_items: true,
            }
            .into(),
        ],
    );
    let gone = log.state("main");
    let undone = log.undo("main", "ann", "tx-undo").unwrap();
    let mut later = stored(&undone);
    // A kind from a pack no release of this reader knows, with a parameter it has no spec for.
    let text = later
        .to_string()
        .replace("@acme/fx:wipe", "@future/pack:ripple");
    later = serde_json::from_str(&text).unwrap();
    later["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    later[RECORD_FLOOR_KEY] = json!(SCHEMA_VERSION);
    later["intent"]["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    let (read, partial) = read_record(later).unwrap();
    assert_eq!(partial, None, "applied in full, no skipped op");
    assert!(matches!(read.resolved[0], Op::TrackRestore(_)));
    let (a, skipped) =
        fin_core::apply_committed_tolerant(&gone, &read.intent, &read.bindings, &[]).unwrap();
    assert!(skipped.is_empty(), "no skipped op");
    assert_eq!(items_on(&a.project, &track), items_on(&before, &track));
    let t = &a.project.timelines[0].tracks.last().unwrap().transitions[0];
    assert_eq!(t.kind.as_str(), "@future/pack:ripple");
    assert_eq!(t.params.len(), 1);
    // The record carries no floor below 14 (the breaking 13 → 14): a schema-8 reader refuses
    // it whole. At 15 (the additive 14 → 15, sub-project 9 O19) the floor is 14, and so it is
    // in the test-only additive skew build (#317); the breaking one omits it (the version).
    let v = stored(&undone);
    assert_eq!(v["schemaVersion"], SCHEMA_VERSION);
    #[cfg(not(feature = "test-skew-breaking"))]
    assert_eq!(v[RECORD_FLOOR_KEY], 14, "the floor is 14");
    #[cfg(feature = "test-skew-breaking")]
    assert_eq!(v[RECORD_FLOOR_KEY], json!(null), "the floor is the version");
}

/// What a schema-8 value with a transition new in 9 is: damage (`INVALID_FORMAT`), not a shape to
/// upcast (`record_v8`, `snapshot_v8`): a kind other than `crossfade` or `dissolve`, or `params`.
#[test]
fn a_schema_8_value_holding_a_pack_transition_is_invalid_format() {
    let tr = json!({ "id": "tr1", "between": ["c1", "c2"], "kind": "@acme/fx:wipe",
                     "duration": "1" });
    let mut snap = serde_json::to_value(project()).unwrap();
    snap["schemaVersion"] = json!(8);
    snap["timelines"][0]["tracks"][0]["transitions"] = json!([tr]);
    let e = fin_core::upcast_snapshot(snap).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT");
    let mut with_params = serde_json::to_value(project()).unwrap();
    with_params["schemaVersion"] = json!(8);
    with_params["timelines"][0]["tracks"][0]["transitions"] = json!([{
        "id": "tr1", "between": ["c1", "c2"], "kind": "dissolve", "duration": "1",
        "params": { "x": 1.0 }
    }]);
    let e = fin_core::upcast_snapshot(with_params).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT");
    // A schema-8 record: a `transition.set` with a pack kind or with params, and a
    // `track.restore` embedding a pack transition.
    let set = |kind: &str, params: Option<Value>| {
        let mut op = json!({ "op": "transition.set", "id": "$tr", "track": "t1",
                             "between": ["c1", "c2"], "kind": kind, "duration": "1" });
        if let Some(p) = params {
            op["params"] = p;
        }
        op
    };
    let mut track = serde_json::to_value(project()).unwrap()["timelines"][0]["tracks"][0].clone();
    track["transitions"] = json!([tr]);
    let restore = json!({ "op": "track.restore", "track": track, "timeline": "tl1", "index": 0 });
    for op in [
        set("@acme/fx:wipe", None),
        set("crossfade", Some(json!({ "x": 1.0 }))),
        restore,
    ] {
        let rec = json!({
            "txId": "tx-1", "seq": 1, "kind": "edit", "schemaVersion": 8, "author": "ann",
            "committedAt": 0,
            "intent": { "txId": "tx-1", "author": "ann", "branch": "main", "baseRev": 0,
                        "schemaVersion": 8, "ops": [op.clone()] },
            "resolved": [op], "inverse": [], "bindings": {}
        });
        let e = fin_core::upcast_record(rec).unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT", "{e:?}");
    }
    // A schema-8 built-in without params is still upcast.
    let op = set("dissolve", None);
    let rec = json!({
        "txId": "tx-1", "seq": 1, "kind": "edit", "schemaVersion": 8, "author": "ann",
        "committedAt": 0,
        "intent": { "txId": "tx-1", "author": "ann", "branch": "main", "baseRev": 0,
                    "schemaVersion": 8, "ops": [op.clone()] },
        "resolved": [op], "inverse": [], "bindings": {}
    });
    assert_eq!(
        fin_core::upcast_record(rec).unwrap().schema_version,
        SCHEMA_VERSION
    );
}

/// Design G: later records (one schema up, with this reader's floor) holding shapes the wide grammar and
/// policy-only params admit: a qualified kind in the wide grammar (`@acme/fx:Wipe`), and a
/// built-in with params (`dissolve {softness: 0.5}`). Each `track.restore` is read with no op
/// skipped and puts back the track, its items and the transition's params as written.
#[test]
fn this_reader_keeps_later_track_restores_of_wide_kinds_and_builtin_params() {
    for (kind, params) in [
        ("@acme/fx:Wipe", json!({ "angle": 45.0 })),
        ("dissolve", json!({ "softness": 0.5 })),
    ] {
        let (mut log, track) = with_second_video_track();
        place_pack(&mut log, &track);
        let before = log.state("main");
        log.commit(
            "main",
            "tx-drop",
            "ann",
            vec![
                TrackRemove {
                    track: track.clone(),
                    with_items: true,
                }
                .into(),
            ],
        );
        let gone = log.state("main");
        let undone = log.undo("main", "ann", "tx-undo").unwrap();
        let text = stored(&undone)
            .to_string()
            .replace("\"@acme/fx:wipe\"", &format!("{kind:?}"))
            .replace("{\"angle\":45.0}", &params.to_string());
        let mut later: Value = serde_json::from_str(&text).unwrap();
        later["schemaVersion"] = json!(SCHEMA_VERSION + 1);
        later[RECORD_FLOOR_KEY] = json!(SCHEMA_VERSION);
        later["intent"]["schemaVersion"] = json!(SCHEMA_VERSION + 1);
        let (read, partial) = read_record(later).unwrap();
        assert_eq!(partial, None, "{kind}: read in full");
        let (a, skipped) =
            fin_core::apply_committed_tolerant(&gone, &read.intent, &read.bindings, &[]).unwrap();
        assert!(skipped.is_empty(), "{kind}: no op skipped");
        assert_eq!(items_on(&a.project, &track), items_on(&before, &track));
        let t = &a.project.timelines[0].tracks.last().unwrap().transitions[0];
        assert_eq!(t.kind.as_str(), kind);
        assert_eq!(serde_json::to_value(&t.params).unwrap(), params);
        // The eval plan carries the built-in kind (drawn as a dissolve) with its params.
        let start = a.project.timelines[0].tracks.last().unwrap().items[1].start;
        let plan = fin_core::eval::eval_frame(&a.project, "tl1", start, None).unwrap();
        let states: Vec<_> = plan
            .layers
            .iter()
            .filter_map(|l| l.transition.as_ref())
            .collect();
        assert!(!states.is_empty(), "{kind}: the window is open at the cut");
        for s in states {
            assert_eq!(s.kind.as_str(), kind);
        }
    }
}

/// The skew of a `timeline.restore`: a later record (one schema up, with this reader's floor) whose restored
/// timeline holds a pack kind this reader has never seen, with a parameter it has no spec for,
/// is read with no op skipped and puts back the timeline, its items and the transition.
#[test]
fn this_reader_keeps_a_later_timeline_restore_holding_an_unknown_pack_kind() {
    let mut log = MemLog::new(with_sourced(&[(4, 0)]));
    log.commit(
        "main",
        "tx-timeline",
        "ann",
        vec![
            TimelineAdd {
                id: "$tl".into(),
                name: "B".into(),
                rate: secs(30),
                resolution: Resolution {
                    width: 1920,
                    height: 1080,
                },
            }
            .into(),
            TrackAdd {
                id: "$v".into(),
                timeline: "$tl".into(),
                kind: TrackKind::Video,
                index: None,
                name: None,
            }
            .into(),
            insert("$x", "$v", secs(0), "a1", secs(30), secs(4)),
            insert("$y", "$v", secs(4), "a1", secs(50), secs(4)),
        ],
    );
    let s = log.state("main");
    let (timeline, track) = (
        s.timelines[1].id.clone(),
        s.timelines[1].tracks[0].id.clone(),
    );
    place_pack(&mut log, &track);
    let before = log.state("main");
    log.commit(
        "main",
        "tx-drop",
        "ann",
        vec![TimelineRemove { timeline }.into()],
    );
    let gone = log.state("main");
    let undone = log.undo("main", "ann", "tx-undo").unwrap();
    let text = stored(&undone)
        .to_string()
        .replace("@acme/fx:wipe", "@future/pack:ripple");
    let mut later: Value = serde_json::from_str(&text).unwrap();
    later["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    later[RECORD_FLOOR_KEY] = json!(SCHEMA_VERSION);
    later["intent"]["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    let (read, partial) = read_record(later).unwrap();
    assert_eq!(partial, None, "applied in full, no skipped op");
    assert!(matches!(read.resolved[0], Op::TimelineRestore(_)));
    let (a, skipped) =
        fin_core::apply_committed_tolerant(&gone, &read.intent, &read.bindings, &[]).unwrap();
    assert!(skipped.is_empty(), "no skipped op");
    assert_eq!(items_on(&a.project, &track), items_on(&before, &track));
    let t = &a.project.timelines[1].tracks[0].transitions[0];
    assert_eq!(t.kind.as_str(), "@future/pack:ripple");
    assert_eq!(
        serde_json::to_value(&t.params).unwrap(),
        json!({ "angle": 45.0 })
    );
}
