//! The `ui` conformance profile (plan 8K Task 13; first-class spec §5, §7.3):
//! - surfaces validate against `fin-plugin-api`'s closed vocabulary, host-context table,
//!   live-source boundary and expression form;
//! - stateful surfaces run `ui.render` (`plugin.ui` v1) through the fake host under a fixture
//!   host context and match their declared `state` schema and 64 KiB bound (snapshot assertions);
//! - every button, tool, card button and keybinding names a command the plugin itself contributes;
//! - themes refuse unknown/locked tokens and CSS/font URLs, and fail on WCAG AA contrast breaches;
//! - keybindings refuse reserved chords and invalid chord grammar;
//! - U7 agent parity (`UI_AGENT_PARITY`) and missing labels (`UI_LABEL_MISSING`) fail identically
//!   for bundled, registry and dev sources;
//! - a plugin with no `ui.*` contributions gets a clear finding (`UI_NO_CONTRIBUTIONS`), never a
//!   vacuous pass;
//! - a plugin that crashes or hangs in `ui.render` gets a bounded timeout and a failed check and
//!   leaves no orphaned process.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use fin_plugin_api::SourceClass;
use fin_plugin_test::fixtures::load_ui_context;
use fin_plugin_test::{Options, Profile, Report};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn node() -> Option<PathBuf> {
    std::env::var_os("FIN_PLUGIN_TEST_NODE").map(PathBuf::from)
}

/// The TypeScript UI fixture plugin with its SDK bundle built (`dist/` is git-ignored).
fn ts_ui() -> PathBuf {
    static BUILT: std::sync::Once = std::sync::Once::new();
    let dir = fixtures_dir().join("ts-ui");
    BUILT.call_once(|| {
        let node_bin = node().unwrap_or_else(|| PathBuf::from("node"));
        let status = Command::new(node_bin)
            .arg(dir.join("build.mjs"))
            .status()
            .unwrap();
        assert!(status.success(), "build the ts-ui bundle");
    });
    dir
}

fn copy_tree(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

fn copy_ts_ui() -> TempDir {
    let tmp = TempDir::new().unwrap();
    copy_tree(&ts_ui(), tmp.path());
    tmp
}

fn edit_json(path: &Path, f: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    f(&mut v);
    fs::write(path, serde_json::to_string_pretty(&v).unwrap()).unwrap();
}

fn run_ui(dir: &Path) -> Report {
    run_ui_with(dir, None, None)
}

fn run_ui_with(
    dir: &Path,
    ui_context: Option<Map<String, Value>>,
    source: Option<SourceClass>,
) -> Report {
    let opts = Options {
        profile: Profile::Ui,
        node: node(),
        ui_context,
        source,
        ..Options::new(dir)
    };
    fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e}: {}", json!(e.details)))
}

/// Writes a minimal `node` plugin with one or more stateful panes and a custom JS script.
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
        "contributes": {
            "ui": {
                "surfaces": {
                    "panes": panes
                }
            }
        }
    });
    fs::write(
        tmp.path().join("finisher-plugin.json"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
    tmp
}

/// Writes a pure `content` UI pack (no code runtime).
fn write_content_ui_pack(ui: Value, preview: Value, requires: Value, messages: Value) -> TempDir {
    let tmp = TempDir::new().unwrap();
    fs::create_dir_all(tmp.path().join("messages")).unwrap();
    fs::write(
        tmp.path().join("messages/en.json"),
        serde_json::to_string_pretty(&messages).unwrap(),
    )
    .unwrap();
    let manifest = json!({
        "manifestVersion": 1,
        "id": "@example/ui-pack",
        "version": "0.1.0",
        "kind": "content",
        "hostApi": "^1.6",
        "requires": requires,
        "preview": preview,
        "license": "MIT",
        "publisher": { "name": "Finisher tests" },
        "messages": "messages",
        "locales": ["en"],
        "contributes": { "ui": ui }
    });
    fs::write(
        tmp.path().join("finisher-plugin.json"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
    tmp
}

#[test]
fn ui_profile_validates_surfaces() {
    assert_eq!(Profile::parse("ui").unwrap(), Profile::Ui);
    assert_eq!(Profile::Ui.name(), "ui");

    // 1. Valid code UI plugin passes cleanly.
    let ok = run_ui(&ts_ui());
    assert!(
        ok.ok,
        "expected pass, got findings:\n{}",
        serde_json::to_string_pretty(&ok.findings).unwrap()
    );
    assert_eq!(ok.profile, "ui");
    assert_eq!(ok.plugin, "@example/ts-ui@0.1.0");
    assert_eq!(ok.runtime, "node");
    let ui = ok.ui.as_ref().expect("ui report section");
    assert!(ui.kinds.contains(&"ui.surfaces"));
    assert!(ui.themes.contains(&"studio-dark".to_string()));
    assert!(ui.keymaps.contains(&"studio-keys".to_string()));
    assert!(ui.layouts.contains(&"studio-layout".to_string()));

    // 2. Pure content UI pack (theme + stateless pane) passes without spawning any process.
    {
        let tmp = write_content_ui_pack(
            json!({
                "surfaces": {
                    "panes": [{
                        "id": "notes",
                        "title": "pane.notes",
                        "tree": [{ "type": "text", "text": { "key": "pane.body" } }]
                    }]
                },
                "themes": [{
                    "name": "calm-dark",
                    "title": "theme.calm",
                    "base": "dark",
                    "tokens": { "bg-canvas": "#101216", "fg-primary": "#f5f7fa" }
                }]
            }),
            json!(["ui.surfaces", "ui.themes"]),
            json!(["kind:ui.surfaces", "kind:ui.themes", "field:preview"]),
            json!({
                "pane.notes": "Notes",
                "pane.body": "Stateless pane body",
                "theme.calm": "Calm Dark"
            }),
        );
        let r = run_ui(tmp.path());
        assert!(r.ok, "{:?}", r.findings);
        assert_eq!(r.runtime, "content");
        assert!(r.calls.is_empty());
    }

    // 3. Unknown element in the declarative vocabulary fails with PLUGIN_MANIFEST_INVALID.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["surfaces"]["panes"][1]["tree"] =
                json!([{ "type": "marquee", "text": { "key": "pane.text" } }]);
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.code == "PLUGIN_MANIFEST_INVALID" && f.details["reason"] == "schema"),
            "{:?}",
            r.findings
        );
    }

    // 4. Reserved `view` element is refused.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["surfaces"]["panes"][1]["tree"] = json!([{ "type": "view" }]);
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.code == "PLUGIN_MANIFEST_INVALID" && f.details["reason"] == "reserved"),
            "{:?}",
            r.findings
        );
    }

    // 5. Unknown surface key under `contributes.ui` is a schema finding.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["nonsense"] = json!([]);
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.code == "PLUGIN_MANIFEST_INVALID" && f.details["reason"] == "schema"),
            "{:?}",
            r.findings
        );
    }

    // 6. Unknown host-context path in `dependsOn` or `when` fails with a named finding.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["surfaces"]["panes"][0]["dependsOn"] = json!(["no.such.path"]);
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| {
                f.check == "state"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "contextPath"
            }),
            "{:?}",
            r.findings
        );
    }

    // 7. Live source in `dependsOn` or `when` fails with a named finding.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["surfaces"]["panes"][0]["dependsOn"] = json!(["transport.time"]);
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| {
                f.check == "state"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["source"] == "transport.time"
            }),
            "{:?}",
            r.findings
        );
    }
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["surfaces"]["panes"][1]["when"] =
                json!({ "gt": [{ "path": "audio.levels.master" }, 0.5] });
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| {
                f.check == "state"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "liveSource"
            }),
            "{:?}",
            r.findings
        );
    }

    // 8. A plugin with NO `ui.*` contributions — or with declared but empty `ui.*` arrays — gets a
    //    clear finding (`UI_NO_CONTRIBUTIONS`), never a vacuous pass.
    {
        let r = run_ui(&Path::new(ROOT).join("examples/plugins/agent-content"));
        assert!(!r.ok, "plugin with no ui.* contributions must not pass");
        assert!(
            r.findings.iter().any(|f| f.code == "UI_NO_CONTRIBUTIONS"),
            "{:?}",
            r.findings
        );
    }
    {
        let tmp = write_content_ui_pack(json!({}), json!([]), json!([]), json!({}));
        let r = run_ui(tmp.path());
        assert!(!r.ok, "empty contributes.ui must not pass");
        assert!(
            r.findings.iter().any(|f| f.code == "UI_NO_CONTRIBUTIONS"),
            "{:?}",
            r.findings
        );
    }
    {
        let tmp = write_content_ui_pack(
            json!({ "themes": [] }),
            json!(["ui.themes"]),
            json!(["kind:ui.themes", "field:preview"]),
            json!({}),
        );
        let r = run_ui(tmp.path());
        assert!(!r.ok, "empty themes array must not pass vacuously");
        assert!(
            r.findings.iter().any(|f| {
                f.code == "UI_NO_CONTRIBUTIONS" && f.details["emptyKinds"] == json!(["ui.themes"])
            }),
            "{:?}",
            r.findings
        );
    }
    {
        let tmp = write_content_ui_pack(
            json!({ "surfaces": { "panes": [] } }),
            json!(["ui.surfaces"]),
            json!(["kind:ui.surfaces", "field:preview"]),
            json!({}),
        );
        let r = run_ui(tmp.path());
        assert!(!r.ok, "empty panes array must not pass vacuously");
        assert!(
            r.findings.iter().any(|f| {
                f.code == "UI_NO_CONTRIBUTIONS" && f.details["emptyKinds"] == json!(["ui.surfaces"])
            }),
            "{:?}",
            r.findings
        );
    }
    {
        let tmp = write_content_ui_pack(
            json!({
                "themes": [],
                "surfaces": {
                    "panes": [{
                        "id": "notes",
                        "title": "pane.notes",
                        "tree": [{ "type": "text", "text": { "key": "pane.body" } }]
                    }]
                }
            }),
            json!(["ui.surfaces", "ui.themes"]),
            json!(["kind:ui.surfaces", "kind:ui.themes", "field:preview"]),
            json!({ "pane.notes": "Notes", "pane.body": "Body" }),
        );
        let r = run_ui(tmp.path());
        assert!(
            !r.ok,
            "declared empty ui.themes beside a valid pane must still fail"
        );
        assert!(
            r.findings.iter().any(|f| {
                f.code == "UI_NO_CONTRIBUTIONS" && f.details["emptyKinds"] == json!(["ui.themes"])
            }),
            "{:?}",
            r.findings
        );
    }
}

#[test]
fn state_matches_schema_under_fixture_context() {
    // 1. Load fixture host context JSON, plus inject a live source and undeclared path to prove
    //    `render_context` filters them out before `ui.render` sees them.
    let mut ctx = load_ui_context(&fixtures_dir().join("ui-context.json")).unwrap();
    ctx.insert("transport.time".into(), json!(42.0));
    ctx.insert("no.such.path".into(), json!("leaked"));

    let r = run_ui_with(&ts_ui(), Some(ctx), None);
    assert!(
        r.ok,
        "expected pass, got findings:\n{}",
        serde_json::to_string_pretty(&r.findings).unwrap()
    );
    let ui = r.ui.as_ref().unwrap();

    // Snapshot assertion on stateful statusItem `selection-status`, including `documentJson`.
    let status = ui
        .surfaces
        .iter()
        .find(|s| s.kind == "statusItem" && s.id == "selection-status")
        .expect("selection-status surface report");
    assert!(status.stateful);
    assert_eq!(status.context, Some(json!({ "selection.count": 2 })));
    assert_eq!(status.state, Some(json!({ "summary": "2 items" })));
    assert_eq!(
        status.document_json.as_deref(),
        Some(r#"{"summary":"2 items"}"#)
    );
    assert_eq!(status.render.as_ref().unwrap().outcome, "state");

    // Snapshot assertion on stateful pane `takes`: only declared host-context paths entered
    // `call.context` (never `transport.time` or `no.such.path`), and both `state` and
    // `documentJson` text match the exact snapshot.
    let takes = ui
        .surfaces
        .iter()
        .find(|s| s.kind == "pane" && s.id == "takes")
        .expect("takes surface report");
    assert!(takes.stateful);
    assert_eq!(
        takes.context,
        Some(json!({
            "branch.id": "main",
            "project.id": "p1",
            "selection.count": 2,
            "selection.ids": ["adj1", "adj2"],
        }))
    );
    let expected_takes = json!({
        "rows": [{ "title": "2 selected (adj1,adj2)" }],
        "contextKeys": ["branch.id", "project.id", "selection.count", "selection.ids"],
    });
    assert_eq!(takes.state, Some(expected_takes.clone()));
    let doc_text = takes
        .document_json
        .as_deref()
        .expect("stateful render populates documentJson");
    assert_eq!(
        serde_json::from_str::<Value>(doc_text).unwrap(),
        expected_takes
    );
    // Round-trips cleanly as the #964 RPC result shape (`PluginUiRenderResult`).
    let rpc_result: fin_plugin_api::protocol::PluginUiRenderResult =
        serde_json::from_value(json!({ "documentJson": doc_text })).unwrap();
    assert_eq!(rpc_result.document_json.as_deref(), Some(doc_text));
    assert_eq!(takes.render.as_ref().unwrap().outcome, "state");

    // Stateless pane `overview` runs no `ui.render` job and has no `documentJson`.
    let overview = ui
        .surfaces
        .iter()
        .find(|s| s.kind == "pane" && s.id == "overview")
        .expect("overview surface report");
    assert!(!overview.stateful);
    assert!(overview.render.is_none());
    assert!(overview.state.is_none());
    assert!(overview.document_json.is_none());

    // Targeting an unknown surface produces `UI_SURFACE_UNKNOWN {plugin, surface}` as on the server.
    {
        let opts = Options {
            profile: Profile::Ui,
            node: node(),
            ui_surface: Some("no-such-surface".into()),
            ..Options::new(ts_ui())
        };
        let r = fin_plugin_test::run(&opts).unwrap();
        assert!(!r.ok);
        let f = r
            .findings
            .iter()
            .find(|f| f.code == "UI_SURFACE_UNKNOWN")
            .unwrap_or_else(|| panic!("expected UI_SURFACE_UNKNOWN, got {:?}", r.findings));
        assert_eq!(f.check, "surfaces");
        assert_eq!(f.details["plugin"], "@example/ts-ui");
        assert_eq!(f.details["surface"], "no-such-surface");
    }

    let simple_pane = |id: &str| {
        json!([{
            "id": id,
            "title": "pane.title",
            "tree": [{ "type": "text", "text": { "key": "pane.text" } }],
            "state": {
                "type": "object",
                "additionalProperties": false,
                "required": ["text"],
                "properties": {
                    "text": { "type": "string", "maxLength": 200000 }
                }
            }
        }])
    };

    // 2. State document violating its declared schema fails with `UI_STATE_INVALID`.
    {
        let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    send("result", { job: m.job.id, value: { state: { text: 123, extra: true } } });
    send("ready", {});
  } else if (m.t === "shutdown") process.exit(0);
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
        let tmp = write_runtime_plugin(simple_pane("bad-schema"), script, json!([]));
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        let f = r
            .findings
            .iter()
            .find(|f| f.check == "state" && f.code == "UI_STATE_INVALID")
            .unwrap_or_else(|| panic!("expected UI_STATE_INVALID, got {:?}", r.findings));
        assert_eq!(f.details["plugin"], "@example/ui-runtime");
        assert_eq!(f.details["surface"], "bad-schema");
        assert!(!f.details["problems"].as_array().unwrap().is_empty());
    }

    // 3. State document over 64 KiB fails with `UI_STATE_INVALID` (`reason: "size"`).
    {
        let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    send("result", { job: m.job.id, value: { state: { text: "x".repeat(70 * 1024) } } });
    send("ready", {});
  } else if (m.t === "shutdown") process.exit(0);
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
        let tmp = write_runtime_plugin(simple_pane("oversized"), script, json!([]));
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        let f = r
            .findings
            .iter()
            .find(|f| f.check == "state" && f.code == "UI_STATE_INVALID")
            .unwrap_or_else(|| panic!("expected UI_STATE_INVALID, got {:?}", r.findings));
        assert_eq!(f.details["problems"][0]["reason"], "size");
    }

    // 4. Server parity on render results (`apps/finisherd/src/plugins/ui/documents.ts`):
    //    (a) missing `state` produces `UI_STATE_INVALID` (same as the server, not `PLUGIN_PROTOCOL`);
    //    (b) valid `state` alongside an extra wrapper field passes (same as the server);
    //    (c) a broken envelope line still fails with `PLUGIN_PROTOCOL`, never a panic.
    {
        let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    send("result", { job: m.job.id, value: { notState: "bad" } });
    send("ready", {});
  } else if (m.t === "shutdown") process.exit(0);
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
        let tmp = write_runtime_plugin(simple_pane("missing-state"), script, json!([]));
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        let f = r
            .findings
            .iter()
            .find(|f| f.check == "state" && f.code == "UI_STATE_INVALID")
            .unwrap_or_else(|| panic!("expected UI_STATE_INVALID, got {:?}", r.findings));
        assert_eq!(f.details["plugin"], "@example/ui-runtime");
        assert_eq!(f.details["surface"], "missing-state");
    }
    {
        let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    send("result", { job: m.job.id, value: { state: { text: "ok" }, extraWrapperField: 42 } });
    send("ready", {});
  } else if (m.t === "shutdown") process.exit(0);
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
        let tmp = write_runtime_plugin(simple_pane("extra-wrapper"), script, json!([]));
        let r = run_ui(tmp.path());
        assert!(
            r.ok,
            "extra wrapper field around valid state must pass like the server: {:?}",
            r.findings
        );
        let s = &r.ui.as_ref().unwrap().surfaces[0];
        assert_eq!(s.state, Some(json!({ "text": "ok" })));
        assert_eq!(s.document_json.as_deref(), Some(r#"{"text":"ok"}"#));
    }
    {
        let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    process.stdout.write("not-valid-json\n");
  }
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
        let tmp = write_runtime_plugin(simple_pane("broken-wire"), script, json!([]));
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "protocol" && f.code == "PLUGIN_PROTOCOL"),
            "{:?}",
            r.findings
        );
    }

    // 5. `net.fetch` and `job.submit` from a `plugin.ui` render job are refused (`surfaceJob`).
    {
        let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
let cid = 0;
const pending = new Map();
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
const call = (method, params) => new Promise((res) => { const id = ++cid; pending.set(id, res); send("call", { id, method, params }); });
const rl = createInterface({ input: process.stdin });
rl.on("line", async (line) => {
  const m = JSON.parse(line);
  if (m.t === "reply") { pending.get(m.id)?.(m); pending.delete(m.id); }
  else if (m.t === "start") {
    await call("net.fetch", { request: { method: "GET", url: "https://api.example.org/" } });
    await call("job.submit", { kind: "plugin.analyze", params: {} });
    send("result", { job: m.job.id, value: { state: { text: "ok" } } });
    send("ready", {});
  } else if (m.t === "shutdown") process.exit(0);
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
        let tmp = write_runtime_plugin(
            simple_pane("egress-attempt"),
            script,
            json!([{ "perm": "net", "origins": ["https://api.example.org"] }]),
        );
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| {
                f.code == "EGRESS_DENIED"
                    && f.details["reason"] == "surfaceJob"
                    && f.details["kind"] == "plugin.ui"
            }),
            "{:?}",
            r.findings
        );
        assert!(
            r.findings.iter().any(|f| {
                f.code == "PLUGIN_PERMISSION_DENIED"
                    && f.details["perm"] == "jobs:submit"
                    && f.details["reason"] == "surfaceJob"
            }),
            "{:?}",
            r.findings
        );
    }
}

#[test]
fn every_button_names_existing_command() {
    // 1. Pane button naming a dangling command fails.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["surfaces"]["panes"][1]["tree"][1]["command"]["name"] =
                json!("no-such-cmd");
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| {
                f.check == "commands"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "commandUnknown"
            }),
            "{:?}",
            r.findings
        );
    }

    // 2. Tool commit naming a dangling command fails.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["tools"][0]["commit"]["command"] = json!("missing-tool-cmd");
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| {
                f.check == "commands"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "commandUnknown"
            }),
            "{:?}",
            r.findings
        );
    }

    // 3. Card button naming a dangling command fails.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["surfaces"]["cards"][0]["tree"][1]["command"]["name"] =
                json!("missing-card-cmd");
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| {
                f.check == "commands"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "commandUnknown"
            }),
            "{:?}",
            r.findings
        );
    }

    // 4. Keybinding naming a dangling command or another plugin's command fails.
    for (cmd, reason) in [
        ("missing-kb-cmd", "commandUnknown"),
        ("plugin:@other/pack/run", "foreignCommand"),
    ] {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["keybindings"][0]["command"] = json!(cmd);
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok, "{cmd} should fail");
        assert!(
            r.findings.iter().any(|f| {
                f.check == "commands"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == reason
            }),
            "{cmd}: {:?}",
            r.findings
        );
    }
}

#[test]
fn themes_pass_tokens_and_contrast() {
    // 1. Unknown token is refused.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["themes"][0]["tokens"]["made-up-token"] = json!("#ffffff");
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| {
                f.check == "theme"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "tokenUnknown"
            }),
            "{:?}",
            r.findings
        );
    }

    // 2. Locked tokens from all four locked categories are refused:
    //    trust dialogs, attribution chrome, destructive, focus ring.
    for locked in [
        "trust-dialog-bg",
        "attribution-bg",
        "destructive-bg",
        "focus-ring",
    ] {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["themes"][0]["tokens"][locked] = json!("#ffffff");
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok, "locked token {locked} must fail");
        assert!(
            r.findings.iter().any(|f| {
                f.check == "theme"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "tokenLocked"
                    && f.details["token"] == locked
            }),
            "{locked}: {:?}",
            r.findings
        );
    }

    // 3. CSS `url(...)` and font URLs are refused.
    for (token, bad_val) in [
        ("bg-canvas", "url(https://evil.example/bg.png)"),
        ("font-ui", "https://evil.example/font.woff2"),
    ] {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["themes"][0]["tokens"][token] = json!(bad_val);
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok, "{token}={bad_val} must fail");
        assert!(
            r.findings.iter().any(|f| {
                f.check == "theme"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "tokenCssOrUrl"
            }),
            "{token}: {:?}",
            r.findings
        );
    }

    // 4. Contrast below WCAG AA is a failure finding (`lowContrast`, `ok == false`).
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["themes"][0]["tokens"]["bg-canvas"] = json!("#222222");
            v["contributes"]["ui"]["themes"][0]["tokens"]["fg-primary"] = json!("#333333");
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok, "contrast below AA must fail the ui profile");
        let f = r
            .findings
            .iter()
            .find(|f| f.check == "theme" && f.code == "lowContrast")
            .unwrap_or_else(|| panic!("expected lowContrast finding, got {:?}", r.findings));
        assert_eq!(f.details["theme"], "studio-dark");
        assert!(
            f.details["roles"]
                .as_array()
                .unwrap()
                .contains(&json!("fg-primary"))
        );
    }
}

#[test]
fn keybindings_avoid_reserved_chords() {
    // 1. Reserved chords on `ui.keybindings` (including non-canonical modifier order) fail.
    for chord in ["escape", "mod+q", "shift+mod+p"] {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["keybindings"][0]["chord"] = json!(chord);
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok, "reserved chord {chord} must fail");
        assert!(
            r.findings.iter().any(|f| {
                f.check == "keybindings"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "reservedChord"
            }),
            "{chord}: {:?}",
            r.findings
        );
    }

    // 2. Reserved chord on a tool's `keybinding` fails.
    {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["tools"][0]["keybinding"] = json!("escape");
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| {
                f.check == "keybindings"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "reservedChord"
            }),
            "{:?}",
            r.findings
        );
    }

    // 3. Invalid chord grammar fails.
    for bad in ["mod+hyper+k", "MOD+K", ""] {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["ui"]["keybindings"][0]["chord"] = json!(bad);
        });
        let r = run_ui(tmp.path());
        assert!(!r.ok, "invalid chord {bad:?} must fail");
        assert!(
            r.findings.iter().any(|f| {
                f.check == "keybindings"
                    && f.code == "PLUGIN_MANIFEST_INVALID"
                    && f.details["reason"] == "chord"
            }),
            "{bad:?}: {:?}",
            r.findings
        );
    }
}

#[test]
fn parity_breach_fails_profile() {
    // 1. A `writes: true` command hidden from agents (`audience: ["ui"]`) reached by buttons,
    //    tools, cards and keybindings fails with `UI_AGENT_PARITY` identically across bundled,
    //    registry and dev sources.
    for (source, id) in [
        (SourceClass::Bundled, "@finisher/ts-ui"),
        (SourceClass::Registry, "@example/ts-ui"),
        (SourceClass::Dev, "@dev/ts-ui"),
    ] {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["id"] = json!(id);
            v["requires"]
                .as_array_mut()
                .unwrap()
                .push(json!("field:commands[].audience"));
            // `crop` writes and is reached by pane button, card button, tool commit and keymap.
            v["contributes"]["commands"][1]["audience"] = json!(["ui"]);
        });
        let r = run_ui_with(tmp.path(), None, Some(source));
        assert!(!r.ok, "{source:?} parity breach must fail");
        let parity_findings: Vec<_> = r
            .findings
            .iter()
            .filter(|f| f.check == "parity" && f.code == "UI_AGENT_PARITY")
            .collect();
        assert!(
            !parity_findings.is_empty(),
            "{source:?}: expected UI_AGENT_PARITY, got {:?}",
            r.findings
        );
        assert!(
            parity_findings
                .iter()
                .any(|f| f.details["command"] == "crop"),
            "{source:?}: {:?}",
            parity_findings
        );
    }

    // 2. A missing `label` on a button or tool fails with `UI_LABEL_MISSING` identically across
    //    bundled, registry and dev sources.
    for (source, id) in [
        (SourceClass::Bundled, "@finisher/ts-ui"),
        (SourceClass::Registry, "@example/ts-ui"),
        (SourceClass::Dev, "@dev/ts-ui"),
    ] {
        let tmp = copy_ts_ui();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["id"] = json!(id);
            v["contributes"]["ui"]["surfaces"]["panes"][1]["tree"][1]
                .as_object_mut()
                .unwrap()
                .remove("label");
        });
        let r = run_ui_with(tmp.path(), None, Some(source));
        assert!(!r.ok, "{source:?} missing label must fail");
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "labels" && f.code == "UI_LABEL_MISSING"),
            "{source:?}: {:?}",
            r.findings
        );
    }
}

#[test]
fn ui_render_crash_and_hang_fail_cleanly_without_orphans() {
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

    // 1. Crash during `first`: fails with `PLUGIN_CRASHED`, and `second` still renders in a fresh
    //    warm process.
    {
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
        let tmp = write_runtime_plugin(two_panes.clone(), script, json!([]));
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

    // 2. Native hang with a spawned grandchild: hits the bounded 2 s timeout (`PLUGIN_TIMEOUT`),
    //    kills the whole process group on Unix, and leaves neither the leader nor its grandchild
    //    running.
    let one_pane = json!([{
        "id": "hung",
        "title": "pane.title",
        "tree": [{ "type": "text", "text": { "key": "pane.text" } }],
        "state": {
            "type": "object",
            "additionalProperties": false,
            "required": ["ok"],
            "properties": { "ok": { "type": "boolean" } }
        }
    }]);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let tmp = TempDir::new().unwrap();
        fs::create_dir_all(tmp.path().join("messages")).unwrap();
        fs::create_dir_all(tmp.path().join("bin")).unwrap();
        fs::write(
            tmp.path().join("messages/en.json"),
            serde_json::to_string_pretty(&json!({
                "pane.title": "Native hung pane",
                "pane.text": "Native hung text",
            }))
            .unwrap(),
        )
        .unwrap();
        let grandchild_marker = format!(
            "fin-ui-grandchild-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let exe_path = tmp.path().join("bin/hung-native");
        let native_script = format!(
            "#!/bin/sh\n\
printf '{{\"v\":1,\"t\":\"hello\",\"seq\":1,\"pid\":%d,\"minor\":0,\"role\":\"worker\",\"family\":\"plugin\",\"plugin\":{{\"protocol\":\"1.0\"}},\"kinds\":[{{\"kind\":\"plugin.command\",\"version\":1}},{{\"kind\":\"plugin.ui\",\"version\":1}}],\"warm\":true}}\\n' \"$$\"\n\
IFS= read -r _start\n\
sh -c 'while true; do sleep 1; done' _ \"{grandchild_marker}\" &\n\
while true; do sleep 1; done\n"
        );
        fs::write(&exe_path, native_script).unwrap();
        fs::set_permissions(&exe_path, fs::Permissions::from_mode(0o755)).unwrap();
        let manifest = json!({
            "manifestVersion": 1,
            "id": "@example/ui-native-hang",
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
                    "darwin-arm64": "bin/hung-native",
                    "linux-x64": "bin/hung-native",
                    "linux-arm64": "bin/hung-native",
                    "win32-x64": "bin/hung-native.exe"
                }
            },
            "permissions": [],
            "messages": "messages",
            "locales": ["en"],
            "contributes": { "ui": { "surfaces": { "panes": one_pane } } }
        });
        fs::write(
            tmp.path().join("finisher-plugin.json"),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let opts = Options {
            profile: Profile::Ui,
            exec: Some(exe_path),
            ..Options::new(tmp.path())
        };
        let started = std::time::Instant::now();
        let r = fin_plugin_test::run(&opts).unwrap();
        let elapsed = started.elapsed();
        assert!(!r.ok);
        let timeout = r
            .findings
            .iter()
            .find(|f| f.code == "PLUGIN_TIMEOUT" && f.command.as_deref() == Some("hung"))
            .unwrap_or_else(|| panic!("expected PLUGIN_TIMEOUT, got {:?}", r.findings));
        assert_eq!(timeout.details["timeoutS"], 2);
        assert!(
            elapsed < std::time::Duration::from_secs(12),
            "hung native render took {elapsed:?}"
        );

        #[cfg(target_os = "linux")]
        {
            let parent_needle = tmp.path().to_string_lossy().into_owned();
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
                    alive
                        && cmd.is_some_and(|bytes| String::from_utf8_lossy(&bytes).contains(needle))
                })
            };
            // Allow init a moment to reap SIGKILLed descendants.
            let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while std::time::Instant::now() < wait_until
                && (proc_alive(&parent_needle) || proc_alive(&grandchild_marker))
            {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            assert!(
                !proc_alive(&parent_needle),
                "orphaned native leader found for {parent_needle}"
            );
            assert!(
                !proc_alive(&grandchild_marker),
                "orphaned grandchild process found for {grandchild_marker}"
            );
        }
    }

    // 3. A render that spams `progress` messages continuously still hits the wall-clock deadline.
    {
        let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
let done = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    setInterval(() => {
      send("progress", { done: ++done, total: 1000000, unit: "items", stage: "spam" });
    }, 5);
  }
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
        let tmp = write_runtime_plugin(one_pane.clone(), script, json!([]));
        let started = std::time::Instant::now();
        let r = run_ui(tmp.path());
        let elapsed = started.elapsed();
        assert!(!r.ok);
        let timeout = r
            .findings
            .iter()
            .find(|f| f.code == "PLUGIN_TIMEOUT" && f.command.as_deref() == Some("hung"))
            .unwrap_or_else(|| panic!("expected PLUGIN_TIMEOUT, got {:?}", r.findings));
        assert_eq!(timeout.details["timeoutS"], 2);
        assert!(
            elapsed < std::time::Duration::from_secs(12),
            "progress-spamming render outlasted timeout: {elapsed:?}"
        );
    }

    // 4. A render that asks for a large `project.snapshot` reply (>256 KiB, larger than the OS
    //    pipe buffer) and then stops reading stdin must not deadlock the host writer; it must
    //    fail with `PLUGIN_TIMEOUT` within the bound.
    {
        let mut proj = fin_plugin_test::fixtures::Snapshot::builtin().project;
        for i in 0..800 {
            proj.timelines[0].markers.push(fin_core::model::Marker {
                id: format!("m-big-{i}"),
                at: fin_core::Rational::from_int(i),
                duration: Some(fin_core::Rational::from_int(1)),
                label: "padding-".repeat(40),
                color: None,
            });
        }
        let fixture_dir = TempDir::new().unwrap();
        let fixture_path = fixture_dir.path().join("big-snapshot.json");
        let fixture_bytes = serde_json::to_vec(&proj).unwrap();
        assert!(
            fixture_bytes.len() > 256 * 1024,
            "fixture must exceed OS pipe buffer, got {} bytes",
            fixture_bytes.len()
        );
        fs::write(&fixture_path, &fixture_bytes).unwrap();

        let script = r#"
import { createInterface } from "node:readline";
let seq = 0;
const send = (t, f) => process.stdout.write(`${JSON.stringify({ v: 1, t, seq: ++seq, ...f })}\n`);
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.t === "start") {
    // Request a large snapshot page, then stop draining stdin while keeping fd 0 open.
    send("call", { id: 1, method: "project.snapshot", params: { page: 0 } });
    rl.close();
    process.stdin.pause();
    setInterval(() => {}, 60_000);
  }
});
send("hello", { pid: process.pid, minor: 0, role: "worker", family: "plugin", plugin: { protocol: "1.0" }, kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }], warm: true });
"#;
        let tmp = write_runtime_plugin(one_pane, script, json!([{ "perm": "project:read" }]));
        let opts = Options {
            profile: Profile::Ui,
            fixture: Some(fixture_path),
            node: node(),
            ..Options::new(tmp.path())
        };
        let started = std::time::Instant::now();
        let r = fin_plugin_test::run(&opts).unwrap();
        let elapsed = started.elapsed();
        assert!(!r.ok);
        let timeout = r
            .findings
            .iter()
            .find(|f| f.code == "PLUGIN_TIMEOUT" && f.command.as_deref() == Some("hung"))
            .unwrap_or_else(|| panic!("expected PLUGIN_TIMEOUT, got {:?}", r.findings));
        assert_eq!(timeout.details["timeoutS"], 2);
        assert!(
            elapsed < std::time::Duration::from_secs(12),
            "blocked-stdin render outlasted timeout: {elapsed:?}"
        );
    }
}
