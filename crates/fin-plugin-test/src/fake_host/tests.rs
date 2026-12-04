use std::path::{Path, PathBuf};

use fin_jobhost::{ProcessTree, TreeCommand};
use fin_plugin_api::protocol::UiRender;
use serde_json::Map;

use super::*;
use crate::fixtures::Snapshot;
use crate::plugin::Program;

/// How long the stdout reader holds each event: from the plugin's exit (a few milliseconds after
/// the start) past the cancel checkpoint ([`CANCEL_AFTER`]), inside the exit grace (500 ms).
const READER_DELAY: Duration = Duration::from_millis(350);

/// A native `ui` plugin whose program (`exe`) reads its `start`, writes `line` and exits 0.
fn result_then_exit(dir: &Path, line: &str) -> PathBuf {
    native_ui_plugin(
        dir,
        &format!("read start\necho '{line}'\nexit 0\n"),
        &format!("@set /p start=\r\n@echo {line}\r\n@exit /b 0\r\n"),
    )
}

/// A native `ui` plugin whose program (`exe`) runs `sh` (Unix, after a `#!/bin/sh` line) or
/// `cmd` (Windows, a `.cmd` script).
fn native_ui_plugin(dir: &Path, sh: &str, cmd: &str) -> PathBuf {
    std::fs::create_dir_all(dir.join("messages")).unwrap();
    std::fs::write(
        dir.join("messages/en.json"),
        r#"{ "pane.title": "Pane", "pane.text": "Text" }"#,
    )
    .unwrap();
    let manifest = json!({
        "manifestVersion": 1,
        "id": "@example/ui-checkpoint",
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
                "darwin-arm64": "bin/p",
                "linux-x64": "bin/p",
                "linux-arm64": "bin/p",
                "win32-x64": "bin/p.cmd"
            }
        },
        "permissions": [],
        "messages": "messages",
        "locales": ["en"],
        "contributes": { "ui": { "surfaces": { "panes": [{
            "id": "pane",
            "title": "pane.title",
            "tree": [{ "type": "text", "text": { "key": "pane.text" } }],
            "state": { "type": "object", "additionalProperties": false, "properties": { "ok": { "type": "boolean" } } }
        }] } } }
    });
    std::fs::write(
        dir.join(fin_plugin_api::MANIFEST_FILE),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
    if cfg!(windows) {
        let exe = dir.join("p.cmd");
        std::fs::write(&exe, cmd).unwrap();
        exe
    } else {
        let exe = dir.join("p");
        std::fs::write(&exe, format!("#!/bin/sh\n{sh}")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        exe
    }
}

/// A cancel run whose plugin writes its result and exits before the cancel checkpoint, while
/// the reader passes the result on only after it: the checkpoint answers a provisional end, the
/// loop cancels and reads on, and the result is recorded, not `PLUGIN_CRASHED`.
#[test]
fn a_result_queued_across_the_cancel_checkpoint_is_recorded() {
    let value = json!({ "state": { "ok": true } });
    let line = result_line(&value);
    let pkg = tempfile::TempDir::new().unwrap();
    let exe = result_then_exit(pkg.path(), &line);
    let run = run_ui_job(
        pkg.path(),
        &exe,
        READER_DELAY,
        Duration::from_secs(10),
        true,
        None,
    );
    assert_eq!(run.ended, Ended::Result(value), "{run:?}");
    // The checkpoint came first: the cancel was sent before the result was read.
    assert!(run.after_cancel_ms.is_some(), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
}

/// The first job's (`j1`) `result` carrying `value`, as one envelope line without its newline.
fn result_line(value: &Value) -> String {
    let line = fin_jobs::codec::encode(
        1,
        &WorkerMsg::Result {
            job: "j1".into(),
            value: value.clone(),
        },
    )
    .unwrap();
    String::from_utf8(line).unwrap().trim_end().to_owned()
}

/// Loads the plugin in `pkg`, starts `exe` through a [`ProcessTree`] (its reader holding each
/// event `reader_delay`), waits for `ready` (a file the script creates) when given, and runs one
/// warm `ui` render job on it with `timeout`, cancelled when `cancel`.
fn run_ui_job(
    pkg: &Path,
    exe: &Path,
    reader_delay: Duration,
    timeout: Duration,
    cancel: bool,
    ready: Option<&Path>,
) -> JobRun {
    let plugin = crate::plugin::load(pkg, Some(exe), None).unwrap();
    let work = tempfile::TempDir::new().unwrap();
    let dirs = RunDirs {
        tmp: work.path().to_path_buf(),
        data: None,
        job: None,
    };
    let snap = Snapshot::builtin();
    let calls = Calls::new(Vec::new(), snap.clone(), None);
    let mut host = FakeHost::new(&plugin, dirs.clone(), calls);
    let Program::Native { exe } = &plugin.program else {
        panic!("a native plugin");
    };
    let cmd = TreeCommand {
        program: exe.clone(),
        args: Vec::new(),
        env: crate::process::child_env(&plugin.dir, &dirs),
        cwd: dirs.tmp.clone(),
    };
    let tree = ProcessTree::spawn(&cmd).unwrap();
    let mut p = PluginProcess::from_tree_with(tree, true, reader_delay);
    if let Some(ready) = ready {
        let until = Instant::now() + Duration::from_secs(10);
        while !ready.exists() {
            assert!(Instant::now() < until, "the plugin did not start");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let job = Job {
        command: "pane",
        body: JobBody::UiRender {
            render: UiRender {
                surface: "pane".into(),
                context: Map::new(),
                project: snap.project.id.clone(),
                branch: "main".into(),
            },
        },
        submitted: None,
        timeout,
        phase: if cancel { "cancel" } else { "warm" },
        cancel,
    };
    let run = host.run(&mut p, &job);
    p.kill();
    run
}

/// A worker that exits 7 without answering, well before the job's deadline, while a descendant
/// keeps its stdout open: the drain's grace (500 ms, longer than the whole 400 ms timeout) ends
/// after the deadline, yet the verdict is the crash, with its exit code, not a timeout. The
/// script is waiting at its `read` before the job starts (its `ready` file), so its exit comes
/// right after the `start`.
#[cfg(unix)]
#[test]
fn a_crash_before_the_deadline_is_not_a_timeout() {
    let pkg = tempfile::TempDir::new().unwrap();
    let ready = pkg.path().join("ready");
    let script = format!(
        "sleep 30 &\ntouch '{}'\nread start\nexit 7\n",
        ready.display()
    );
    let exe = native_ui_plugin(pkg.path(), &script, "");
    let t = Instant::now();
    let run = run_ui_job(
        pkg.path(),
        &exe,
        Duration::ZERO,
        Duration::from_millis(400),
        false,
        Some(&ready),
    );
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
    assert!(run.after_cancel_ms.is_none(), "no cancel was sent: {run:?}");
    // The descendant held the pipe: the end came from the drain's grace, past the deadline.
    assert!(
        t.elapsed() >= Duration::from_millis(400),
        "{:?}",
        t.elapsed()
    );
}

/// The same within a cancel's grace: a worker that ignores the cancel but exits 7 shortly
/// before the cancel's limit ([`CANCEL_LIMIT`] after it), a descendant holding its stdout, ends
/// as a crash, not as an ignored cancel.
#[cfg(unix)]
#[test]
fn a_crash_before_the_cancel_limit_is_not_an_ignored_cancel() {
    let pkg = tempfile::TempDir::new().unwrap();
    let ready = pkg.path().join("ready");
    // The cancel comes CANCEL_AFTER (200 ms) after the start, its limit 2 s later: the exit at
    // about 1.95 s is seen inside the limit's last 500 ms, so the drain's grace crosses it.
    let script = format!(
        "sleep 30 &\ntouch '{}'\nread start\nsleep 1.95\nexit 7\n",
        ready.display()
    );
    let exe = native_ui_plugin(pkg.path(), &script, "");
    let run = run_ui_job(
        pkg.path(),
        &exe,
        Duration::ZERO,
        Duration::from_secs(10),
        true,
        Some(&ready),
    );
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
    assert!(run.after_cancel_ms.is_some(), "{run:?}");
}

/// Codex's repro: the worker exits 7 well before the 300 ms deadline while a descendant holds
/// its stdout, and the descendant writes the first valid `result` at about 450 ms, after the
/// deadline but inside the exit grace. The drain reads it, but it came after the cutoff: the
/// verdict is the crash.
#[cfg(unix)]
#[test]
fn a_result_after_the_deadline_does_not_turn_a_crash_into_a_result() {
    let pkg = tempfile::TempDir::new().unwrap();
    let ready = pkg.path().join("ready");
    let line = result_line(&json!({ "state": { "ok": true } }));
    let script = format!(
        "touch '{}'\nread start\n(sleep 0.45; echo '{line}') &\nsleep 0.1\nexit 7\n",
        ready.display()
    );
    let exe = native_ui_plugin(pkg.path(), &script, "");
    let run = run_ui_job(
        pkg.path(),
        &exe,
        Duration::ZERO,
        Duration::from_millis(300),
        false,
        Some(&ready),
    );
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
}

/// The same past a cancel's limit: the worker ignores the cancel and exits 7 at about 2 s,
/// inside the limit ([`CANCEL_LIMIT`] after the cancel at [`CANCEL_AFTER`]), and a descendant
/// writes a `result` at about 2.35 s, after the limit but inside the exit grace. The expired
/// cancel window is not reopened: the verdict is the crash.
#[cfg(unix)]
#[test]
fn a_result_after_the_cancel_limit_does_not_turn_a_crash_into_a_result() {
    let pkg = tempfile::TempDir::new().unwrap();
    let ready = pkg.path().join("ready");
    let line = result_line(&json!({ "state": { "ok": true } }));
    let script = format!(
        "touch '{}'\nread start\n(sleep 2.35; echo '{line}') &\nsleep 2\nexit 7\n",
        ready.display()
    );
    let exe = native_ui_plugin(pkg.path(), &script, "");
    let run = run_ui_job(
        pkg.path(),
        &exe,
        Duration::ZERO,
        Duration::from_secs(10),
        true,
        Some(&ready),
    );
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
    assert!(run.after_cancel_ms.is_some(), "{run:?}");
}

/// A `result` the worker wrote right before it exited, read from stdout before the 200 ms
/// deadline, but passed on by the reader only after it (held [`READER_DELAY`], 350 ms) during
/// the post-exit drain: it was received by the cutoff, so it is the verdict.
#[cfg(unix)]
#[test]
fn a_result_received_before_the_deadline_counts_when_drained_after_it() {
    let pkg = tempfile::TempDir::new().unwrap();
    let ready = pkg.path().join("ready");
    let value = json!({ "state": { "ok": true } });
    let line = result_line(&value);
    let script = format!(
        "touch '{}'\nread start\necho '{line}'\nexit 0\n",
        ready.display()
    );
    let exe = native_ui_plugin(pkg.path(), &script, "");
    let run = run_ui_job(
        pkg.path(),
        &exe,
        READER_DELAY,
        Duration::from_millis(200),
        false,
        Some(&ready),
    );
    assert_eq!(run.ended, Ended::Result(value), "{run:?}");
    // Recorded past the deadline: the result came through the drain.
    assert!(run.ms >= 200, "{run:?}");
}
