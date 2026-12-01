//! The `EvalTask` v1 schema (plan 7H Decision 1): what a `task.json` may say, and what it may not.

use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

use fin_eval::task::{EvalTask, Pred, Score};
use serde_json::{Value, json};

/// A task using every field, with one check per predicate shape it can reach in a task file.
fn sample() -> Value {
    json!({
        "v": 1,
        "id": "title-card",
        "title": "Title card",
        "kind": "structure",
        "catches": "Creating a graphic item and setting its exact text.",
        "brief": "Add a three second title card at the start reading Hello.",
        "fixtures": [{ "ref": "gen-tone", "as": "tone.wav" }],
        "setup": [["project", "new", "--name", "eval"], ["import", "tone.wav"]],
        "mode": "edit",
        "role": "editor",
        "budget": { "tokens": 200000, "wallMs": 600000, "modelCallsPerRun": 40 },
        "approvals": "deny",
        "words": { "source": "fixture", "fixture": "words-a" },
        "checks": [
            { "id": "card", "required": true,
              "pred": { "type": "itemAt", "kind": "graphic", "range": { "startUs": 0, "endUs": 3000000 }, "tolFrames": 1 } },
            { "id": "text", "required": true,
              "pred": { "type": "textEquals", "selector": "graphic:0", "text": "Hello" } },
            { "id": "quiet", "required": false, "pred": { "type": "noFiller" } }
        ],
        "reference": "reference.json",
        "needs": ["8C"],
        "fonts": ["inter"],
        "oracle": [["add", "graphic", "--text", "Hello"]]
    })
}

fn parse(v: &Value) -> Result<EvalTask, String> {
    EvalTask::from_json(&v.to_string()).map_err(|e| e.to_string())
}

#[test]
fn task_round_trips() {
    let task = parse(&sample()).expect("the sample is a valid task");
    assert_eq!(task.id, "title-card");
    assert_eq!(task.checks.len(), 3);
    assert_eq!(task.fixtures[0].r#ref, "gen-tone");
    assert_eq!(task.fixtures[0].r#as, "tone.wav");
    let again = EvalTask::from_json(&serde_json::to_string(&task).unwrap()).unwrap();
    assert_eq!(task, again);
    // What is written is what was read, field for field.
    assert_eq!(serde_json::to_value(&task).unwrap(), sample());
}

#[test]
fn task_refuses_unknown_key() {
    let mut top = sample();
    top["extra"] = json!(1);
    let err = parse(&top).unwrap_err();
    assert!(err.contains("unknown field `extra`"), "{err}");

    let mut nested = sample();
    nested["budget"]["dollars"] = json!(3);
    assert!(
        parse(&nested)
            .unwrap_err()
            .contains("unknown field `dollars`")
    );

    let mut in_pred = sample();
    in_pred["checks"][0]["pred"]["slop"] = json!(2);
    assert!(
        parse(&in_pred)
            .unwrap_err()
            .contains("unknown field `slop`")
    );

    let mut in_check = sample();
    in_check["checks"][0]["weight"] = json!(2);
    assert!(
        parse(&in_check)
            .unwrap_err()
            .contains("unknown field `weight`")
    );
}

#[test]
fn task_refuses_v2() {
    for v in [json!(2), json!(0)] {
        let mut task = sample();
        task["v"] = v;
        let err = parse(&task).unwrap_err();
        assert!(err.contains("task version"), "{err}");
    }
    let mut missing = sample();
    missing.as_object_mut().unwrap().remove("v");
    assert!(parse(&missing).unwrap_err().contains("missing field `v`"));
}

#[test]
fn task_needs_catches() {
    let mut absent = sample();
    absent.as_object_mut().unwrap().remove("catches");
    assert!(
        parse(&absent)
            .unwrap_err()
            .contains("missing field `catches`")
    );
    for blank in ["", "   ", "\n"] {
        let mut task = sample();
        task["catches"] = json!(blank);
        let err = parse(&task).unwrap_err();
        assert!(err.contains("`catches`"), "{err}");
    }
}

#[test]
fn task_fonts_are_catalog_entry_ids() {
    // `fonts` names font catalog entries (`[a-z0-9-]`), each once; none is the default.
    let mut none = sample();
    none.as_object_mut().unwrap().remove("fonts");
    assert!(parse(&none).unwrap().fonts.is_empty());
    assert_eq!(parse(&sample()).unwrap().fonts, vec!["inter".to_string()]);
    for (bad, why) in [
        (json!(["Inter"]), "not a catalog entry id"),
        (json!([""]), "not a catalog entry id"),
        (json!(["../inter"]), "not a catalog entry id"),
        (json!(["inter", "inter"]), "twice"),
    ] {
        let mut t = sample();
        t["fonts"] = bad.clone();
        let err = parse(&t).unwrap_err();
        assert!(err.contains(why), "{bad}: {err}");
    }
}

#[test]
fn task_refuses_empty_checks() {
    let mut task = sample();
    task["checks"] = json!([]);
    let err = parse(&task).unwrap_err();
    assert!(err.contains("`checks` is empty"), "{err}");
}

#[test]
fn task_refuses_no_required_check() {
    let mut task = sample();
    for c in task["checks"].as_array_mut().unwrap() {
        c["required"] = json!(false);
    }
    let err = parse(&task).unwrap_err();
    assert!(err.contains("no check is `required: true`"), "{err}");
}

#[test]
fn task_refuses_duplicate_check_ids() {
    let mut task = sample();
    task["checks"][2]["id"] = json!("card");
    let err = parse(&task).unwrap_err();
    assert!(err.contains("check id \"card\" is used twice"), "{err}");
}

/// The sixteen predicates of Decision 7 and `matchesReplay`, no more: a new one is added in
/// `checks.rs` with tests (and here), never invented in a task file.
const PREDS: [&str; 17] = [
    "itemCount",
    "itemAt",
    "duration",
    "timelineFormat",
    "transitionAll",
    "captionCoverage",
    "captionText",
    "textEquals",
    "gainBelow",
    "wordsKept",
    "wordsDropped",
    "noFiller",
    "speakerKept",
    "noOverflow",
    "unchangedExcept",
    "onlyUndone",
    "matchesReplay",
];

#[test]
fn pred_set_is_closed() {
    let schema = serde_json::to_value(schemars::schema_for!(Pred)).unwrap();
    let names: BTreeSet<String> = schema["oneOf"]
        .as_array()
        .expect("Pred is a tagged union")
        .iter()
        .map(|v| {
            v["properties"]["type"]["const"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(names, PREDS.iter().map(|s| s.to_string()).collect());

    let mut task = sample();
    task["checks"][0]["pred"] = json!({ "type": "visuallyNice" });
    let err = parse(&task).unwrap_err();
    assert!(err.contains("unknown variant `visuallyNice`"), "{err}");

    // Each name is accepted with its fields, and only with them.
    let range = json!({ "startUs": 0, "endUs": 1000000 });
    let each = [
        json!({"type": "itemCount", "kind": "clip", "track": "V1", "op": "eq", "n": 5}),
        json!({"type": "itemAt", "kind": "graphic", "range": range, "tolFrames": 1}),
        json!({"type": "duration", "targetUs": 2000000, "tolUs": 500000}),
        json!({"type": "timelineFormat", "width": 1080, "height": 1920}),
        json!({"type": "transitionAll", "kind": "crossfade", "durationFrames": 12}),
        json!({"type": "captionCoverage", "range": range, "min": 0.95}),
        json!({"type": "captionText", "range": range, "text": "a b"}),
        json!({"type": "textEquals", "selector": "graphic:0", "text": "Hello"}),
        json!({"type": "gainBelow", "track": "A1", "range": range, "db": -60.0}),
        json!({"type": "wordsKept", "quote": "the end", "occurrence": 2}),
        json!({"type": "wordsDropped", "quote": "the end"}),
        json!({"type": "noFiller"}),
        json!({"type": "speakerKept", "speaker": "PM", "minKept": 0.9, "maxOthers": 0.1}),
        json!({"type": "noOverflow"}),
        json!({"type": "unchangedExcept", "kinds": ["gain"]}),
        json!({"type": "onlyUndone", "label": "bad"}),
        json!({"type": "matchesReplay", "without": "bad"}),
    ];
    assert_eq!(each.len(), PREDS.len());
    for (pred, name) in each.iter().zip(PREDS) {
        assert_eq!(pred["type"], name);
        let mut t = sample();
        t["checks"][0]["pred"] = pred.clone();
        t["setup"] = json!([["--label", "bad", "import", "tone.wav"]]);
        let task = parse(&t).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            serde_json::to_value(&task.checks[0].pred).unwrap(),
            *pred,
            "{name} round trip"
        );
    }
}

#[test]
fn score_round_trips_and_status_is_closed() {
    let score = json!({
        "task": "title-card", "checks": [{ "id": "card", "required": true, "pass": false, "reason": "no graphic item in 0..3 s" }],
        "success": false, "wordF1": { "precision": 1.0, "recall": 0.5, "f1": 0.6666666666666666 },
        "process": { "success": false, "modelCalls": 3, "toolCalls": 7, "finErrors": { "CAPTION_OVERFLOW": 1 },
                     "retries": 1, "undos": 0, "tokens": 1200, "costBasis": "subscription", "wallMs": 9000,
                     "approvalsAsked": 0, "stopReason": "end", "budgetStop": false },
        "status": "ok"
    });
    let parsed: Score = serde_json::from_value(score.clone()).expect("a score reads back");
    assert_eq!(serde_json::to_value(&parsed).unwrap(), score);
    for status in ["ok", "infra", "skipped"] {
        let mut s = score.clone();
        s["status"] = json!(status);
        serde_json::from_value::<Score>(s).unwrap();
    }
    let mut bad = score;
    bad["status"] = json!("flaky");
    assert!(serde_json::from_value::<Score>(bad).is_err());
}

#[test]
fn check_task_validates_a_task_directory() {
    let dir = std::env::temp_dir().join(format!("fin-eval-check-task-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let run = |dir: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_fin-eval"))
            .arg("check-task")
            .arg(dir)
            .output()
            .unwrap()
    };
    fs::write(dir.join("task.json"), sample().to_string()).unwrap();
    fs::write(dir.join("reference.json"), "{}").unwrap();
    let ok = run(&dir);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "ok");

    let mut bad = sample();
    bad["catches"] = json!("");
    fs::write(dir.join("task.json"), bad.to_string()).unwrap();
    let out = run(&dir);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("`catches`"));

    fs::write(dir.join("task.json"), sample().to_string()).unwrap();
    fs::remove_file(dir.join("reference.json")).unwrap();
    let out = run(&dir);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("reference.json"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn score_without_its_files_is_a_usage_error() {
    // `score` itself is covered by tests/score.rs; without --task and --record it is usage (2).
    let out = Command::new(env!("CARGO_BIN_EXE_fin-eval"))
        .arg("score")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--task"));
}

#[test]
fn archive_is_ignored() {
    // AGENTS.md: spikes, evaluations and eval results live in `archive/`, which git ignores.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for path in [
        "archive/evals/ledger.json",
        "archive/evals/2026-11-17/run/summary.md",
    ] {
        let out = Command::new("git")
            .args(["check-ignore", "-q", path])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(out.status.success(), "{path} must be git-ignored");
    }
}
