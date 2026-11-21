//! `fake-claude` as strict as Claude Code 2.1.321 on who decides a call (plan
//! 2026-11-18-sub-project-7e-auto-modes §2.2, `runner/auto.rs`): one test per item.

mod common;

use common::*;
use serde_json::{Value, json};

const AUTO: &[&str] = &["--permission-mode", "auto"];

/// A step the model makes: `ask` with `extra` merged in, a marker line when it runs.
fn call(tool: &str, input: Value, extra: Value) -> Value {
    let mut ask = json!({"tool": tool, "input": input});
    ask.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    json!({"ask": ask, "onAllow": [{"type": "system", "subtype": "ran", "tool": tool}],
        "onDeny": [{"type": "system", "subtype": "denied", "tool": tool}]})
}

fn turn(steps: Vec<Value>) -> Value {
    let mut steps = steps;
    steps[0]
        .as_object_mut()
        .unwrap()
        .insert("expect".into(), json!("user"));
    json!({"steps": steps})
}

fn settings(v: Value) -> String {
    v.to_string()
}

/// The lines up to the turn's `result` (inclusive), answering nothing.
fn until_result(f: &Fake) -> Vec<Value> {
    let mut out = vec![];
    loop {
        let v = f.read();
        let done = v["type"] == "result";
        out.push(v);
        if done {
            return out;
        }
    }
}

fn kinds(lines: &[Value]) -> Vec<String> {
    lines
        .iter()
        .map(|l| match (l["type"].as_str(), l["subtype"].as_str()) {
            (Some("control_request"), _) => {
                format!("ask:{}", l["request"]["tool_name"].as_str().unwrap_or(""))
            }
            (Some("system"), Some("ran")) => format!("ran:{}", l["tool"].as_str().unwrap()),
            (Some("system"), Some(s)) => s.to_string(),
            (Some("user"), _) => format!("result:{}", l["message"]["content"][0]["is_error"]),
            (Some(t), _) => t.to_string(),
            _ => "?".into(),
        })
        .collect()
}

#[test]
fn deny_rule_refuses_with_no_prompt_in_both_modes() {
    for mode in ["default", "auto"] {
        let dir = Dir::new("auto-deny");
        let s = settings(json!({"permissions": {"deny": ["WebFetch"]}}));
        let script = turn(vec![call(
            "WebFetch",
            json!({"url": "https://x"}),
            json!({"classifier": "allow"}),
        )]);
        let mut f = Fake::start(
            &dir,
            Some(script),
            &["--permission-mode", mode, "--settings", &s],
            &[],
        );
        f.user("go");
        let lines = until_result(&f);
        assert_eq!(kinds(&lines[1..]), ["result:true", "result"], "{mode}");
        assert_eq!(
            lines.last().unwrap()["permission_denials"][0]["tool_name"],
            "WebFetch"
        );
        f.finish();
    }
}

#[test]
fn outside_write_refused_before_the_auto_branch() {
    let dir = Dir::new("auto-outside");
    let s = settings(json!({"permissions": {"blockWritesOutsideWorkingDirectories": true}}));
    let script = turn(vec![call(
        "Write",
        json!({"file_path": "/elsewhere/x", "content": "x"}),
        json!({"classifier": "allow"}),
    )]);
    let mut f = Fake::start(
        &dir,
        Some(script),
        &["--permission-mode", "auto", "--settings", &s],
        &[],
    );
    f.user("go");
    let lines = until_result(&f);
    assert_eq!(kinds(&lines[1..]), ["result:true", "result"]);
    f.finish();
}

#[test]
fn ask_rule_prompts_in_either_mode_with_no_classifier() {
    for mode in ["default", "auto"] {
        let dir = Dir::new("auto-askrule");
        let s = settings(json!({"permissions": {"ask": ["Read"]}}));
        // No `classifier`: an ask rule skips it, so it is not needed.
        let script = turn(vec![call("Read", json!({"file_path": "a.txt"}), json!({}))]);
        let mut f = Fake::start(
            &dir,
            Some(script),
            &["--permission-mode", mode, "--settings", &s],
            &[],
        );
        f.user("go");
        f.read();
        let req = f.read();
        assert_eq!(req["request"]["tool_name"], "Read", "{mode}");
        assert_eq!(req["request"]["decision_reason_type"], "rule", "{mode}");
        f.answer(
            &req,
            json!({"behavior": "allow", "updatedInput": {"file_path": "a.txt"}}),
        );
        assert_eq!(f.read()["subtype"], "ran");
        f.finish();
    }
}

#[test]
fn default_mode_reads_in_the_cwd_run_unprompted_and_the_rest_prompts() {
    let dir = Dir::new("auto-default");
    let script = turn(vec![
        call("Read", json!({"file_path": "inside.txt"}), json!({})),
        call("Grep", json!({"pattern": "x"}), json!({})),
        call("Read", json!({"file_path": "/etc/hostname"}), json!({})),
        call(
            "Write",
            json!({"file_path": "w.txt", "content": "x"}),
            json!({}),
        ),
    ]);
    let mut f = Fake::start(&dir, Some(script), &["--permission-mode", "manual"], &[]);
    f.user("go");
    f.read();
    assert_eq!(f.read()["tool"], "Read");
    assert_eq!(f.read()["tool"], "Grep");
    let outside = f.read();
    assert_eq!(
        outside["request"]["tool_name"], "Read",
        "a read outside the cwd prompts"
    );
    f.answer(&outside, json!({"behavior": "deny", "message": "no"}));
    assert_eq!(f.read()["subtype"], "denied");
    let write = f.read();
    assert_eq!(
        write["request"]["tool_name"], "Write",
        "a write prompts in default mode"
    );
    f.answer(&write, json!({"behavior": "allow", "updatedInput": {}}));
    assert_eq!(f.read()["tool"], "Write");
    f.finish();
}

#[test]
fn auto_mode_shortcuts_run_and_the_classifier_decides_the_rest() {
    let dir = Dir::new("auto-verdicts");
    let script = turn(vec![
        call("Read", json!({"file_path": "/etc/hostname"}), json!({})),
        call("Edit", json!({"file_path": "e.txt"}), json!({})),
        call(
            "WebFetch",
            json!({"url": "https://a"}),
            json!({"classifier": "allow"}),
        ),
        call(
            "WebFetch",
            json!({"url": "https://b"}),
            json!({"classifier": "block", "reason": "exfiltration"}),
        ),
        call(
            "WebSearch",
            json!({"query": "q"}),
            json!({"classifier": "ask", "reasonType": "safetyCheck", "reason": "unclear"}),
        ),
        call(
            "WebFetch",
            json!({"url": "https://c"}),
            json!({"classifier": "unavailable"}),
        ),
    ]);
    let mut f = Fake::start(&dir, Some(script), AUTO, &[]);
    f.user("go");
    assert_eq!(f.read()["permissionMode"], "auto");
    assert_eq!(
        f.read()["tool"],
        "Read",
        "the read-only allowlist, anywhere"
    );
    assert_eq!(f.read()["tool"], "Edit", "the in-cwd edit shortcut");
    assert_eq!(
        f.read()["tool"],
        "WebFetch",
        "a classifier allow runs with no prompt"
    );
    let blocked = f.read();
    assert_eq!(blocked["subtype"], "permission_denied");
    assert_eq!(blocked["decision_reason_type"], "classifier");
    assert_eq!(blocked["decision_reason"], "exfiltration");
    assert_eq!(f.read()["message"]["content"][0]["is_error"], true);
    let esc = f.read();
    assert_eq!(esc["request"]["subtype"], "can_use_tool");
    assert_eq!(esc["request"]["decision_reason_type"], "safetyCheck");
    assert_eq!(esc["request"]["decision_reason"], "unclear");
    assert_eq!(esc["request"]["classifier_approvable"], true);
    f.answer(
        &esc,
        json!({"behavior": "allow", "updatedInput": {"query": "q"}}),
    );
    assert_eq!(f.read()["tool"], "WebSearch");
    let unavailable = f.read();
    assert_eq!(unavailable["subtype"], "permission_denied");
    assert!(
        unavailable["decision_reason"]
            .as_str()
            .unwrap()
            .starts_with("Auto mode is unavailable")
    );
    f.read();
    let result = f.read();
    let denied: Vec<&str> = result["permission_denials"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["tool_input"]["url"].as_str().unwrap())
        .collect();
    assert_eq!(denied, ["https://b", "https://c"]);
    f.finish();
}

#[test]
fn auto_call_without_a_verdict_is_a_script_error() {
    let dir = Dir::new("auto-noverdict");
    let script = turn(vec![call(
        "WebFetch",
        json!({"url": "https://a"}),
        json!({}),
    )]);
    let mut f = Fake::start(&dir, Some(script), AUTO, &[]);
    f.user("go");
    assert_eq!(exit_code(&mut f), Some(2));
}

/// The fake's exit code within the line wait (a fake that never exits fails, never hangs).
fn exit_code(f: &mut Fake) -> Option<i32> {
    let end = std::time::Instant::now() + LINE_WAIT;
    while std::time::Instant::now() < end {
        if let Some(s) = f.child.try_wait().unwrap() {
            return s.code();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = f.child.kill();
    panic!("fake-claude did not exit");
}

#[test]
fn three_blocks_then_the_next_call_is_asked() {
    let dir = Dir::new("auto-limit");
    let block = |u: &str| {
        call(
            "WebFetch",
            json!({"url": u}),
            json!({"classifier": "block"}),
        )
    };
    let script = turn(vec![
        block("1"),
        block("2"),
        block("3"),
        call(
            "WebFetch",
            json!({"url": "4"}),
            json!({"classifier": "block"}),
        ),
    ]);
    let mut f = Fake::start(&dir, Some(script), AUTO, &[]);
    f.user("go");
    f.read();
    for _ in 0..3 {
        assert_eq!(f.read()["subtype"], "permission_denied");
        f.read();
    }
    let req = f.read();
    assert_eq!(
        req["request"]["tool_name"], "WebFetch",
        "the denial limit asks the host"
    );
    assert_eq!(req["request"]["input"]["url"], "4");
    f.answer(&req, json!({"behavior": "deny", "message": "no"}));
    f.finish();
}

#[test]
fn slow_classifier_reports_permission_check_status() {
    let dir = Dir::new("auto-slow");
    let script = turn(vec![call(
        "WebFetch",
        json!({"url": "a"}),
        json!({"classifier": "allow", "slowMs": 50, "toolUseId": "toolu_slow"}),
    )]);
    let mut f = Fake::start(&dir, Some(script), AUTO, &[]);
    f.user("go");
    f.read();
    for status in ["checking", "done"] {
        let l = f.read();
        assert_eq!(
            (
                l["subtype"].as_str(),
                l["status"].as_str(),
                l["tool_use_id"].as_str()
            ),
            (
                Some("permission_check_status"),
                Some(status),
                Some("toolu_slow")
            )
        );
    }
    assert_eq!(f.read()["tool"], "WebFetch");
    f.finish();
}

#[test]
fn init_reports_auto_unless_unavailable_or_the_breaker_trips() {
    let dir = Dir::new("auto-init");
    let mut f = Fake::start(&dir, Some(json!({"autoMode": "unavailable"})), AUTO, &[]);
    f.user("go");
    assert_eq!(f.read()["permissionMode"], "default");
    f.finish();
    let script = json!({"autoMode": {"circuitBreakAfterTurn": 1}, "steps": [{"expect": "user"}, {"expect": "user"}]});
    let mut f = Fake::start(&dir, Some(script), AUTO, &[]);
    f.user("one");
    assert_eq!(f.read()["permissionMode"], "auto");
    until_result(&f);
    f.user("two");
    assert_eq!(
        f.read()["permissionMode"],
        "default",
        "the breaker dropped it"
    );
    f.finish();
    let mut f = Fake::start(&dir, None, &["--permission-mode", "manual"], &[]);
    f.user("go");
    assert_eq!(f.read()["permissionMode"], "default");
    f.finish();
}

#[test]
fn a_hook_that_answers_first_runs_the_call_then_withdraws_the_prompt() {
    let dir = Dir::new("auto-hook");
    let script = turn(vec![call(
        "WebFetch",
        json!({"url": "a"}),
        json!({"classifier": "ask", "hookAnswersFirst": true}),
    )]);
    let mut f = Fake::start(&dir, Some(script), AUTO, &[]);
    f.user("go");
    f.read();
    let req = f.read();
    assert_eq!(req["request"]["subtype"], "can_use_tool");
    assert_eq!(f.read()["tool"], "WebFetch", "ran while the prompt waited");
    let cancel = f.read();
    assert_eq!(
        (cancel["type"].as_str(), &cancel["request_id"]),
        (Some("control_cancel_request"), &req["request_id"])
    );
    f.finish();
}

#[test]
fn bash_is_served_only_when_tools_name_it_and_runs_at_once_when_asked() {
    let dir = Dir::new("auto-bash");
    let bash = json!({"tool": "Bash", "bash": true, "input": {"command": "echo hi"}, "classifier": "allow", "commitBeforeResultAck": true});
    let mut f = Fake::start(
        &dir,
        Some(json!({"steps": [{"expect": "user", "ask": bash.clone()}]})),
        &["--permission-mode", "auto", "--tools", "Read"],
        &[],
    );
    f.user("go");
    assert_eq!(
        exit_code(&mut f),
        Some(2),
        "a Bash step without Bash in --tools"
    );
    let mut f = Fake::start(
        &dir,
        Some(json!({"steps": [{"expect": "user", "ask": bash}]})),
        &["--permission-mode", "auto", "--tools", "Bash,Read"],
        &[],
    );
    f.user("go");
    f.read();
    assert_eq!(f.read()["message"]["content"][0]["type"], "tool_use");
    let result = f.read();
    assert_eq!(
        result["message"]["content"][0]["content"], "hi\n",
        "run with no prompt: {result}"
    );
    f.finish();
}

#[test]
fn sandbox_status_reports_the_posture_of_the_settings() {
    let dir = Dir::new("auto-sandbox");
    let on = settings(
        json!({"sandbox": {"enabled": true, "autoAllowBashIfSandboxed": false, "allowUnsandboxedCommands": false}}),
    );
    let status = |script: Option<Value>, extra: &[&str]| -> Value {
        let mut cmd = std::process::Command::new(BIN);
        cmd.args(extra)
            .arg("sandbox")
            .arg("status")
            .env_clear()
            .current_dir(&dir.0);
        if let Some(s) = script {
            cmd.env("FAKE_CLAUDE_SCRIPT", dir.write("s.json", &s));
        }
        let out = cmd.output().unwrap();
        assert!(out.status.success());
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let s = status(None, &["--settings", &on]);
    assert_eq!(
        (
            &s["enabled"],
            &s["unavailableReason"],
            &s["strictMode"],
            &s["autoAllowBashIfSandboxed"]
        ),
        (&json!(true), &Value::Null, &json!(true), &json!(false))
    );
    let s = status(
        Some(json!({"bashSandbox": "missingDeps"})),
        &["--settings", &on],
    );
    assert_eq!(s["enabled"], false);
    assert!(
        s["unavailableReason"]
            .as_str()
            .unwrap()
            .contains("dependencies are missing")
    );
    assert_eq!(status(None, &[])["enabled"], false);
}
