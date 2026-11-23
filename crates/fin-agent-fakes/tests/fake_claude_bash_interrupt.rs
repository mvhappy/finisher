//! An interrupt while a `Bash` call runs (#395): the shell is stopped before the call's
//! `user-rejected` result is written, as the real CLI stops the command first; a SIGINT after
//! stdin's end is acted on at once; and `onSigint: "exitWithoutResult"` exits 130 with the call's
//! result written and no `result` line (the exit-130 path).
#![cfg(unix)]

mod common;

use std::process::Command;
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value, json};

/// A `Bash` call a user hook runs at once (no answer awaited) that writes its shell's pid to
/// `pid` and then runs for 300 s.
fn running_call(dir: &Dir, extra: Value) -> Value {
    let pid = dir.path("pid");
    let command = format!("echo $$ > '{}'; sleep 300", pid.display());
    let mut script = json!({"steps": [{"expect": "user", "ask": {"tool": "Bash", "bash": true,
        "toolUseId": "toolu_I", "input": {"command": command}, "hookAnswersFirst": true}}]});
    if let (Value::Object(s), Value::Object(x)) = (&mut script, extra) {
        s.extend(x);
    }
    script
}

/// The shell's pid, once it wrote it.
fn shell_pid(dir: &Dir) -> String {
    let p = dir.path("pid");
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(s) = std::fs::read_to_string(&p)
            && s.ends_with('\n')
        {
            return s.trim().to_string();
        }
        assert!(Instant::now() < end, "the shell never started");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

fn sigint(f: &Fake) {
    assert!(
        Command::new("kill")
            .args(["-INT", &f.child.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
}

/// Reads up to the call's `tool_result`.
fn stopped_result(f: &Fake) -> Value {
    loop {
        let v = f.read();
        if v["type"] == "user" && v["message"]["content"][0]["type"] == "tool_result" {
            return v;
        }
    }
}

fn started(f: &mut Fake, dir: &Dir) -> String {
    f.user("go");
    assert_eq!(f.read()["subtype"], "init");
    assert_eq!(f.read()["type"], "assistant");
    assert_eq!(f.read()["request"]["tool_use_id"], "toolu_I");
    shell_pid(dir)
}

fn assert_stopped(v: &Value) {
    assert_eq!(v["message"]["content"][0]["tool_use_id"], "toolu_I");
    assert_eq!(
        v["tool_result_meta"],
        json!([{"id": "toolu_I", "non_execution_kind": "user-rejected"}])
    );
}

#[test]
fn fake_bash_interrupt_stops_the_shell_before_its_result() {
    let dir = Dir::new("bash-int-order");
    let mut f = Fake::start(&dir, Some(running_call(&dir, json!({}))), &[], &[]);
    let pid = started(&mut f, &dir);
    assert!(alive(&pid));
    f.control("int-1", "interrupt");
    let stopped = stopped_result(&f);
    assert!(!alive(&pid), "the shell is gone when its result is written");
    assert_stopped(&stopped);
    loop {
        if f.read()["type"] == "result" {
            break;
        }
    }
    // The interrupted turn's error result makes the exit 1.
    f.finish();
}

#[test]
fn fake_bash_sigint_after_stdin_eof_is_acted_on_at_once() {
    let dir = Dir::new("bash-int-eof");
    let mut f = Fake::start(
        &dir,
        Some(running_call(&dir, json!({"onSigint": "exit"}))),
        &[],
        &[],
    );
    let pid = started(&mut f, &dir);
    f.stdin.take();
    std::thread::sleep(Duration::from_millis(200));
    let t0 = Instant::now();
    sigint(&f);
    assert_stopped(&stopped_result(&f));
    loop {
        if f.read()["type"] == "result" {
            break;
        }
    }
    assert_eq!(f.child.wait().unwrap().code(), Some(130));
    assert!(
        t0.elapsed() < Duration::from_secs(10),
        "not held back by the command"
    );
    assert!(!alive(&pid));
}

#[test]
fn fake_bash_sigint_exit_without_result() {
    let dir = Dir::new("bash-int-noresult");
    let mut f = Fake::start(
        &dir,
        Some(running_call(&dir, json!({"onSigint": "exitWithoutResult"}))),
        &[],
        &[],
    );
    let pid = started(&mut f, &dir);
    sigint(&f);
    assert_stopped(&stopped_result(&f));
    assert_eq!(f.child.wait().unwrap().code(), Some(130));
    let rest = f.drain();
    assert!(
        rest.iter().all(|l| l["type"] != "result"),
        "no result line: {rest:?}"
    );
    assert!(!alive(&pid));
}
