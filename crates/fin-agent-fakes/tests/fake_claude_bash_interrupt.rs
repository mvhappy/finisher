//! An interrupt while a `Bash` call runs (#395): the shell is stopped before the call's
//! `user-rejected` result is written, as the real CLI stops the command first; a SIGINT after
//! stdin's end is acted on at once; and `onSigint: "exitWithoutResult"` exits 130 with the call's
//! result written and no `result` line (the exit-130 path).
#![cfg(unix)]

mod common;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value, json};

/// A `Bash` call a user hook runs at once (no answer awaited): the shell writes its pid to `pid`
/// and becomes `sleep 300` (`exec`), so that pid is the whole workload.
fn running_call(dir: &Dir, extra: Value) -> Value {
    let pid = dir.path("pid");
    let command = format!("echo $$ > '{}'; exec sleep 300", pid.display());
    let mut script = json!({"steps": [{"expect": "user", "ask": {"tool": "Bash", "bash": true,
        "toolUseId": "toolu_I", "input": {"command": command}, "hookAnswersFirst": true}}]});
    if let (Value::Object(s), Value::Object(x)) = (&mut script, extra) {
        s.extend(x);
    }
    script
}

/// When `pid` started (`ps -o lstart=`), if it is running.
fn started_at(pid: &str) -> Option<String> {
    let out = Command::new("ps")
        .args(["-o", "lstart=", "-p", pid])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !s.is_empty()).then_some(s)
}

/// The command's pid; killed on drop if it is still that process (its start time unchanged),
/// also when an assertion failed.
struct Workload {
    pid: String,
    start: Option<String>,
}

impl Drop for Workload {
    fn drop(&mut self) {
        if self.start.is_some() && started_at(&self.pid) == self.start {
            let _ = Command::new("kill").args(["-KILL", &self.pid]).status();
        }
    }
}

/// The command's pid, once the shell wrote it.
fn workload(dir: &Dir) -> Workload {
    let p = dir.path("pid");
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(s) = std::fs::read_to_string(&p)
            && s.ends_with('\n')
        {
            let pid = s.trim().to_string();
            let start = started_at(&pid);
            return Workload { pid, start };
        }
        assert!(Instant::now() < end, "the shell never started");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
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

/// Whether `v` is the host's answer to a control request (the interrupt's).
fn is_answer(v: &Value) -> bool {
    v["type"] == "control_response"
}

/// Reads up to the call's `tool_result`: before it only control answers may come (no `result`).
fn stopped_result(f: &Fake) -> Value {
    loop {
        let v = f.read();
        if v["type"] == "user" && v["message"]["content"][0]["type"] == "tool_result" {
            return v;
        }
        assert!(is_answer(&v), "before the stopped result: {v}");
    }
}

/// After the stopped result: the CLI's interrupt note, then (unless `exited`) the turn's
/// `result`; nothing else but control answers.
fn assert_after_stopped(f: &Fake, result: bool) {
    let rest: Vec<Value> = if result {
        let mut out = vec![];
        loop {
            let v = f.read();
            let end = v["type"] == "result";
            out.push(v);
            if end {
                break out;
            }
        }
    } else {
        f.drain()
    };
    let rest: Vec<&Value> = rest.iter().filter(|v| !is_answer(v)).collect();
    let want = if result { 2 } else { 1 };
    assert_eq!(rest.len(), want, "after the stopped result: {rest:?}");
    assert_eq!(
        rest[0]["message"]["content"][0]["text"],
        "[Request interrupted by user for tool use]"
    );
    if result {
        assert_eq!(rest[1]["subtype"], "error_during_execution");
    }
}

fn started(f: &mut Fake, dir: &Dir) -> Workload {
    f.user("go");
    assert_eq!(f.read()["subtype"], "init");
    assert_eq!(f.read()["type"], "assistant");
    assert_eq!(f.read()["request"]["tool_use_id"], "toolu_I");
    workload(dir)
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
    let w = started(&mut f, &dir);
    assert!(alive(&w.pid));
    f.control("int-1", "interrupt");
    let stopped = stopped_result(&f);
    assert!(
        !alive(&w.pid),
        "the shell is gone when its result is written"
    );
    assert_stopped(&stopped);
    assert_after_stopped(&f, true);
    // The order as the fake took the steps, recorded as each happened.
    assert_eq!(
        observed(&dir)["interruptSteps"],
        json!(["shellStopped", "stoppedResult"])
    );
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
    let w = started(&mut f, &dir);
    f.stdin.take();
    let end = Instant::now() + Duration::from_secs(20);
    while observed(&dir)["stdinEof"] != true {
        assert!(Instant::now() < end, "the fake never saw stdin's end");
        std::thread::sleep(Duration::from_millis(20));
    }
    let t0 = Instant::now();
    sigint(&f);
    assert_stopped(&stopped_result(&f));
    assert_after_stopped(&f, true);
    assert_eq!(f.child.wait().unwrap().code(), Some(130));
    assert!(
        t0.elapsed() < Duration::from_secs(10),
        "not held back by the command"
    );
    assert!(!alive(&w.pid));
    assert_eq!(
        observed(&dir)["interruptSteps"],
        json!(["shellStopped", "stoppedResult"])
    );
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
    let w = started(&mut f, &dir);
    sigint(&f);
    assert_stopped(&stopped_result(&f));
    assert_eq!(f.child.wait().unwrap().code(), Some(130));
    assert_after_stopped(&f, false);
    assert!(!alive(&w.pid));
    assert_eq!(
        observed(&dir)["interruptSteps"],
        json!(["shellStopped", "stoppedResult"])
    );
}
