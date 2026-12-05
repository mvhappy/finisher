use std::path::{Path, PathBuf};

#[cfg(unix)]
use fin_jobhost::{ProcessTree, TreeCommand};
use fin_plugin_api::protocol::UiRender;
use serde_json::Map;

use super::*;
use crate::fixtures::Snapshot;
#[cfg(unix)]
use crate::plugin::Program;

/// A native `ui` plugin whose program (`exe`) runs `sh` (Unix, after a `#!/bin/sh` line) or
/// `cmd` (Windows, a `.cmd` script).
pub(super) fn native_ui_plugin(dir: &Path, sh: &str, cmd: &str) -> PathBuf {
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

/// Loads the plugin in `pkg`, starts `exe` through a [`ProcessTree`], waits for `ready` (a file
/// the script creates) when given, and runs one warm `ui` render job on it with `timeout`,
/// cancelled when `cancel`.
#[cfg(unix)]
fn run_ui_job(
    pkg: &Path,
    exe: &Path,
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
    let mut p = PluginProcess::from_tree(tree, true);
    if let Some(ready) = ready {
        let until = Instant::now() + Duration::from_secs(10);
        while !ready.exists() {
            assert!(Instant::now() < until, "the plugin did not start");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let job = ui_job(&snap, None, timeout, cancel);
    let run = host.run(&mut p, &job);
    p.kill();
    run
}

/// A warm `ui` render job of the surface `pane`.
pub(super) fn ui_job(
    snap: &Snapshot,
    submitted: Option<Instant>,
    timeout: Duration,
    cancel: bool,
) -> Job<'static> {
    Job {
        command: "pane",
        body: JobBody::UiRender {
            render: UiRender {
                surface: "pane".into(),
                context: Map::new(),
                project: snap.project.id.clone(),
                branch: "main".into(),
                args: None,
            },
        },
        submitted,
        timeout,
        phase: if cancel { "cancel" } else { "warm" },
        cancel,
    }
}

/// Smoke: a worker that exits 7 without answering, right after its `start`, while a descendant
/// keeps its stdout open. The exit grace ends some 4.5 s before the 5 s deadline; the verdict is
/// the crash, with its exit code (the exit is sampled at the cutoff either way). The script is
/// waiting at its `read` before the job starts (its `ready` file).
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
    let run = run_ui_job(
        pkg.path(),
        &exe,
        Duration::from_secs(5),
        false,
        Some(&ready),
    );
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
    assert!(run.after_cancel_ms.is_none(), "no cancel was sent: {run:?}");
}
