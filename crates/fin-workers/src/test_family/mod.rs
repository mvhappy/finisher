//! The `test` family (feature `test-hooks`, spec §6.9, 5C-1 plan Task 2) and its two
//! one-kind siblings: `testbad` (whose `hello` claims another envelope) and `testplugin` (a
//! plugin-like process: minor 1, no envelope). Several kinds break the worker rules on
//! purpose (`test.spawn` starts processes, `test.garbage` breaks the protocol): they exist to
//! test the host. This directory is outside the worker spawn gate (Decision 24).
// Its kinds read and write the job's own files by path, never a library path
// (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::io::{BufRead, BufReader};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use fin_jobs::test_kinds::{CrashHow, Detach};
use fin_jobs::worker::{Family, JobCtx};
use fin_jobs::{Hello, JobError, KindVersion, StartJob};
use serde_json::Value;

mod batch;
pub mod helper;
mod kinds;
pub mod matte_producer;
#[cfg(target_os = "macos")]
mod segv_trace;
pub mod template_hooks;
#[cfg(windows)]
mod windows;

static TEST_KINDS: &[KindVersion] = &[
    KindVersion::new("test.sleep", 1),
    KindVersion::new("test.echo", 1),
    KindVersion::new("test.progressFlood", 1),
    KindVersion::new("test.warm", 1),
    KindVersion::new("test.crash", 1),
    KindVersion::new("test.hang", 1),
    KindVersion::new("test.stall", 1),
    KindVersion::new("test.spawn", 1),
    KindVersion::new("test.files", 1),
    KindVersion::new("test.checkpoint", 1),
    KindVersion::new("test.oom", 1),
    KindVersion::new("test.call", 1),
    KindVersion::new("test.diag", 1),
    KindVersion::new("test.garbage", 1),
    KindVersion::new("test.exitAfterResult", 1),
    KindVersion::new("test.helper", 1),
    KindVersion::new("test.fail", 1),
    KindVersion::new("test.qos", 1),
];
static TESTBAD_KINDS: &[KindVersion] = &[KindVersion::new("test.badHello", 1)];
static TESTPLUGIN_KINDS: &[KindVersion] = &[KindVersion::new("test.pluginMinor", 1)];

/// Set, the `hello` claims this self-sandbox profile (test families only).
pub const FAKE_SELF_SANDBOX_ENV: &str = "FIN_TEST_FAKE_SELF_SANDBOX";

/// The envelope `testbad` claims.
pub const BAD_ENVELOPE: &str = "0000000000000000";

/// One of the three test families.
pub struct TestFamily {
    name: &'static str,
    warm: bool,
    /// Jobs this process has run (`test.warm`'s `served`).
    served: u64,
}

impl TestFamily {
    pub fn new(name: &str, warm: bool) -> TestFamily {
        let name = match name {
            "testbad" => "testbad",
            "testplugin" => "testplugin",
            _ => "test",
        };
        TestFamily {
            name,
            warm,
            served: 0,
        }
    }
}

impl Family for TestFamily {
    fn name(&self) -> &'static str {
        self.name
    }

    fn kinds(&self) -> &'static [KindVersion] {
        match self.name {
            "testbad" => TESTBAD_KINDS,
            "testplugin" => TESTPLUGIN_KINDS,
            _ => TEST_KINDS,
        }
    }

    fn warm(&self) -> bool {
        self.warm
    }

    fn run(&mut self, job: &StartJob, ctx: &mut JobCtx<'_>) -> Result<Value, JobError> {
        self.served += 1;
        if !self
            .kinds()
            .iter()
            .any(|k| k.kind == job.kind && k.version == job.kind_version)
        {
            return Err(JobError::new(
                "JOB_KIND_UNKNOWN",
                format!(
                    "family {} has no kind {} v{}",
                    self.name, job.kind, job.kind_version
                ),
            ));
        }
        kinds::run(job, ctx, self.served)
    }

    fn hello_for_test(&self, hello: &mut Hello) {
        // A `hello` claiming a self-sandbox nobody requested (the host's
        // `self_sandbox_mismatch_is_protocol_error`).
        if let Ok(profile) = std::env::var(FAKE_SELF_SANDBOX_ENV) {
            hello.self_sandbox = Some(profile);
        }
        match self.name {
            "testbad" => hello.envelope = Some(BAD_ENVELOPE.to_owned()),
            "testplugin" => {
                hello.minor = 1;
                hello.envelope = None;
            }
            _ => {}
        }
    }
}

/// Decodes `job.params` as `T`; `JOB_PARAMS_INVALID` otherwise.
pub(crate) fn params<T: serde::de::DeserializeOwned>(job: &StartJob) -> Result<T, JobError> {
    serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("{}: {e}", job.kind)))
}

/// Sleeps until `ms` of wall-clock time have passed, in short steps; `JOB_CANCELLED` as soon as
/// `ctx` is cancelled. Measured to a deadline, not summed: a step a loaded machine wakes late
/// (timer coalescing, a throttled CPU quota) does not lengthen the sleep (#1003). `u64::MAX`
/// sleeps until the cancel.
pub(crate) fn sleep_or_cancel(
    token: &fin_jobs::worker::CancelToken,
    ms: u64,
) -> Result<(), JobError> {
    sleep_until_or_cancel(token, Instant::now().checked_add(Duration::from_millis(ms)))
}

/// Sleeps in short steps until `end` (never before it); `None` sleeps until the cancel.
/// `JOB_CANCELLED` as soon as `token` is cancelled.
pub(crate) fn sleep_until_or_cancel(
    token: &fin_jobs::worker::CancelToken,
    end: Option<Instant>,
) -> Result<(), JobError> {
    const STEP: Duration = Duration::from_millis(10);
    loop {
        if token.is_cancelled() {
            return Err(JobError::cancelled());
        }
        let left = end.map_or(STEP, |end| end.saturating_duration_since(Instant::now()));
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(STEP));
    }
}

/// Validates a test gate's `releaseFile` name (a plain filename directly under the job's `tmp/`,
/// no path separators and not `.` or `..`) and returns its path (#1027).
pub(crate) fn release_gate(
    ctx: &fin_jobs::worker::JobCtx<'_>,
    name: Option<&str>,
) -> Result<Option<PathBuf>, JobError> {
    let Some(name) = name else {
        return Ok(None);
    };
    let mut comps = Path::new(name).components();
    let plain = !name.contains(['/', '\\', '\0'])
        && matches!(comps.next(), Some(Component::Normal(_)))
        && comps.next().is_none();
    if !plain {
        return Err(JobError::new(
            "JOB_PARAMS_INVALID",
            format!("releaseFile must be a plain filename under tmp/: {name:?}"),
        ));
    }
    Ok(Some(ctx.dirs().tmp.join(name)))
}

/// Whether the gate `path` is a regular file in the job's `tmp/` (#1027).
pub(crate) fn released(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// Waits (checking cancel) until the gate `path` is [`released`]. `None` returns at once.
pub(crate) fn wait_released(
    ctx: &fin_jobs::worker::JobCtx<'_>,
    path: Option<&Path>,
) -> Result<(), JobError> {
    let Some(path) = path else {
        return Ok(());
    };
    while !released(path) {
        sleep_or_cancel(&ctx.cancel_token(), 10)?;
    }
    Ok(())
}

/// Holds a gated `test.qos` until `open` (#1027), sampling the class with `class` every poll:
/// the gate is read before the class, so a promotion that took effect by the time the gate was
/// seen open is reported even when both land between two polls. Sends progress 1 the first
/// time the class is utility, and `waiting_release` once (after the first sample, so a promote
/// sent after it needs a later one). Returns the last sample, taken after the gate opened.
pub(crate) fn hold_until_released(
    mut open: impl FnMut() -> bool,
    mut class: impl FnMut() -> fin_jobs::qos::QosClass,
    mut progress: impl FnMut(fin_jobs::Progress),
    mut sleep: impl FnMut() -> Result<(), JobError>,
) -> Result<fin_jobs::qos::QosClass, JobError> {
    use fin_jobs::{Progress, ProgressUnit};
    let mut raised = false;
    let mut waiting = false;
    loop {
        let done = open();
        let now = class();
        if !raised && now == fin_jobs::qos::QosClass::Utility {
            progress(Progress::new(1.0, ProgressUnit::Items));
            raised = true;
        }
        if done {
            return Ok(now);
        }
        if !waiting {
            progress(Progress::new(0.0, ProgressUnit::Items).phase("waiting_release"));
            waiting = true;
        }
        sleep()?;
    }
}

/// Dies as `how` asks: a signal on Unix, an exception or `__fastfail` on Windows, `exit(3)`.
pub(crate) fn die(how: CrashHow) -> ! {
    match how {
        CrashHow::Exit => std::process::exit(3),
        CrashHow::Abort => std::process::abort(),
        CrashHow::Segv => segv(),
        CrashHow::Bus => bus(),
        CrashHow::Fastfail => fastfail(),
        CrashHow::Oom => oom(),
    }
}

/// Allocates and touches 16 MiB every 20 ms until the group's memory limit ends the process.
fn oom() -> ! {
    let mut held: Vec<Vec<u8>> = Vec::new();
    for _ in 0..128 {
        let mut chunk = vec![0u8; 16 << 20];
        for i in (0..chunk.len()).step_by(4096) {
            chunk[i] = 1;
        }
        held.push(std::hint::black_box(chunk));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::process::abort()
}

#[cfg(unix)]
fn raise_default(sig: libc::c_int) -> ! {
    // SAFETY: resets one signal to its default action and raises it; the process dies.
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
    std::process::abort()
}

#[cfg(unix)]
fn segv() -> ! {
    raise_default(libc::SIGSEGV)
}

#[cfg(unix)]
fn bus() -> ! {
    raise_default(libc::SIGBUS)
}

/// No `__fastfail` outside Windows: an abort.
#[cfg(unix)]
fn fastfail() -> ! {
    std::process::abort()
}

#[cfg(windows)]
fn segv() -> ! {
    // SAFETY: a deliberate access violation (0xC0000005); the process dies.
    unsafe { std::ptr::null_mut::<u8>().write_volatile(1) };
    std::process::abort()
}

#[cfg(windows)]
fn bus() -> ! {
    use windows_sys::Win32::Foundation::EXCEPTION_IN_PAGE_ERROR;
    use windows_sys::Win32::System::Diagnostics::Debug::RaiseException;
    // SAFETY: raises a non-continuable EXCEPTION_IN_PAGE_ERROR (0xC0000006); the process dies.
    unsafe { RaiseException(EXCEPTION_IN_PAGE_ERROR as u32, 1, 0, std::ptr::null()) };
    std::process::abort()
}

#[cfg(windows)]
fn fastfail() -> ! {
    // SAFETY: `__fastfail(FAST_FAIL_FATAL_APP_EXIT)`: the process ends with 0xC0000409.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        std::arch::asm!("int 0x29", in("ecx") 7u32, options(noreturn));
        #[cfg(target_arch = "aarch64")]
        std::arch::asm!("brk 0xF003", in("x0") 7u64, options(noreturn));
    }
}

/// Process creation alone: `fork`, and the child `_exit`s at once. A refusal is then the
/// creation step's (`fork: …`), never an `exec` that failed after a process was made (#424).
#[cfg(unix)]
fn fork_step() -> std::io::Result<()> {
    // SAFETY: the child only calls `_exit`, which is async-signal-safe.
    match unsafe { libc::fork() } {
        -1 => Err(std::io::Error::last_os_error()),
        // SAFETY: ends the child at once, running nothing of the parent's.
        0 => unsafe { libc::_exit(0) },
        pid => {
            let mut status = 0;
            // SAFETY: reaps the child just made, by pid.
            unsafe { libc::waitpid(pid, &mut status, 0) };
            Ok(())
        }
    }
}

/// `e` with the step that failed in front (`fork: …`, `spawn: …`).
fn step(what: &'static str) -> impl Fn(std::io::Error) -> std::io::Error {
    move |e| std::io::Error::new(e.kind(), format!("{what}: {e}"))
}

/// Starts the double-forked sleeper of `test.spawn` and the `spawn` helper: a middle process
/// (`--test-spawn-mid`) that leaves the group with `setsid` if asked, starts the grandchild
/// (`--test-sleep`), prints its pid and exits. Returns `(mid, grandchild)`. On Unix process
/// creation is tried first on its own ([`fork_step`]); an error names its step.
pub(crate) fn spawn_grandchild(detach: Detach, sleep_ms: u64) -> std::io::Result<(u32, u32)> {
    #[cfg(unix)]
    fork_step().map_err(step("fork"))?;
    let exe = std::env::current_exe()?;
    let detach = match detach {
        Detach::None => "none",
        Detach::Setsid => "setsid",
    };
    // Pipes, not `/dev/null`: a worker under the `worker` profile may open no device, and the
    // refusal its test checks is the process creation itself (plan 7C Task 4).
    let mut mid = Command::new(exe)
        .args(["--test-spawn-mid", detach, &sleep_ms.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(step("spawn"))?;
    let mut line = String::new();
    BufReader::new(mid.stdout.take().expect("piped")).read_line(&mut line)?;
    let mid_pid = mid.id();
    mid.wait()?;
    let grandchild = line
        .trim()
        .parse()
        .map_err(|_| std::io::Error::other(format!("no grandchild pid in {line:?}")))?;
    Ok((mid_pid, grandchild))
}

/// `/proc/self/cgroup` as read by the first statement of `main` (`test.echo`'s `cgroup`
/// report: the process was in its leaf before it ran any of its own code).
static START_CGROUP: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

pub fn capture_start() {
    #[cfg(target_os = "macos")]
    segv_trace::install();
    START_CGROUP.get_or_init(|| std::fs::read_to_string("/proc/self/cgroup").ok());
}

pub(crate) fn start_cgroup() -> Option<String> {
    START_CGROUP.get().cloned().flatten()
}

/// The hidden entries of the test binary: `--test-spawn-mid <none|setsid> <ms>` and
/// `--test-sleep <ms>`, on macOS `--test-fault [wait]` (`segv_trace::test_fault`), and on Windows those
/// of [`windows`]. `None` for anything else.
pub fn hidden_main(args: &[String]) -> Option<i32> {
    #[cfg(windows)]
    if let Some(code) = windows::hidden_main(args) {
        return Some(code);
    }
    match args.first().map(String::as_str)? {
        #[cfg(target_os = "macos")]
        "--test-fault" => segv_trace::test_fault(args),
        "--test-spawn-mid" => {
            #[cfg(unix)]
            if args.get(1).map(String::as_str) == Some("setsid") {
                // SAFETY: the middle process is not a group leader; it leaves its group.
                unsafe { libc::setsid() };
            }
            let ms = args.get(2).cloned().unwrap_or_else(|| "600000".into());
            let exe = std::env::current_exe().ok()?;
            let child = Command::new(exe)
                .args(["--test-sleep", &ms])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            Some(match child {
                Ok(c) => {
                    println!("{}", c.id());
                    0
                }
                Err(_) => 1,
            })
        }
        "--test-sleep" => {
            let ms = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(600_000);
            std::thread::sleep(Duration::from_millis(ms));
            Some(0)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{hold_until_released, released};
    use fin_jobs::qos::QosClass;

    #[test]
    fn released_matches_only_regular_files() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        assert!(!released(&missing));

        let subdir = dir.path().join("subdir");
        std::fs::create_dir(&subdir).unwrap();
        assert!(!released(&subdir));

        let target = dir.path().join("target");
        std::fs::write(&target, b"").unwrap();
        assert!(released(&target));

        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert!(!released(&link));

            let dangling = dir.path().join("dangling");
            std::os::unix::fs::symlink(&missing, &dangling).unwrap();
            assert!(!released(&dangling));
        }
    }

    /// A held `test.qos`'s polls, scripted: each poll's gate state and class, in order.
    fn hold(polls: &[(bool, QosClass)]) -> (Vec<(f64, Option<String>)>, QosClass) {
        let (mut gate, mut class) = (polls.iter().map(|p| p.0), polls.iter().map(|p| p.1));
        let mut sent = Vec::new();
        let last = hold_until_released(
            || gate.next().expect("polled past the script"),
            || class.next().expect("sampled past the script"),
            |p| sent.push((p.done, p.phase.clone())),
            || Ok(()),
        )
        .unwrap();
        (sent, last)
    }

    fn waiting() -> (f64, Option<String>) {
        (0.0, Some("waiting_release".into()))
    }

    /// #1027: a promotion and the gate file that both land before the next poll still report
    /// progress 1, and the result's class is the sample that did.
    #[test]
    fn a_promotion_landing_with_the_release_is_reported() {
        let (sent, last) = hold(&[(false, QosClass::Default), (true, QosClass::Utility)]);
        assert_eq!(sent, vec![waiting(), (1.0, None)]);
        assert_eq!(last, QosClass::Utility);
    }

    /// The first sample precedes `waiting_release`; a later promotion needs a later sample, and
    /// progress 1 goes out once.
    #[test]
    fn a_held_job_reports_promotion_once_after_waiting() {
        let (sent, last) = hold(&[
            (false, QosClass::Background),
            (false, QosClass::Utility),
            (false, QosClass::Utility),
            (true, QosClass::Utility),
        ]);
        assert_eq!(sent, vec![waiting(), (1.0, None)]);
        assert_eq!(last, QosClass::Utility);
        let (sent, last) = hold(&[(false, QosClass::Background), (true, QosClass::Background)]);
        assert_eq!(sent, vec![waiting()]);
        assert_eq!(last, QosClass::Background);
    }
}
