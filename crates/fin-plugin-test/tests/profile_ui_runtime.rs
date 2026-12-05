//! Runtime process-tree, deadline, and writer-queue tests for the `ui` conformance profile
//! (plan 8K Task 13):
//! - crash recovery across stateful surfaces;
//! - hung and crashed native plugins with spawned descendants cleaned up without orphans (the
//!   grandchild's pid and sentinel on every platform; `/proc` on Linux);
//! - silent handshake bounded by the single 2 s render deadline;
//! - continuous valid `progress` streaming bounded by the single wall-clock deadline;
//! - blocked stdin and full writer queue failing cleanly without deadlocking or skipping `seq`,
//!   with `start`, `cancel` and `shutdown` each expiring at their own deadline;
//! - `hello` not waiting past its deadline when stdout closes just before it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fin_jobs::HostMsg;
use fin_plugin_api::protocol::{UI_RENDER_TIMEOUT_S, UiRender};
use fin_plugin_test::calls::Calls;
use fin_plugin_test::fake_host::{
    CANCEL_LIMIT, Ended, FakeHost, Job, JobBody, JobRun, SETTLE_WAIT,
};
use fin_plugin_test::fixtures::Snapshot;
use fin_plugin_test::plugin::load as load_plugin;
use fin_plugin_test::process::{Event, RunDirs, Sent};
use fin_plugin_test::{Options, Profile, Report};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

mod support;
use support::wait::wait_for;

fn node() -> Option<PathBuf> {
    std::env::var_os("FIN_PLUGIN_TEST_NODE").map(PathBuf::from)
}

fn run_ui(dir: &Path) -> Report {
    let opts = Options {
        profile: Profile::Ui,
        node: node(),
        ..Options::new(dir)
    };
    fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e}: {}", json!(e.details)))
}

fn one_pane() -> Value {
    json!([{
        "id": "hung",
        "title": "pane.title",
        "tree": [{ "type": "text", "text": { "key": "pane.text" } }],
        "state": {
            "type": "object",
            "additionalProperties": false,
            "required": ["ok"],
            "properties": { "ok": { "type": "boolean" } }
        }
    }])
}

fn write_runtime_plugin(panes: Value, script: &str, extra_perms: Value) -> TempDir {
    let tmp = TempDir::new().unwrap();
    fs::create_dir_all(tmp.path().join("messages")).unwrap();
    fs::write(
        tmp.path().join("messages/en.json"),
        serde_json::to_string_pretty(&json!({
            "pane.title": "Runtime pane",
            "pane.text": "Runtime text",
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(tmp.path().join("main.mjs"), script).unwrap();
    let manifest = json!({
        "manifestVersion": 1,
        "id": "@example/ui-runtime",
        "version": "0.1.0",
        "kind": "code",
        "hostApi": "^1.6",
        "requires": ["kind:ui.surfaces", "field:preview"],
        "preview": ["ui.surfaces"],
        "license": "MIT",
        "publisher": { "name": "Finisher tests" },
        "platforms": ["darwin-arm64", "linux-x64", "linux-arm64", "win32-x64"],
        "runtime": { "type": "node", "main": "main.mjs", "node": ">=24.22" },
        "permissions": extra_perms,
        "messages": "messages",
        "locales": ["en"],
        "contributes": { "ui": { "surfaces": { "panes": panes } } }
    });
    fs::write(
        tmp.path().join("finisher-plugin.json"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
    tmp
}

/// Where the fixture's grandchild reports itself: its pid and a sentinel it appends to every
/// 0.2 s for about 20 s. On Windows the grandchild (this test binary, [`windows_grandchild`])
/// starts writing only once the test has opened it by pid and created `go`, so a growing
/// sentinel proves the handle the test holds is the grandchild's.
struct Descendant {
    _dir: TempDir,
    pid: PathBuf,
    sentinel: PathBuf,
}

/// A native `ui` plugin whose process starts a grandchild after `start`, then hangs (`sleep`)
/// or, once the grandchild has written its sentinel, exits 7 (`crash_immediately`). On the crash
/// path the grandchild's stdout and stderr go to the null device, so the host sees EOF at once,
/// and only the kill domain can end the grandchild.
fn write_native_descendant_plugin(
    marker: &str,
    crash_immediately: bool,
) -> (TempDir, PathBuf, Descendant) {
    let tmp = TempDir::new().unwrap();
    fs::create_dir_all(tmp.path().join("messages")).unwrap();
    fs::create_dir_all(tmp.path().join("bin")).unwrap();
    fs::write(
        tmp.path().join("messages/en.json"),
        serde_json::to_string_pretty(&json!({
            "pane.title": "Native pane",
            "pane.text": "Native text",
        }))
        .unwrap(),
    )
    .unwrap();
    let out = TempDir::new().unwrap();
    let desc = Descendant {
        pid: out.path().join("grandchild.pid"),
        sentinel: out.path().join("grandchild.alive"),
        _dir: out,
    };

    #[cfg(unix)]
    let exe_path = {
        use std::os::unix::fs::PermissionsExt as _;

        let path = tmp.path().join("bin/native-ui");
        let (pid, sentinel) = (desc.pid.display(), desc.sentinel.display());
        // The grandchild bounds itself at 100 × 0.2 s, so a cleanup regression fails the test
        // instead of leaking forever.
        let grandchild = format!(
            // wall-clock: the fixture plugin's own behaviour, not a test wait
            "sh -c 'echo $$ > \"$2\"; i=0; while [ $i -lt 100 ]; do echo x >> \"$3\"; sleep 0.2; i=$((i+1)); done' _ \"{marker}\" \"{pid}\" \"{sentinel}\""
        );
        let body = if crash_immediately {
            format!(
                // wall-clock: the fixture plugin's own behaviour, not a test wait
                "{grandchild} >/dev/null 2>&1 &\nwhile [ ! -s \"{sentinel}\" ]; do sleep 0.05; done\nexit 7\n"
            )
        } else {
            // wall-clock: the fixture plugin's own behaviour, not a test wait
            format!("{grandchild} &\nsleep 20\n")
        };
        let script = format!(
            "#!/bin/sh\n\
printf '{{\"v\":1,\"t\":\"hello\",\"seq\":1,\"pid\":%d,\"minor\":0,\"role\":\"worker\",\"family\":\"plugin\",\"plugin\":{{\"protocol\":\"1.0\"}},\"kinds\":[{{\"kind\":\"plugin.command\",\"version\":1}},{{\"kind\":\"plugin.ui\",\"version\":1}}],\"warm\":true}}\\n' \"$$\"\n\
IFS= read -r _start\n\
{body}"
        );
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };

    #[cfg(windows)]
    let exe_path = {
        let _ = marker;
        let path = tmp.path().join("bin/native-ui.cmd");
        let sentinel = desc.sentinel.display();
        let exe = std::env::current_exe().unwrap();
        // The grandchild is this test binary running `windows_grandchild`, with the null device
        // for stdout and stderr.
        let grandchild = format!(
            "set \"FIN_UI_GRANDCHILD={}\"\r\nstart /b \"\" \"{}\" windows_grandchild --exact --test-threads=1 >nul 2>&1\r\n",
            desc.pid.parent().unwrap().display(),
            exe.display()
        );
        let body = if crash_immediately {
            format!(
                "{grandchild}:wait\r\nif exist \"{sentinel}\" goto done\r\nping -n 1 127.0.0.1 >nul\r\ngoto wait\r\n:done\r\nexit /b 7\r\n"
            )
        } else {
            format!("{grandchild}ping -n 20 127.0.0.1 >nul\r\n")
        };
        let script = format!(
            "@echo off\r\n\
echo {{\"v\":1,\"t\":\"hello\",\"seq\":1,\"pid\":1,\"minor\":0,\"role\":\"worker\",\"family\":\"plugin\",\"plugin\":{{\"protocol\":\"1.0\"}},\"kinds\":[{{\"kind\":\"plugin.command\",\"version\":1}},{{\"kind\":\"plugin.ui\",\"version\":1}}],\"warm\":true}}\r\n\
set /p _start=\r\n\
{body}"
        );
        fs::write(&path, script).unwrap();
        path
    };

    #[cfg(not(any(unix, windows)))]
    let exe_path = {
        let _ = (marker, crash_immediately);
        unreachable!("unsupported OS for native descendant test")
    };

    let manifest = json!({
        "manifestVersion": 1,
        "id": "@example/ui-native-descendant",
        "version": "0.1.0",
        "kind": "code",
        "hostApi": "^1.6",
        "requires": ["kind:ui.surfaces", "field:preview"],
        "preview": ["ui.surfaces"],
        "license": "MIT",
        "publisher": { "name": "Finisher tests" },
        "platforms": ["darwin-arm64", "linux-x64", "linux-arm64", "win32-x64"],
        "runtime": {
            "type": "native",
            "exec": {
                "darwin-arm64": "bin/native-ui",
                "linux-x64": "bin/native-ui",
                "linux-arm64": "bin/native-ui",
                "win32-x64": "bin/native-ui.cmd"
            }
        },
        "permissions": [],
        "messages": "messages",
        "locales": ["en"],
        "contributes": { "ui": { "surfaces": { "panes": one_pane() } } }
    });
    fs::write(
        tmp.path().join("finisher-plugin.json"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
    (tmp, exe_path, desc)
}

/// What the test holds to see the grandchild end: on Windows its process handle, opened by
/// [`watch_grandchild`] while the run goes on.
#[cfg(windows)]
type Watch = std::thread::JoinHandle<std::os::windows::io::OwnedHandle>;
#[cfg(not(windows))]
struct Watch;

/// Windows: opens the grandchild by the pid it writes while it waits for `go` (so the pid is
/// still its own), then creates `go`. Unix: nothing (its pid is checked zombie-aware).
fn watch_grandchild(desc: &Descendant) -> Watch {
    #[cfg(windows)]
    {
        use std::os::windows::io::{FromRawHandle as _, OwnedHandle};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        };
        let (pid_file, go) = (desc.pid.clone(), desc.pid.with_file_name("grandchild.go"));
        std::thread::spawn(move || {
            let mut pid: Option<u32> = None;
            let wrote = wait_for("the grandchild's pid", Duration::from_secs(10), || {
                pid = fs::read_to_string(&pid_file)
                    .ok()
                    .and_then(|s| s.trim().parse().ok());
                pid.is_some()
            });
            assert!(wrote, "the grandchild never wrote its pid");
            let pid = pid.unwrap();
            // SAFETY: opens a process by pid; no handle is lent.
            let h = unsafe {
                OpenProcess(
                    PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                    0,
                    pid,
                )
            };
            assert!(
                !h.is_null(),
                "OpenProcess({pid}): {}",
                std::io::Error::last_os_error()
            );
            // SAFETY: a fresh handle nobody else owns.
            let h = unsafe { OwnedHandle::from_raw_handle(h) };
            fs::write(&go, b"go").unwrap();
            h
        })
    }
    #[cfg(not(windows))]
    {
        let _ = desc;
        Watch
    }
}

/// The fixture's grandchild started (its sentinel has content) and is gone: on Unix its pid no
/// longer names a live process (a zombie counts as gone); on Windows the process handle opened by
/// [`watch_grandchild`] (the grandchild's, since the sentinel grows only after it was opened)
/// becomes signalled; and on every platform the sentinel stops growing.
fn assert_descendant_ended(desc: &Descendant, watch: Watch) {
    let len = || fs::metadata(&desc.sentinel).map(|m| m.len()).unwrap_or(0);
    #[cfg(windows)]
    let handle = watch.join().expect("the grandchild was not opened");
    #[cfg(not(windows))]
    let _ = watch;
    assert!(len() > 0, "the grandchild never started");
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle as _;
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        // SAFETY: a process handle we own, with SYNCHRONIZE access.
        let waited = unsafe { WaitForSingleObject(handle.as_raw_handle(), 10_000) };
        assert_eq!(waited, WAIT_OBJECT_0, "the grandchild survived the run");
    }
    #[cfg(unix)]
    {
        let pid = fs::read_to_string(&desc.pid).unwrap();
        let pid = pid.trim();
        // `ps` prints nothing for a reaped pid and `Z…` for one not reaped yet.
        let alive = || {
            let out = std::process::Command::new("ps")
                .args(["-o", "stat=", "-p", pid])
                .output()
                .unwrap();
            let stat = String::from_utf8_lossy(&out.stdout);
            let stat = stat.trim();
            !stat.is_empty() && !stat.starts_with('Z')
        };
        let gone = wait_for("the grandchild to end", Duration::from_secs(10), || {
            !alive()
        });
        assert!(gone, "grandchild {pid} survived the run");
    }
    // Longer than the grandchild's 0.2 s write interval.
    let quiet = Duration::from_millis(700);
    let (mut last, mut since) = (len(), Instant::now());
    let stopped = wait_for(
        "the sentinel to stop growing",
        Duration::from_secs(10),
        || {
            let now = len();
            if now != last {
                (last, since) = (now, Instant::now());
            }
            // wall-clock: only a quiet window longer than the grandchild's write interval shows it stopped writing
            since.elapsed() >= quiet
        },
    );
    assert!(
        stopped,
        "the grandchild still writes its sentinel after the run"
    );
}

/// Not a check: the Windows descendant fixture's grandchild, run as this test binary with
/// `FIN_UI_GRANDCHILD` naming its directory (a no-op otherwise). It writes its pid, waits (at most
/// 10 s) for the test to open it and create `go`, then appends to its sentinel every 0.2 s, 100
/// times.
#[cfg(windows)]
#[test]
fn windows_grandchild() {
    let Some(dir) = std::env::var_os("FIN_UI_GRANDCHILD").map(PathBuf::from) else {
        return;
    };
    let tmp = dir.join("grandchild.pid.tmp");
    fs::write(&tmp, std::process::id().to_string()).unwrap();
    fs::rename(&tmp, dir.join("grandchild.pid")).unwrap();
    let go = dir.join("grandchild.go");
    if !wait_for("the test's go", Duration::from_secs(10), || go.exists()) {
        return;
    }
    for _ in 0..100 {
        use std::io::Write as _;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("grandchild.alive"))
            .unwrap();
        f.write_all(b"x\n").unwrap();
        drop(f);
        // wall-clock: the fixture grandchild's own write interval, not a test wait
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn assert_no_orphans_on_linux(parent_needle: &str, grandchild_marker: &str) {
    #[cfg(target_os = "linux")]
    {
        let proc_alive = |needle: &str| {
            fs::read_dir("/proc").unwrap().flatten().any(|entry| {
                let name = entry.file_name();
                if !name
                    .to_str()
                    .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()))
                {
                    return false;
                }
                let cmd = fs::read(entry.path().join("cmdline")).ok();
                let alive = fs::read_to_string(entry.path().join("stat"))
                    .ok()
                    .is_some_and(|s| !s.contains(") Z "));
                alive && cmd.is_some_and(|bytes| String::from_utf8_lossy(&bytes).contains(needle))
            })
        };
        wait_for(
            "the native leader and grandchild to end",
            Duration::from_secs(10),
            || !proc_alive(parent_needle) && !proc_alive(grandchild_marker),
        );
        assert!(
            !proc_alive(parent_needle),
            "orphaned native leader found for {parent_needle}"
        );
        assert!(
            !proc_alive(grandchild_marker),
            "orphaned grandchild process found for {grandchild_marker}"
        );
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (parent_needle, grandchild_marker);
}

fn big_snapshot_fixture() -> (TempDir, PathBuf, Snapshot) {
    let mut proj = Snapshot::builtin().project;
    for i in 0..1000 {
        proj.timelines[0].markers.push(fin_core::model::Marker {
            id: format!("m-big-{i}"),
            at: fin_core::Rational::from_int(i),
            duration: Some(fin_core::Rational::from_int(1)),
            label: "padding-".repeat(40),
            color: None,
        });
    }
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("big-snapshot.json");
    let bytes = serde_json::to_vec(&proj).unwrap();
    assert!(
        bytes.len() > 350 * 1024 && bytes.len() < 600 * 1024,
        "fixture must exceed OS pipe buffer and fit one base64 envelope line, got {} bytes",
        bytes.len()
    );
    fs::write(&path, &bytes).unwrap();
    let snap = Snapshot::load(&path).unwrap();
    (dir, path, snap)
}

fn unique_marker(prefix: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{prefix}-{}-{nanos}", std::process::id())
}

#[test]
fn ui_render_crash_recovers_for_next_surface() {
    let two_panes = json!([
        {
            "id": "first",
            "title": "pane.title",
            "tree": [{ "type": "text", "text": { "key": "pane.text" } }],
            "state": {
                "type": "object",
                "additionalProperties": false,
                "required": ["ok"],
                "properties": { "ok": { "type": "boolean" } }
            }
        },
        {
            "id": "second",
            "title": "pane.title",
            "tree": [{ "type": "text", "text": { "key": "pane.text" } }],
            "state": {
                "type": "object",
                "additionalProperties": false,
                "required": ["ok"],
                "properties": { "ok": { "type": "boolean" } }
            }
        }
    ]);
    let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    if (m.job.params.surface === "first") process.exit(7);
    send("result", { job: m.job.id, value: { state: { ok: true } } });
    send("ready", {});
  } else if (m.t === "shutdown") process.exit(0);
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
    let tmp = write_runtime_plugin(two_panes, script, json!([]));
    let r = run_ui(tmp.path());
    assert!(!r.ok);
    let crash = r
        .findings
        .iter()
        .find(|f| f.code == "PLUGIN_CRASHED" && f.command.as_deref() == Some("first"))
        .unwrap_or_else(|| panic!("expected PLUGIN_CRASHED, got {:?}", r.findings));
    assert_eq!(crash.details["exitCode"], 7);
    let second =
        r.ui.as_ref()
            .unwrap()
            .surfaces
            .iter()
            .find(|s| s.id == "second")
            .unwrap();
    assert_eq!(second.state, Some(json!({ "ok": true })));
}

#[test]
fn ui_render_hung_native_kills_descendants() {
    let marker = unique_marker("fin-ui-hung-grandchild");
    let (tmp, exe_path, desc) = write_native_descendant_plugin(&marker, false);
    let watch = watch_grandchild(&desc);
    let opts = Options {
        profile: Profile::Ui,
        exec: Some(exe_path),
        ..Options::new(tmp.path())
    };
    let started = Instant::now();
    let r = fin_plugin_test::run(&opts).unwrap();
    // wall-clock: a cap far under the fixture's 20 s hang shows the host killed it at the deadline rather than outwaiting it
    let elapsed = started.elapsed();
    assert!(!r.ok);
    let timeout = r
        .findings
        .iter()
        .find(|f| f.code == "PLUGIN_TIMEOUT" && f.command.as_deref() == Some("hung"))
        .unwrap_or_else(|| panic!("expected PLUGIN_TIMEOUT, got {:?}", r.findings));
    assert_eq!(timeout.details["timeoutS"], 2);
    assert!(
        elapsed < Duration::from_secs(12),
        "hung native render took {elapsed:?}"
    );
    assert_no_orphans_on_linux(&tmp.path().to_string_lossy(), &marker);
    assert_descendant_ended(&desc, watch);
}

#[test]
fn ui_render_crashed_native_kills_descendants() {
    let marker = unique_marker("fin-ui-crashed-grandchild");
    let (tmp, exe_path, desc) = write_native_descendant_plugin(&marker, true);
    let watch = watch_grandchild(&desc);
    let opts = Options {
        profile: Profile::Ui,
        exec: Some(exe_path),
        ..Options::new(tmp.path())
    };
    let started = Instant::now();
    let r = fin_plugin_test::run(&opts).unwrap();
    // wall-clock: a cap far under the grandchild's 20 s life shows the run did not wait on the descendant
    let elapsed = started.elapsed();
    assert!(!r.ok);
    let crash = r
        .findings
        .iter()
        .find(|f| f.code == "PLUGIN_CRASHED" && f.command.as_deref() == Some("hung"))
        .unwrap_or_else(|| panic!("expected PLUGIN_CRASHED, got {:?}", r.findings));
    assert_eq!(crash.details["exitCode"], 7);
    assert!(
        elapsed < Duration::from_secs(10),
        "crashed native render took {elapsed:?}"
    );
    assert_no_orphans_on_linux(&tmp.path().to_string_lossy(), &marker);
    assert_descendant_ended(&desc, watch);
}

#[test]
fn ui_render_silent_handshake_hits_render_deadline() {
    // Starts and never sends `hello`; self-exits after 15 s so a regression fails the test
    // rather than hanging. Must time out under the 2 s render deadline, not the 15 s hello wait.
    let script = r#"
setTimeout(() => process.exit(42), 15_000);
"#;
    let tmp = write_runtime_plugin(one_pane(), script, json!([]));
    let started = Instant::now();
    let r = run_ui(tmp.path());
    // wall-clock: the test's point: the 2 s render deadline ends the run, not the 15 s hello wait
    let elapsed = started.elapsed();
    assert!(!r.ok);
    assert!(
        r.findings.iter().all(|f| f.code != "PLUGIN_PROTOCOL"),
        "unexpected protocol finding: {:?}",
        r.findings
    );
    let timeout = r
        .findings
        .iter()
        .find(|f| f.code == "PLUGIN_TIMEOUT" && f.command.as_deref() == Some("hung"))
        .unwrap_or_else(|| panic!("expected PLUGIN_TIMEOUT, got {:?}", r.findings));
    assert_eq!(timeout.details["timeoutS"], 2);
    assert!(
        elapsed >= Duration::from_millis(1800) && elapsed < Duration::from_secs(8),
        "silent handshake must hit the 2 s render deadline, took {elapsed:?}"
    );
}

#[test]
fn ui_render_progress_spam_hits_wall_clock_deadline() {
    // Sends valid `WorkerMsg::Progress` (`job`, `done`, `total`, `unit`, `phase`) every 5 ms
    // past the 2 s render deadline and 2 s cancel grace; independent 15 s self-exit prevents a
    // hang if a regression breaks deadline enforcement.
    let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
let done = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
setTimeout(() => process.exit(42), 15_000);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    const jobId = m.job.id;
    setInterval(() => {
      send("progress", { job: jobId, done: ++done, total: 1_000_000, unit: "items", phase: "spam" });
    }, 5);
  }
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
    let tmp = write_runtime_plugin(one_pane(), script, json!([]));

    // 1. Direct FakeHost run proves valid progress frames actually decoded and streamed past the
    //    deadline without triggering a protocol error.
    {
        let plugin = load_plugin(tmp.path(), None, node().as_deref()).unwrap();
        let snap = Snapshot::builtin();
        let work = TempDir::new().unwrap();
        let dirs = RunDirs {
            tmp: work.path().to_path_buf(),
            data: None,
            job: None,
        };
        let calls = Calls::new(plugin.manifest.permissions.clone(), snap.clone(), None);
        let mut host = FakeHost::new(&plugin, dirs, calls);
        let mut p = host.spawn(true).unwrap();
        FakeHost::hello(&mut p).unwrap();
        let started = Instant::now();
        let job = Job {
            command: "hung",
            body: JobBody::UiRender {
                render: UiRender {
                    surface: "hung".into(),
                    context: Map::new(),
                    project: snap.project.id.clone(),
                    branch: "main".into(),
                    args: None,
                },
            },
            submitted: Some(started),
            timeout: Duration::from_secs(UI_RENDER_TIMEOUT_S.into()),
            phase: "warm",
            cancel: false,
        };
        let run = host.run(&mut p, &job);
        // wall-clock: the test's point: progress spam does not extend the 2 s wall-clock deadline
        let elapsed = started.elapsed();
        p.kill();
        assert_eq!(run.ended, Ended::Timeout, "expected timeout, got {run:?}");
        assert!(
            run.progress.len() >= 10,
            "expected valid progress messages to stream past deadline, got {}",
            run.progress.len()
        );
        assert!(
            elapsed >= Duration::from_millis(1800) && elapsed < Duration::from_secs(10),
            "progress-spamming render took {elapsed:?}"
        );
    }

    // 2. End-to-end `Profile::Ui` run reports `PLUGIN_TIMEOUT { timeoutS: 2 }` with no protocol
    //    finding.
    let started = Instant::now();
    let r = run_ui(tmp.path());
    // wall-clock: the test's point: progress spam does not extend the 2 s wall-clock deadline
    let elapsed = started.elapsed();
    assert!(!r.ok);
    assert!(
        r.findings.iter().all(|f| f.code != "PLUGIN_PROTOCOL"),
        "progress spam must not fail with PLUGIN_PROTOCOL: {:?}",
        r.findings
    );
    let timeout = r
        .findings
        .iter()
        .find(|f| f.code == "PLUGIN_TIMEOUT" && f.command.as_deref() == Some("hung"))
        .unwrap_or_else(|| panic!("expected PLUGIN_TIMEOUT, got {:?}", r.findings));
    assert_eq!(timeout.details["timeoutS"], 2);
    assert!(
        elapsed >= Duration::from_millis(1800) && elapsed < Duration::from_secs(10),
        "progress-spamming ui profile took {elapsed:?}"
    );
}

#[test]
fn ui_render_blocked_stdin_does_not_deadlock_host() {
    let (_fixture_dir, fixture_path, _snap) = big_snapshot_fixture();
    let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
setTimeout(() => process.exit(42), 15_000);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    send("call", { id: 1, method: "project.snapshot", params: { page: 0 } });
    rl.close();
    process.stdin.pause();
  }
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
    let tmp = write_runtime_plugin(one_pane(), script, json!([{ "perm": "project:read" }]));
    let opts = Options {
        profile: Profile::Ui,
        fixture: Some(fixture_path),
        node: node(),
        ..Options::new(tmp.path())
    };
    let started = Instant::now();
    let r = fin_plugin_test::run(&opts).unwrap();
    // wall-clock: the test's point: blocked stdin ends at the deadline instead of deadlocking
    let elapsed = started.elapsed();
    assert!(!r.ok);
    assert!(
        r.findings.iter().all(|f| f.code != "PLUGIN_PROTOCOL"),
        "unexpected protocol finding: {:?}",
        r.findings
    );
    let timeout = r
        .findings
        .iter()
        .find(|f| f.code == "PLUGIN_TIMEOUT" && f.command.as_deref() == Some("hung"))
        .unwrap_or_else(|| panic!("expected PLUGIN_TIMEOUT, got {:?}", r.findings));
    assert_eq!(timeout.details["timeoutS"], 2);
    assert!(
        elapsed >= Duration::from_millis(1800) && elapsed < Duration::from_secs(10),
        "blocked-stdin render outlasted timeout: {elapsed:?}"
    );
}

#[test]
fn ui_render_full_writer_queue_preserves_seq_on_cancel_grace() {
    let (_fixture_dir, fixture_path, snap) = big_snapshot_fixture();
    // Pauses stdin on `start`, fires 24 large `project.snapshot` calls (filling the OS pipe
    // buffer and all 16 slots of the host writer queue so at least one reply expires at the 2 s
    // deadline), then resumes reading at 2.3 s (inside the 2 s cancellation grace period).
    // Reports every received `seq` via a valid `progress` frame when `cancel` arrives.
    let script = r#"
let buf = "";
let seq = 0;
let started = false;
let jobId = "";
const seenSeqs = [];
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
setTimeout(() => process.exit(42), 15_000);
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buf += chunk;
  let nl;
  while ((nl = buf.indexOf("\n")) !== -1) {
    const line = buf.slice(0, nl);
    buf = buf.slice(nl + 1);
    if (!line) continue;
    const m = JSON.parse(line);
    seenSeqs.push(m.seq);
    if (m.t === "start" && !started) {
      started = true;
      jobId = m.job.id;
      process.stdin.pause();
      for (let id = 1; id <= 24; id++) {
        send("call", { id, method: "project.snapshot", params: { page: 0 } });
      }
      setTimeout(() => process.stdin.resume(), 2300);
      return;
    }
    if (m.t === "cancel") {
      send("progress", {
        job: jobId,
        done: seenSeqs.length,
        total: seenSeqs.length,
        unit: "items",
        phase: `cancel:${seenSeqs.join(",")}`,
      });
      send("error", { job: jobId, error: { code: "CANCELLED", message: "cancelled" } });
      send("ready", {});
      return;
    }
  }
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
    let tmp = write_runtime_plugin(one_pane(), script, json!([{ "perm": "project:read" }]));

    // 1. Direct FakeHost run verifies exact received `seq` continuity through queue expiry and
    //    cancellation grace, and a clear `Ended::Timeout` outcome.
    {
        let plugin = load_plugin(tmp.path(), None, node().as_deref()).unwrap();
        let work = TempDir::new().unwrap();
        let dirs = RunDirs {
            tmp: work.path().to_path_buf(),
            data: None,
            job: None,
        };
        let calls = Calls::new(plugin.manifest.permissions.clone(), snap.clone(), None);
        let mut host = FakeHost::new(&plugin, dirs, calls);
        let mut p = host.spawn(true).unwrap();
        FakeHost::hello(&mut p).unwrap();
        let started = Instant::now();
        let job = Job {
            command: "hung",
            body: JobBody::UiRender {
                render: UiRender {
                    surface: "hung".into(),
                    context: Map::new(),
                    project: snap.project.id.clone(),
                    branch: "main".into(),
                    args: None,
                },
            },
            submitted: Some(started),
            timeout: Duration::from_secs(UI_RENDER_TIMEOUT_S.into()),
            phase: "warm",
            cancel: false,
        };
        let run = host.run(&mut p, &job);
        // wall-clock: the test's point: a full writer queue ends at the deadline instead of deadlocking
        let elapsed = started.elapsed();
        p.kill();
        check_cancel_grace(&run);
        assert!(
            elapsed < Duration::from_secs(10),
            "full-writer-queue run took {elapsed:?}"
        );
    }

    // 2. End-to-end `Profile::Ui` run fails cleanly with `PLUGIN_TIMEOUT { timeoutS: 2 }`.
    let opts = Options {
        profile: Profile::Ui,
        fixture: Some(fixture_path),
        node: node(),
        ..Options::new(tmp.path())
    };
    let started = Instant::now();
    let r = fin_plugin_test::run(&opts).unwrap();
    // wall-clock: the test's point: a full writer queue ends at the deadline instead of deadlocking
    let elapsed = started.elapsed();
    assert!(!r.ok);
    assert!(
        r.findings.iter().all(|f| f.code != "PLUGIN_PROTOCOL"),
        "unexpected protocol finding: {:?}",
        r.findings
    );
    let timeout = r
        .findings
        .iter()
        .find(|f| f.code == "PLUGIN_TIMEOUT" && f.command.as_deref() == Some("hung"))
        .unwrap_or_else(|| panic!("expected PLUGIN_TIMEOUT, got {:?}", r.findings));
    assert_eq!(timeout.details["timeoutS"], 2);
    assert!(
        elapsed < Duration::from_secs(10),
        "full-writer-queue ui profile took {elapsed:?}"
    );
}

/// The verdict of [`ui_render_full_writer_queue_preserves_seq_on_cancel_grace`]'s direct run: a
/// timeout, and when the worker reported the `seq`s it received during the cleanup, no gap in
/// them. A worker that saw `start`, or resumed stdin, too late for the cleanup reports nothing
/// (the host rightly returns the sticky timeout without progress): that scenario did not happen,
/// and only the timeout is checked. A gap-free list cannot show that a reply expired; that half
/// is scripted (`a_reply_that_expires_leaves_no_gap_in_seq` in the crate's seam tests).
fn check_cancel_grace(run: &JobRun) {
    assert_eq!(run.ended, Ended::Timeout, "expected timeout, got {run:?}");
    let Some(phase) = run
        .progress
        .iter()
        .filter_map(|(_, pr)| pr.phase.as_deref())
        .find_map(|ph| ph.strip_prefix("cancel:"))
    else {
        eprintln!("no cancel progress within the cleanup: the seq check did not happen");
        return;
    };
    let seqs: Vec<u64> = phase.split(',').map(|s| s.parse().unwrap()).collect();
    let expected: Vec<u64> = (1..=seqs.len() as u64).collect();
    assert_eq!(
        seqs, expected,
        "full writer queue expiry must not leave a gap in host seq"
    );
}

/// Seam: the worker resumed stdin past the cleanup, so its cancel progress never counted; the
/// timeout alone passes.
#[test]
fn a_late_stdin_resume_is_a_timeout_without_progress() {
    check_cancel_grace(&JobRun {
        ended: Ended::Timeout,
        ms: 2000,
        after_cancel_ms: None,
        cancel_ignored: false,
        cancel_unsent: false,
        cancel_tried: false,
        progress: Vec::new(),
    });
}

/// Fills the writer queue of a process that never reads stdin: large replies until one gives up,
/// then a tiny probe. Full only when the probe also gives up, after a whole second: a large reply
/// can give up merely because encoding it used up its 100 ms before it reached a queue with room.
fn saturate(mut send: impl FnMut(&HostMsg, Instant) -> Sent) -> bool {
    let big = HostMsg::Reply {
        id: 1,
        value: Some(json!("x".repeat(512 * 1024))),
        error: None,
    };
    let gave_up =
        // wall-clock: the writer's own deadline is what this probe of a full queue measures
        (0..64).any(|_| send(&big, Instant::now() + Duration::from_millis(100)) == Sent::TimedOut);
    let tiny = HostMsg::Reply {
        id: 1,
        value: Some(json!(0)),
        error: None,
    };
    // wall-clock: the writer's own deadline is what this probe of a full queue measures
    gave_up && send(&tiny, Instant::now() + Duration::from_secs(1)) == Sent::TimedOut
}

/// Seam: a large write that expires before reaching a queue with room records no saturation.
#[test]
fn a_write_that_expires_before_the_queue_is_no_saturation() {
    let mut sent = Vec::new();
    let full = saturate(|m, _| {
        let big = matches!(
            m,
            HostMsg::Reply {
                value: Some(Value::String(_)),
                ..
            }
        );
        sent.push(big);
        if big { Sent::TimedOut } else { Sent::Ok }
    });
    assert!(!full, "{sent:?}");
    assert_eq!(sent, [true, false]);
}

/// The first run of [`full_writer_queue_times_out_start_cancel_and_shutdown`]: a timeout whose
/// cleanup ends at the cancel's limit (or its write's, unqueued), `CANCEL_LIMIT` past D at the
/// earliest. A run that tried no cancel (`start` never reached the writer queue by D, so the
/// host rightly returned the timeout at D) had no cleanup: that scenario did not happen, and
/// only the timeout is checked. `true` when the cleanup was checked.
fn check_queue_cleanup(run: &JobRun, took: Duration, timeout: Duration) -> bool {
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    if !run.cancel_tried {
        eprintln!("start never reached the writer queue: the cleanup check did not happen");
        return false;
    }
    let limit = timeout + CANCEL_LIMIT;
    assert!(
        took >= limit - Duration::from_millis(100) && took < limit + Duration::from_secs(5),
        "the cancel did not end at its limit: {took:?}"
    );
    true
}

/// Seam: `start` given up at D (2 s) with an idle reader and a running leader, as
/// `a_start_that_cannot_be_queued_tries_no_cancel` records it: no cancel was tried, so the
/// cleanup check is skipped rather than failed on the 2 s the run took.
#[test]
fn a_start_that_never_reached_the_queue_skips_the_cleanup_check() {
    let run = JobRun {
        ended: Ended::Timeout,
        ms: 2000,
        after_cancel_ms: None,
        cancel_ignored: false,
        cancel_unsent: false,
        cancel_tried: false,
        progress: Vec::new(),
    };
    let t = Duration::from_secs(2);
    assert!(!check_queue_cleanup(&run, Duration::from_millis(run.ms), t));
}

fn ui_job(timeout: Duration, project: &str) -> Job<'static> {
    Job {
        command: "hung",
        body: JobBody::UiRender {
            render: UiRender {
                surface: "hung".into(),
                context: Map::new(),
                project: project.into(),
                branch: "main".into(),
                args: None,
            },
        },
        submitted: None,
        timeout,
        phase: "warm",
        cancel: false,
    }
}

fn run_dirs(work: &TempDir) -> RunDirs {
    RunDirs {
        tmp: work.path().to_path_buf(),
        data: None,
        job: None,
    }
}

/// Smoke: stdout closing before `hello` is a crash, and `hello`'s exit wait is bounded by its
/// deadline (already past here) with one poll after it, not by a fixed minimum. The exact bound
/// is a seam test (`hello_after_eof_waits_for_the_exit_only_to_its_deadline`).
#[test]
#[cfg_attr(
    windows,
    ignore = "Node duplicates its stdio handles (libuv), so closing fd 1 never ends the pipe"
)]
fn hello_eof_respects_the_deadline() {
    let script = r#"
import { closeSync } from "node:fs";
closeSync(1);
setTimeout(() => process.exit(3), 15_000);
"#;
    let tmp = write_runtime_plugin(one_pane(), script, json!([]));
    let plugin = load_plugin(tmp.path(), None, node().as_deref()).unwrap();
    let work = TempDir::new().unwrap();
    let calls = Calls::new(
        plugin.manifest.permissions.clone(),
        Snapshot::builtin(),
        None,
    );
    let host = FakeHost::new(&plugin, run_dirs(&work), calls);
    let mut p = host.spawn(true).unwrap();
    assert_eq!(
        // wall-clock: the recv's cap; it returns on the EOF event
        p.recv(Instant::now() + Duration::from_secs(10)),
        Some(Event::Eof)
    );
    let t = Instant::now();
    let err = FakeHost::hello_by(&mut p, t, Duration::from_secs(2)).unwrap_err();
    // wall-clock: the test's point: hello's exit wait ends at its deadline, far below the process's 15 s life
    let took = t.elapsed();
    p.kill();
    assert_eq!(err.0, "PLUGIN_CRASHED", "{err:?}");
    // Far below the 15 s the process lives: the wait did not run to its exit.
    assert!(
        took < Duration::from_secs(5),
        "hello waited {took:?} past its deadline"
    );
}

/// A worker that never reads stdin: once the pipe and the writer queue are full, `start`,
/// `cancel` and `shutdown` each give up at their own deadline instead of queueing late.
#[test]
fn full_writer_queue_times_out_start_cancel_and_shutdown() {
    let (_fixture_dir, _fixture_path, snap) = big_snapshot_fixture();
    // Sends 24 large `project.snapshot` calls right after `hello` and never reads stdin.
    let script = r#"
let seq = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
setTimeout(() => process.exit(42), 15_000);
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
for (let id = 1; id <= 24; id++) send("call", { id, method: "project.snapshot", params: { page: 0 } });
"#;
    let tmp = write_runtime_plugin(one_pane(), script, json!([{ "perm": "project:read" }]));
    let plugin = load_plugin(tmp.path(), None, node().as_deref()).unwrap();
    let work = TempDir::new().unwrap();
    let calls = Calls::new(plugin.manifest.permissions.clone(), snap.clone(), None);
    let mut host = FakeHost::new(&plugin, run_dirs(&work), calls);
    let project = snap.project.id.clone();
    let timeout = Duration::from_secs(2);

    // `start` is queued; the replies to the calls fill the queue and expire at the deadline,
    // and the `cancel` that follows expires at its own limit: the job ends then, not later
    // (unless `start` itself never reached the queue: then there was no cleanup to time).
    let mut p = host.spawn(true).unwrap();
    FakeHost::hello(&mut p).unwrap();
    let t = Instant::now();
    let run = host.run(&mut p, &ui_job(timeout, &project));
    // wall-clock: the test's point: each write gives up at its own deadline
    let took = t.elapsed();
    p.kill();
    check_queue_cleanup(&run, took, timeout);

    // With the queue already full, `start` expires at the job's deadline and `shutdown` at
    // its own.
    let mut p = host.spawn(true).unwrap();
    FakeHost::hello(&mut p).unwrap();
    if !saturate(|m, d| p.send_by(m, d)) {
        eprintln!("the writer queue did not fill: the rest of this smoke test did not happen");
        return;
    }
    let t = Instant::now();
    let run = host.run(&mut p, &ui_job(timeout, &project));
    // wall-clock: the test's point: each write gives up at its own deadline
    let took = t.elapsed();
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    assert!(
        took >= timeout - Duration::from_millis(50) && took < timeout + Duration::from_secs(5),
        "start did not expire at the deadline: {took:?}"
    );
    let t = Instant::now();
    let err = FakeHost::shutdown(&mut p).unwrap_err();
    // wall-clock: the test's point: each write gives up at its own deadline
    let took = t.elapsed();
    assert!(err.contains("stdin stayed blocked"), "{err}");
    assert!(
        took >= SETTLE_WAIT - Duration::from_millis(50)
            && took < SETTLE_WAIT + Duration::from_secs(5),
        "shutdown did not expire at its limit: {took:?}"
    );
}

/// A runtime finding names no path, as the other code profiles' (a spawn error carries its
/// program's): the node probe passes, then the program is gone when the render starts it.
#[cfg(unix)]
#[test]
fn a_runtime_finding_names_no_path() {
    use std::os::unix::fs::PermissionsExt as _;
    let pkg = write_runtime_plugin(one_pane(), "", json!([]));
    let tools = TempDir::new().unwrap();
    let fake = tools.path().join("node");
    fs::write(&fake, "#!/bin/sh\necho v24.22.0\nrm -f \"$0\"\n").unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let opts = Options {
        profile: Profile::Ui,
        node: Some(fake),
        ..Options::new(pkg.path())
    };
    let r = fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e}: {}", json!(e.details)));
    let shown = serde_json::to_string(&r).unwrap();
    assert!(!r.ok, "{shown}");
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == "PLUGIN_RUNTIME_UNAVAILABLE"),
        "{shown}"
    );
    for root in [pkg.path(), tools.path()] {
        assert!(!shown.contains(root.to_str().unwrap()), "{shown}");
    }
    assert!(
        r.findings
            .iter()
            .all(|f| !fin_plugin_test::scan::has_path(&f.message)
                && !fin_plugin_test::scan::has_path(&f.details.to_string())),
        "{shown}"
    );
}
