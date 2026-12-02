//! The re-check of transition kinds and params (plan arch-vocabularies Task 5, #314): a
//! client may set only a built-in kind, with no params and at most 64 (`INVALID_OP {reason:
//! notYet}`, refused before the track-kind rule, so a later step may lift either); replay and
//! internal applies (a redo, an undo, a merge's internal copy) keep the structural bounds
//! only, identical to kind params' (no `#` in a name), and a pack kind on an audio track is
//! the client's rule alone. A merge of a source edit holding a pack `transition.set` changes
//! nothing on the target; a genuine undo restoring a track with a pack transition applies.

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::{ApplyMode, CoreError, Link, MemIds, Op, Project, TrackRemove, apply_tx_mode};
use serde_json::{Value, json};

fn run(p: &Project, ops: Vec<Op>, mode: ApplyMode) -> Result<fin_core::Applied, CoreError> {
    apply_tx_mode(p, &tx(ops), &mut MemIds::after(p), mode)
}

/// `t1`: `c1` [0,4) from 0, `c2` [4,8) from 10 (asset `a1`), so the cut has handles.
fn clips() -> Project {
    with_sourced(&[(4, 0), (4, 10)])
}

/// [`clips`] with the clips on audio track `t2` (moved there, the video track emptied).
fn audio_clips() -> Project {
    let mut p = clips();
    let items = std::mem::take(&mut p.timelines[0].tracks[0].items);
    p.timelines[0].tracks[1].items = items;
    p
}

fn set_on(track: &str, kind: &str, params: Value) -> Op {
    serde_json::from_value(json!({
        "op": "transition.set", "id": "$tr", "track": track, "between": ["c1", "c2"],
        "kind": kind, "duration": "1", "params": params
    }))
    .unwrap()
}

fn not_yet(e: &CoreError) {
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("INVALID_OP", &json!("notYet")),
        "{e:?}"
    );
}

#[test]
fn client_transition_policy_is_not_yet_and_comes_first() {
    let many = Value::Object((0..65).map(|i| (format!("p{i}"), json!(1.0))).collect());
    let audio = audio_clips();
    assert_eq!(audio.timelines[0].tracks[1].id, "t2");
    for (p, op) in [
        // A pack kind on an audio track: not yet, before the track-kind rule.
        (&audio, set_on("t2", "@acme/fx:wipe", json!({}))),
        (&clips(), set_on("t1", "@acme/fx:wipe", json!({}))),
        // Params on a built-in, or past the client cap.
        (
            &clips(),
            set_on("t1", "dissolve", json!({ "softness": 0.5 })),
        ),
        (&clips(), set_on("t1", "dissolve", many.clone())),
    ] {
        not_yet(&try_apply(p, vec![op.clone()]).unwrap_err());
        for mode in [ApplyMode::Internal, ApplyMode::Replay] {
            run(p, vec![op.clone()], mode).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        }
    }
    // A built-in on the wrong track stays refused by policy, internal applies included: its
    // track-kind fit is the model's contract, changed only by a schema step (scope rule,
    // sub-project 4 spec, Task 3/5 design note), unlike a pack kind's.
    let e = run(
        &audio,
        vec![set_on("t2", "dissolve", json!({}))],
        ApplyMode::Internal,
    )
    .unwrap_err();
    assert_eq!(e.code, "TRACK_KIND_MISMATCH", "{e:?}");
}

#[test]
fn transition_param_names_keep_the_kind_param_bounds() {
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        for bad in ["x#kf1", "a.b", "", "a\u{7}"] {
            let op = set_on("t1", "@acme/fx:wipe", json!({ bad: 1.0 }));
            let e = run(&clips(), vec![op], mode).unwrap_err();
            assert_eq!(e.code, "INVALID_OP", "{mode:?} {bad:?}: {e:?}");
        }
        let op = set_on("t1", "@acme/fx:wipe", json!({ "m": { "asset": "$b" } }));
        let a = run(&clips(), vec![av_asset("$b", secs(10)), op], mode)
            .unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        let t = &a.project.timelines[0].tracks[0].transitions[0];
        assert_eq!(
            serde_json::to_value(&t.params).unwrap(),
            json!({ "m": { "asset": a.bindings["$b"] } })
        );
    }
}

/// A log whose `br` holds `op` as an edit `tx-e` at model `schema`, forked from `main`.
fn log_with(genesis: &Project, op: Op, schema: u32) -> MemLog {
    let mut scratch = MemLog::new(genesis.clone());
    let mut record = scratch
        .append_link("main", "tx-e", "ann", Link::Edit, vec![op])
        .record;
    record.schema_version = schema;
    let mut log = MemLog::new(genesis.clone());
    log.fork("br", "main", 0);
    log.import("br", record);
    log
}

#[test]
fn a_merged_pack_transition_edit_changes_nothing_on_the_target() {
    let genesis = clips();
    let op = set_on("t1", "@acme/fx:wipe", json!({ "softness": 0.5 }));
    let mut log = log_with(&genesis, op.clone(), fin_core::SCHEMA_VERSION);
    let e = log.merge("br", "main", "bob", "m1", false).unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    assert_eq!(log.state("main"), genesis);
    let mut log = log_with(&genesis, op, fin_core::SCHEMA_VERSION + 1);
    let e = log.merge("br", "main", "bob", "m1", false).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["class"]),
        ("NEWER_FORMAT", &json!("additive")),
        "{e:?}"
    );
    assert_eq!(log.state("main"), genesis);
}

#[test]
fn an_undo_restoring_a_track_with_a_pack_transition_applies_in_full() {
    let op = set_on("t1", "@acme/fx:wipe", json!({ "softness": 0.5 }));
    let placed = run(&clips(), vec![op], ApplyMode::Replay).unwrap().project;
    let mut log = MemLog::new(placed.clone());
    let rm: Op = TrackRemove {
        track: "t1".into(),
        with_items: true,
    }
    .into();
    log.append_link("main", "tx-rm", "ann", Link::Edit, vec![rm]);
    assert!(
        log.state("main").timelines[0]
            .tracks
            .iter()
            .all(|t| t.id != "t1")
    );
    log.undo("main", "ann", "tx-u").unwrap();
    assert_eq!(log.state("main"), placed);
}
