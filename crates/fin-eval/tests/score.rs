//! `fin-eval score` (plan 7H Task 5): a task, a snapshot and a run record in; a `Score` out.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use fin_core::{Rational, new_project};
use fin_eval::task::{ResultStatus, Score};
use serde_json::{Value, json};

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!("fin-eval-score-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn put(&self, name: &str, v: &Value) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, v.to_string()).unwrap();
        p
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn task() -> Value {
    json!({
        "v": 1, "id": "empty-cut", "title": "t", "kind": "structure", "catches": "x", "brief": "b",
        "fixtures": [], "setup": [], "mode": "edit", "role": "editor", "budget": {},
        "checks": [
            {"id": "no-clips", "required": true,
             "pred": {"type": "itemCount", "kind": "clip", "op": "eq", "n": 0}},
            {"id": "one-clip", "required": false,
             "pred": {"type": "itemCount", "kind": "clip", "op": "eq", "n": 1}},
        ],
        "oracle": [],
    })
}

fn snapshot() -> Value {
    let p = new_project("p1".into(), "Demo".into(), Rational::from_int(30)).unwrap();
    serde_json::to_value(p).unwrap()
}

fn record(stop: &str, status_reason: Option<&str>) -> Value {
    let mut session = json!({
        "id": "s1", "harness": "fake", "provider": "fake", "status": "idle",
        "createdAt": 1_000, "endedAt": 9_000,
        "usage": {"input": 10, "output": 2, "cacheRead": 0, "cacheWrite": 0, "reasoning": 0,
                  "moneyMicros": 0, "costBasis": "free"}
    });
    if let Some(r) = status_reason {
        session["statusReason"] = json!(r);
    }
    json!({
        "v": 1, "session": session,
        "runs": [{"seq": 1, "trigger": "prompt", "status": "completed", "startedAt": 1_000,
                  "endedAt": 4_000, "stopReason": stop}],
        "nodes": [{"seq": 1, "kind": "usage"}, {"seq": 2, "kind": "usage"}],
        "txs": [], "outcomes": [], "approvals": []
    })
}

fn score(args: &[(&str, &Path)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_fin-eval"));
    c.arg("score");
    for (k, v) in args {
        c.arg(format!("--{k}")).arg(v);
    }
    c.output().unwrap()
}

#[test]
fn score_passes_a_known_run() {
    let d = Dir::new("pass");
    let out = score(&[
        ("task", &d.put("task.json", &task())),
        ("snapshot", &d.put("snap.json", &snapshot())),
        ("record", &d.put("record.json", &record("endTurn", None))),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s: Score = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(s.task, "empty-cut");
    assert_eq!(s.status, ResultStatus::Ok);
    assert!(s.success);
    assert_eq!(s.checks.len(), 2);
    assert!(s.checks[0].pass && !s.checks[1].pass);
    assert!(s.process.success);
    assert_eq!((s.process.model_calls, s.process.tokens), (2, 12));
    assert_eq!(s.process.stop_reason.as_deref(), Some("endTurn"));
}

#[test]
fn score_fails_a_required_check() {
    let d = Dir::new("fail");
    let mut t = task();
    t["checks"][0]["pred"]["n"] = json!(3);
    let out = score(&[
        ("task", &d.put("task.json", &t)),
        ("snapshot", &d.put("snap.json", &snapshot())),
        ("record", &d.put("record.json", &record("endTurn", None))),
    ]);
    let s: Score = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(s.status, ResultStatus::Ok);
    assert!(!s.success && !s.process.success);
    assert!(s.checks[0].reason.contains('0'), "{}", s.checks[0].reason);
}

#[test]
fn score_marks_an_infra_record() {
    let d = Dir::new("infra");
    let out = score(&[
        ("task", &d.put("task.json", &task())),
        ("snapshot", &d.put("snap.json", &snapshot())),
        (
            "record",
            &d.put("record.json", &record("endTurn", Some("PROVIDER_AUTH"))),
        ),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s: Score = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(s.status, ResultStatus::Infra);
    assert!(!s.success && s.checks.is_empty(), "{s:?}");
}

#[test]
fn score_infra_needs_no_snapshot() {
    let d = Dir::new("infra-nosnap");
    let out = score(&[
        ("task", &d.put("task.json", &task())),
        (
            "record",
            &d.put("record.json", &record("endTurn", Some("serverRestart"))),
        ),
    ]);
    let s: Score = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(s.status, ResultStatus::Infra);
}

#[test]
fn score_task_error_exits_non_zero() {
    let d = Dir::new("taskerr");
    let mut t = task();
    // A quote that occurs twice, with no `occurrence`, is ambiguous: the task is wrong.
    t["checks"][0]["pred"] = json!({"type": "wordsKept", "quote": "hi"});
    let words = json!([
        {"asset": "a1", "id": "w1", "startUs": 0, "endUs": 100, "text": "hi"},
        {"asset": "a1", "id": "w2", "startUs": 200, "endUs": 300, "text": "hi"},
    ]);
    let out = score(&[
        ("words", &d.put("words.json", &words)),
        ("task", &d.put("task.json", &t)),
        ("snapshot", &d.put("snap.json", &snapshot())),
        ("record", &d.put("record.json", &record("endTurn", None))),
    ]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty(), "no Score on a task error");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no-clips"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn score_without_a_snapshot_is_a_usage_error_for_an_ok_record() {
    let d = Dir::new("nosnap");
    let out = score(&[
        ("task", &d.put("task.json", &task())),
        ("record", &d.put("record.json", &record("endTurn", None))),
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--snapshot"));
}

#[test]
fn score_a_reference_without_words_is_an_optional_failed_check() {
    let d = Dir::new("noref");
    let out = score(&[
        ("task", &d.put("task.json", &task())),
        ("snapshot", &d.put("snap.json", &snapshot())),
        ("record", &d.put("record.json", &record("endTurn", None))),
        (
            "reference",
            &d.put(
                "reference.json",
                &json!({"keep": [{"asset": "a1", "ranges": [[0, 1]]}]}),
            ),
        ),
    ]);
    let s: Score = serde_json::from_slice(&out.stdout).unwrap();
    assert!(s.word_f1.is_none());
    let c = s.checks.last().unwrap();
    assert_eq!(
        (c.id.as_str(), c.required, c.pass),
        ("word-f1", false, false)
    );
    assert!(s.success, "an optional check never fails the task");
}

#[test]
fn score_exit_codes_tell_a_task_error_a_usage_error_and_an_input_error_apart() {
    let d = Dir::new("exit");
    let code = |o: &Output| o.status.code();
    // 3: an input file that is missing or unreadable (the task, the snapshot, the record).
    let missing = d.0.join("nope.json");
    let ok_task = d.put("task.json", &task());
    let ok_snap = d.put("snap.json", &snapshot());
    let ok_rec = d.put("record.json", &record("endTurn", None));
    for args in [
        vec![
            ("task", &missing),
            ("record", &ok_rec),
            ("snapshot", &ok_snap),
        ],
        vec![
            ("task", &ok_task),
            ("record", &missing),
            ("snapshot", &ok_snap),
        ],
        vec![
            ("task", &ok_task),
            ("record", &ok_rec),
            ("snapshot", &missing),
        ],
        vec![("task", &ok_task), ("record", &ok_rec), ("snapshot", &d.0)],
    ] {
        let args: Vec<(&str, &Path)> = args.into_iter().map(|(k, v)| (k, v.as_path())).collect();
        let out = score(&args);
        assert_eq!(
            code(&out),
            Some(3),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stdout.is_empty());
    }
    // 1: a task error (a check that is itself wrong).
    let mut t = task();
    t["checks"][0]["pred"] = json!({"type": "wordsKept", "quote": "hi"});
    let words = json!([
        {"asset": "a1", "id": "w1", "startUs": 0, "endUs": 100, "text": "hi"},
        {"asset": "a1", "id": "w2", "startUs": 200, "endUs": 300, "text": "hi"},
    ]);
    let out = score(&[
        ("task", &d.put("bad-task.json", &t)),
        ("words", &d.put("words.json", &words)),
        ("snapshot", &ok_snap),
        ("record", &ok_rec),
    ]);
    assert_eq!(
        code(&out),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // 2: a usage error (no --record; an unknown option; a missing snapshot for an ok record).
    let out = score(&[("task", &ok_task)]);
    assert_eq!(code(&out), Some(2));
    let out = score(&[("task", &ok_task), ("record", &ok_rec)]);
    assert_eq!(
        code(&out),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = Command::new(env!("CARGO_BIN_EXE_fin-eval"))
        .args(["score", "--bogus", "x"])
        .output()
        .unwrap();
    assert_eq!(code(&out), Some(2));
    // The help documents all three.
    let help = String::from_utf8_lossy(&out.stderr);
    for line in ["1 ", "2 ", "3 "] {
        assert!(help.contains(&format!("exit {line}")), "{help}");
    }
}
