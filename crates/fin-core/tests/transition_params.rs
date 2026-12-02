//! Transition params (arch D47, #314; plan arch-vocabularies Task 5) as replay and restores
//! store them: values canonical as every other op's (`-0.0` stored as `0.0`, so a set and the
//! restore of what it stored are byte-identical), and only the structural cap (256) binds a
//! restore: the client cap (64) is policy.

use crate::common;

use common::*;
use fin_core::{ApplyMode, CoreError, MemIds, Op, Project, TrackRemove, Transition, apply_tx_mode};
use serde_json::{Value, json};

/// `t1`: `c1` [0,4) from 0, `c2` [4,8) from 10 (asset `a1`), so the cut has handles.
fn clips() -> Project {
    with_sourced(&[(4, 0), (4, 10)])
}

fn run(p: &Project, ops: Vec<Op>, mode: ApplyMode) -> Result<fin_core::Applied, CoreError> {
    apply_tx_mode(p, &tx(ops), &mut MemIds::after(p), mode)
}

fn set(kind: &str, params: Value) -> Op {
    serde_json::from_value(json!({
        "op": "transition.set", "id": "$tr", "track": "t1", "between": ["c1", "c2"],
        "kind": kind, "duration": "1", "params": params
    }))
    .unwrap()
}

fn the_transition(p: &Project) -> &Transition {
    &p.timelines[0].tracks[0].transitions[0]
}

fn many(n: usize) -> Value {
    Value::Object((0..n).map(|i| (format!("p{i}"), json!(1.0))).collect())
}

#[test]
fn a_negative_zero_param_is_stored_as_zero_and_restores_byte_identical() {
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let set = run(
            &clips(),
            vec![set("@acme/fx:wipe", json!({ "a": -0.0 }))],
            mode,
        )
        .unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        let params = serde_json::to_string(&the_transition(&set.project).params).unwrap();
        assert_eq!(params, r#"{"a":0.0}"#, "{mode:?}");
        let rm: Op = TrackRemove {
            track: "t1".into(),
            with_items: true,
        }
        .into();
        let gone = run(&set.project, vec![rm], ApplyMode::Internal).unwrap();
        let back = undo(&gone);
        assert_eq!(
            serde_json::to_string(&back).unwrap(),
            serde_json::to_string(&set.project).unwrap(),
            "{mode:?}: set, remove the track, undo"
        );
    }
}

/// A client tx's params are canonical before they are applied or hashed (`alias::normalize`).
#[test]
fn a_client_tx_normalizes_transition_params() {
    let mut t = tx(vec![set("@acme/fx:wipe", json!({ "a": -0.0 }))]);
    t = fin_core::normalize(t).unwrap();
    let Op::TransitionSet(s) = &t.ops[0] else {
        panic!("not a set");
    };
    assert_eq!(serde_json::to_string(&s.params).unwrap(), r#"{"a":0.0}"#);
}

#[test]
fn a_restore_past_the_client_cap_applies_and_past_the_structural_cap_is_refused() {
    let placed = run(
        &clips(),
        vec![set("@acme/fx:wipe", many(65))],
        ApplyMode::Replay,
    )
    .unwrap()
    .project;
    assert_eq!(the_transition(&placed).params.len(), 65);
    let rm: Op = TrackRemove {
        track: "t1".into(),
        with_items: true,
    }
    .into();
    let gone = run(&placed, vec![rm], ApplyMode::Internal).unwrap();
    let restore = gone.inverse.clone();
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let back =
            run(&gone.project, restore.clone(), mode).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        assert_eq!(back.project, placed, "{mode:?}: 65 params come back");
        let mut over = restore.clone();
        let Op::TrackRestore(r) = &mut over[0] else {
            panic!("not a track.restore: {over:?}");
        };
        r.track.transitions[0].params = serde_json::from_value(many(257)).unwrap();
        // A restored track's transitions are judged whole (`TRANSITION_INVALID`).
        let e = run(&gone.project, over, mode).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["transition"]),
            ("TRANSITION_INVALID", &json!("tr1")),
            "{mode:?}: {e:?}"
        );
    }
    // A client may not set more than 64.
    let e = run(&clips(), vec![set("dissolve", many(65))], ApplyMode::Client).unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
}
