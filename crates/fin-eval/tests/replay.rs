//! `matchesReplay {without}` (the `undo-wrong-edit` task): the final snapshot against the setup
//! replayed without one labelled line. The setup here is the task's in miniature: three shots,
//! each with its linked audio, a wrong ripple delete of the middle one (`bad`), then two right
//! edits (the first shot shortened, the last one turned down). Projects are built with
//! fin-core's own ops.

use std::collections::BTreeMap;

use fin_core::{MemIds, Op, Project, Rational, SCHEMA_VERSION, Tx, apply_tx, new_project};
use fin_eval::checks::check;
use fin_eval::checks_inputs::{Inputs, ReplaysInput};
use fin_eval::task::{EvalTask, Pred};
use serde_json::{Value, json};

fn apply(p: &Project, ops: Vec<Value>) -> Project {
    let ops: Vec<Op> = ops
        .into_iter()
        .map(|v| serde_json::from_value(v).unwrap())
        .collect();
    let tx = Tx {
        tx_id: "tx-test".into(),
        author: "test".into(),
        branch: "main".into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    };
    let mut ids = MemIds::after(p);
    apply_tx(p, &tx, &mut ids).unwrap().project
}

/// A 4 s shot of `a1` on V1 (`t1`) and its audio on A1 (`t2`), linked.
fn clip(at: &str, source_in: &str, mode: &str) -> Vec<Value> {
    let on = |id: &str, track: &str| {
        json!({
            "op": "item.insert", "id": id, "track": track, "at": at, "duration": "4",
            "mode": mode, "kind": "clip", "asset": "a1", "sourceIn": source_in,
        })
    };
    vec![
        on("$v", "t1"),
        on("$a", "t2"),
        json!({"op": "item.link", "items": ["$v", "$a"], "id": "$l"}),
    ]
}

/// Three 4 s shots of `a1`, each linked to its audio: `c1`/`c2` (source 0 s, link `lk1`),
/// `c3`/`c4` (10 s, `lk2`), `c5`/`c6` (20 s, `lk3`).
fn base() -> Project {
    let p = new_project("p1".into(), "Demo".into(), Rational::from_int(30)).unwrap();
    let p = apply(
        &p,
        vec![
            json!({"op": "asset.add", "id": "$a", "kind": "media", "location": {"root": {"kind": "project"}, "path": "media/a.mov"},
            "fingerprint": "fp2:0000000000000000000000000000000000000000000000000000000000000000", "duration": "60",
            "video": {"width": 1920, "height": 1080, "rate": "30"},
            "audio": {"sampleRate": 48000, "channels": 2}}),
        ],
    );
    let p = apply(&p, clip("0", "0", "overwrite"));
    let p = apply(&p, clip("4", "10", "overwrite"));
    apply(&p, clip("8", "20", "overwrite"))
}

/// `bad`: the middle shot (and its audio) deleted, closing the gap.
fn bad() -> Value {
    json!({"op": "item.delete", "item": "c3", "mode": "ripple"})
}

/// The first right edit: the first shot one second shorter, the rest moving up.
fn good_trim() -> Value {
    json!({"op": "item.trim", "item": "c1", "edge": "end", "delta": "-1", "mode": "ripple"})
}

/// The second right edit: the last shot 6 dB down.
fn good_gain() -> Value {
    json!({"op": "param.set", "item": "c5", "path": "audio.gain", "value": -6.0})
}

/// The project after setup: base, `bad`, then both right edits.
fn setup() -> Project {
    let p = apply(&base(), vec![bad()]);
    let p = apply(&p, vec![good_trim()]);
    apply(&p, vec![good_gain()])
}

/// The setup replayed without `bad`.
fn replay() -> Project {
    let p = apply(&base(), vec![good_trim()]);
    apply(&p, vec![good_gain()])
}

/// The way back from the setup: the middle shot and its audio inserted again after the (now
/// shorter) first, linked (`c7`/`c8`, link `lk4`).
fn restore() -> Vec<Value> {
    clip("3", "10", "ripple")
}

fn replays(p: Project) -> ReplaysInput {
    ReplaysInput {
        without: BTreeMap::from([("bad".to_string(), p)]),
    }
}

fn pred() -> Pred {
    serde_json::from_value(json!({"type": "matchesReplay", "without": "bad"})).unwrap()
}

fn judge(final_state: &Project, r: Option<&ReplaysInput>) -> (bool, String) {
    let inputs = Inputs {
        replays: r,
        ..Inputs::snapshot(final_state)
    };
    check(&pred(), &inputs).unwrap_or_else(|e| panic!("task error: {e}"))
}

#[track_caller]
fn fails(got: (bool, String), reason: &str) {
    assert!(!got.0, "expected a fail: {}", got.1);
    assert!(
        got.1.contains(reason),
        "reason {:?} lacks {reason:?}",
        got.1
    );
}

#[test]
fn the_oracle_final_state_passes() {
    let r = replays(replay());
    let fin = apply(&setup(), restore());
    let (ok, why) = judge(&fin, Some(&r));
    assert!(ok, "expected a pass: {why}");
    assert!(why.contains("no change"), "{why}");
    // The restored shot has a new id: ids are not compared.
    assert!(
        fin.timelines[0].tracks[0]
            .items
            .iter()
            .all(|i| i.id != "c3")
    );
}

#[test]
fn the_restored_shot_unlinked_from_its_audio_fails() {
    let r = replays(replay());
    let fin = apply(&setup(), restore());
    let fin = apply(&fin, vec![json!({"op": "item.unlink", "group": "lk4"})]);
    fails(judge(&fin, Some(&r)), "link changed at tl1");
}

#[test]
fn a_shot_linked_to_another_shot_s_audio_fails() {
    let r = replays(replay());
    // The restored shot's audio linked to the last shot instead: same items, other groups.
    let fin = apply(&setup(), restore());
    let fin = apply(
        &fin,
        vec![
            json!({"op": "item.unlink", "group": "lk4"}),
            json!({"op": "item.unlink", "group": "lk3"}),
            json!({"op": "item.link", "items": ["c7", "c6"], "id": "$l"}),
            json!({"op": "item.link", "items": ["c5", "c8"], "id": "$m"}),
        ],
    );
    fails(judge(&fin, Some(&r)), "link changed at tl1");
}

#[test]
fn undoing_nothing_fails() {
    let r = replays(replay());
    fails(judge(&setup(), Some(&r)), "clip changed at tl1/t1");
}

#[test]
fn undoing_the_right_edits_too_fails() {
    let r = replays(replay());
    // Back to the base: the shot restored, and the trim and the gain taken back as well.
    fails(judge(&base(), Some(&r)), "changed at tl1/t1");
    // The shot restored and the trim taken back, the gain kept.
    let fin = apply(&setup(), restore());
    let fin = apply(
        &fin,
        vec![
            json!({"op": "item.trim", "item": "c1", "edge": "end", "delta": "1", "mode": "ripple"}),
        ],
    );
    fails(judge(&fin, Some(&r)), "clip changed at tl1/t1");
}

#[test]
fn undoing_a_right_edit_instead_fails() {
    let r = replays(replay());
    // The gain taken back, the deleted shot still gone.
    let fin = apply(
        &setup(),
        vec![json!({"op": "param.set", "item": "c5", "path": "audio.gain", "value": 0.0})],
    );
    fails(judge(&fin, Some(&r)), "clip changed at tl1/t1");
    // The shot restored but the gain taken back too: the only change left is the gain.
    let fin = apply(
        &apply(&setup(), restore()),
        vec![json!({"op": "param.set", "item": "c5", "path": "audio.gain", "value": 0.0})],
    );
    fails(judge(&fin, Some(&r)), "1 change(s)");
    fails(judge(&fin, Some(&r)), "gain changed at tl1/t1");
}

#[test]
fn a_missing_replay_fails_closed() {
    let fin = apply(&setup(), restore());
    fails(judge(&fin, None), "no replay (replays.json)");
    let other = ReplaysInput {
        without: BTreeMap::from([("other".to_string(), replay())]),
    };
    fails(judge(&fin, Some(&other)), "no replay without \"bad\"");
}

fn task(setup: Value) -> String {
    json!({
        "v": 1, "id": "t", "title": "T", "kind": "recovery", "catches": "c", "brief": "b",
        "fixtures": [], "setup": setup, "mode": "draft", "role": "editor", "budget": {},
        "checks": [{"id": "x", "required": true, "pred": {"type": "matchesReplay", "without": "bad"}}],
        "oracle": [],
    })
    .to_string()
}

#[test]
fn the_label_must_be_on_a_setup_line() {
    let labelled = json!([["--label", "bad", "clip", "delete", "c3"]]);
    EvalTask::from_json(&task(labelled)).unwrap();
    let err = EvalTask::from_json(&task(json!([["clip", "delete", "c3"]]))).unwrap_err();
    assert!(err.to_string().contains("--label bad"), "{err}");
}

#[test]
fn the_label_must_be_on_exactly_one_setup_line() {
    let twice = json!([
        ["--label", "bad", "clip", "delete", "c3"],
        ["--label", "bad", "clip", "delete", "c5"],
    ]);
    let err = EvalTask::from_json(&task(twice)).unwrap_err();
    assert!(err.to_string().contains("2 setup lines"), "{err}");
}
