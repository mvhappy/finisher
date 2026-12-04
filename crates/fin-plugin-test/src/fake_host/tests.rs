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
        std::fs::write(
            &exe,
            format!("@set /p start=\r\n@echo {line}\r\n@exit /b 0\r\n"),
        )
        .unwrap();
        exe
    } else {
        let exe = dir.join("p");
        std::fs::write(
            &exe,
            format!("#!/bin/sh\nread start\necho '{line}'\nexit 0\n"),
        )
        .unwrap();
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
    let line = fin_jobs::codec::encode(
        1,
        &WorkerMsg::Result {
            job: "j1".into(),
            value: value.clone(),
        },
    )
    .unwrap();
    let line = String::from_utf8(line).unwrap();
    let pkg = tempfile::TempDir::new().unwrap();
    let exe = result_then_exit(pkg.path(), line.trim_end());
    let plugin = crate::plugin::load(pkg.path(), Some(&exe), None).unwrap();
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
    let mut p = PluginProcess::from_tree_with(tree, true, READER_DELAY);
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
        timeout: Duration::from_secs(10),
        phase: "cancel",
        cancel: true,
    };
    let run = host.run(&mut p, &job);
    p.kill();
    assert_eq!(run.ended, Ended::Result(value), "{run:?}");
    // The checkpoint came first: the cancel was sent before the result was read.
    assert!(run.after_cancel_ms.is_some(), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
}
