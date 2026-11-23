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

/// A pidfd for `pid` (Linux), opened while the process is the fake's unreaped child, so it names
/// that process and no later one with the same pid.
#[cfg(target_os = "linux")]
fn pidfd(pid: &str) -> Option<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    let pid: libc::pid_t = pid.parse().ok()?;
    // SAFETY: pidfd_open takes a pid and flags and returns a new descriptor or -1.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    // SAFETY: a non-negative result is a descriptor this process now owns.
    (fd >= 0).then(|| unsafe { std::os::fd::OwnedFd::from_raw_fd(fd as i32) })
}

/// The command's process, killed on drop (also when an assertion failed). On Linux through a
/// pidfd opened while the command (`exec sleep`, the fake's own child) still runs, which cannot
/// reach another process. Residual (review r2): if `exec sleep` itself failed, the fake could
/// reap the shell before the pidfd is opened and a reused pid be named; the test then fails on
/// its own anyway. Elsewhere, or without pidfds, by pid when its start time is still the recorded
/// one, checked just before the kill: any reuse of the pid between that check and the kill
/// reaches the new process, whatever its start time (the residual window there).
struct Workload {
    pid: String,
    #[cfg(target_os = "linux")]
    fd: Option<std::os::fd::OwnedFd>,
    start: Option<String>,
}

impl Drop for Workload {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(fd) = &self.fd {
            use std::os::fd::AsRawFd;
            // SAFETY: the descriptor is open; a null info pointer and no flags are allowed.
            unsafe {
                libc::syscall(
                    libc::SYS_pidfd_send_signal,
                    fd.as_raw_fd(),
                    libc::SIGKILL,
                    std::ptr::null::<libc::siginfo_t>(),
                    0,
                );
            }
            return;
        }
        if self.start.is_some() && started_at(&self.pid) == self.start {
            let _ = Command::new("kill").args(["-KILL", &self.pid]).status();
        }
    }
}

/// The command's process, once the shell wrote its pid: its cleanup is armed at once.
fn workload(dir: &Dir) -> Workload {
    let p = dir.path("pid");
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(s) = std::fs::read_to_string(&p)
            && s.ends_with('\n')
        {
            let pid = s.trim().to_string();
            return Workload {
                #[cfg(target_os = "linux")]
                fd: pidfd(&pid),
                start: started_at(&pid),
                pid,
            };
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
fn assert_after_stopped(f: &mut Fake, result: bool) {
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
        // Every line after it, unfiltered, once stdin's end lets the fake finish: no second one.
        f.stdin.take();
        let more = f.drain();
        assert!(
            more.iter().all(|l| l["type"] != "result"),
            "a second result: {more:?}"
        );
    }
}

/// Starts the turn; the workload's cleanup is armed before any line is checked.
fn started(f: &mut Fake, dir: &Dir) -> Workload {
    f.user("go");
    let w = workload(dir);
    assert_eq!(f.read()["subtype"], "init");
    assert_eq!(f.read()["type"], "assistant");
    assert_eq!(f.read()["request"]["tool_use_id"], "toolu_I");
    w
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
    assert_after_stopped(&mut f, true);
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
    assert_after_stopped(&mut f, true);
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
    assert_after_stopped(&mut f, false);
    assert!(!alive(&w.pid));
    assert_eq!(
        observed(&dir)["interruptSteps"],
        json!(["shellStopped", "stoppedResult"])
    );
}
