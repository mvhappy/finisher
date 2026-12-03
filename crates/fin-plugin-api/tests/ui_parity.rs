//! U7, no UI-only capability (plan 8K Task 6, Decision 4; first-class spec §5.1 U7): a surface,
//! tool, menu entry, card, panel or keybinding that can reach a `writes: true` command an agent
//! cannot call is `UI_AGENT_PARITY {surface, command}`, for every source; op targets (handles,
//! inspectors, editors) never breach.

use crate::support;

use fin_plugin_api::{Invalid, SourceClass};
use serde_json::{Value, json};
use support::ui::{files, host, pack};
use support::{check_with, set};

const UI: &str = "/contributes/ui";

const KEYS: &[&str] = &[
    "cmd.paint",
    "cmd.peek",
    "cmd.apply",
    "pane.main",
    "btn.paint",
    "btn.apply",
    "status.paint",
    "tool.paint",
    "tool.paint.label",
    "panel.main",
    "handle.pos",
    "editor.look",
];

fn obj(props: &[&str]) -> Value {
    let p: serde_json::Map<String, Value> = props
        .iter()
        .map(|k| (k.to_string(), json!({ "type": "number" })))
        .collect();
    json!({ "type": "object", "additionalProperties": false, "properties": p })
}

/// A command `name`; `audience` absent when `None`.
fn command(name: &str, writes: bool, audience: Option<&[&str]>) -> Value {
    let mut c = json!({
        "name": name,
        "title": format!("cmd.{name}"),
        "writes": writes,
        "args": {
            "type": "object",
            "additionalProperties": false,
            "properties": { "rect": obj(&["x", "y", "w", "h"]), "ids": { "type": "array", "items": { "type": "string" } } }
        }
    });
    if let Some(a) = audience {
        c["audience"] = json!(a);
    }
    c
}

/// `paint` writes and is hidden from agents (`audience: [ui]`); `apply` writes for both; `peek`
/// is a ui-only read.
fn commands() -> Value {
    json!([
        command("paint", true, Some(&["ui"])),
        command("apply", true, None),
        command("peek", false, Some(&["ui"])),
    ])
}

/// The pack with `ui`, requiring `field:commands[].audience` too.
fn manifest(ui: Value) -> Value {
    let v = pack(commands(), ui);
    let mut req = v["requires"].as_array().unwrap().clone();
    req.push(json!("field:commands[].audience"));
    set(v, "/requires", Value::Array(req))
}

fn errs(v: &Value, source: SourceClass) -> Vec<Invalid> {
    let mut c = host();
    c.source = source;
    check_with(v, &files(KEYS), &c).err().unwrap_or_default()
}

/// The `UI_AGENT_PARITY` errors of `v` (from a registry), as `(surface, command, path)`.
fn parity(v: &Value) -> Vec<(String, String, String)> {
    parity_from(v, SourceClass::Registry)
}

fn parity_from(v: &Value, source: SourceClass) -> Vec<(String, String, String)> {
    errs(v, source)
        .into_iter()
        .filter(|e| e.code == "UI_AGENT_PARITY")
        .map(|e| {
            let s = |k: &str| e.details[k].as_str().unwrap_or_default().to_string();
            (s("surface"), s("command"), s("path"))
        })
        .collect()
}

fn breach(surface: &str, path: &str) -> Vec<(String, String, String)> {
    vec![(surface.into(), "paint".into(), format!("{UI}{path}"))]
}

fn button(command: &str, label: &str) -> Value {
    json!({ "type": "button", "label": label, "command": { "name": command } })
}

fn pane(tree: Value) -> Value {
    json!({ "panes": [{ "id": "main", "title": "pane.main", "tree": tree }] })
}

#[test]
fn button_reaching_agent_hidden_writer_refused() {
    let v = manifest(json!({ "surfaces": pane(json!([
        { "type": "section", "children": [button("apply", "btn.apply"), button("paint", "btn.paint")] }
    ])) }));
    assert_eq!(
        parity(&v),
        breach("main", "/surfaces/panes/0/tree/0/children/1/command/name")
    );
    // A status item's command and a `drop` reach the command too.
    let v = manifest(json!({ "surfaces": {
        "statusItems": [{ "id": "dot", "label": "status.paint", "command": { "name": "paint" } }],
        "panes": [{ "id": "main", "title": "pane.main", "tree": [
            { "type": "drop", "label": "btn.paint", "accept": ["asset"], "command": { "name": "paint" } }
        ] }]
    } }));
    let mut want = breach("dot", "/surfaces/statusItems/0/command/name");
    want.extend(breach("main", "/surfaces/panes/0/tree/0/command/name"));
    assert_eq!(parity(&v), want);
    // A list's item template and a list's empty element are part of the tree.
    let v = manifest(json!({ "surfaces": pane(json!([{
        "type": "list", "items": { "context": "selection.ids" },
        "item": button("apply", "btn.apply"),
        "empty": button("paint", "btn.paint")
    }])) }));
    assert_eq!(
        parity(&v),
        breach("main", "/surfaces/panes/0/tree/0/empty/command/name")
    );
    // An agent-callable writer and a ui-only read are not breaches.
    let v = manifest(json!({ "surfaces": pane(json!([
        button("apply", "btn.apply"), button("peek", "btn.paint")
    ])) }));
    assert!(parity(&v).is_empty());
    // Only the unreached writer is refused, as a command (8K Decision 5).
    assert!(
        errs(&v, SourceClass::Registry)
            .iter()
            .all(|e| e.reason() == Some("uiOnlyCommand")),
        "{:?}",
        errs(&v, SourceClass::Registry)
    );
}

#[test]
fn tool_commit_parity() {
    let tool = |cmd: &str| {
        json!({ "tools": [{
            "id": "paint", "title": "tool.paint", "icon": "crop", "on": "preview", "gesture": "rect",
            "space": "canvas", "commit": { "command": cmd }, "cursor": "crosshair", "label": "tool.paint.label"
        }] })
    };
    assert_eq!(
        parity(&manifest(tool("paint"))),
        breach("paint", "/tools/0/commit/command")
    );
    assert!(parity(&manifest(tool("apply"))).is_empty());
}

fn panel(commands: &[&str]) -> Value {
    json!({ "panels": [{
        "id": "board", "title": "panel.main", "entry": "ui/panel.html", "zones": ["right"],
        "uses": ["command.run"], "commands": commands
    }] })
}

#[test]
fn panel_commands_parity() {
    let v = manifest(panel(&["apply", "paint"]));
    assert_eq!(parity(&v), breach("board", "/panels/0/commands/1"));
    assert!(parity(&manifest(panel(&["apply"]))).is_empty());
}

#[test]
fn card_buttons_parity() {
    let card = |cmd: &str| {
        json!({ "surfaces": { "cards": [{
            "for": "apply",
            "state": { "type": "object", "additionalProperties": false, "properties": { "id": { "type": "string" } } },
            "tree": [button(cmd, "btn.apply")]
        }] } })
    };
    assert_eq!(
        parity(&manifest(card("paint"))),
        breach("surfaces/cards/0", "/surfaces/cards/0/tree/0/command/name")
    );
    assert!(parity(&manifest(card("apply"))).is_empty());
}

#[test]
fn keybinding_parity() {
    let v = manifest(json!({ "keybindings": [
        { "chord": "mod+shift+k", "command": "apply" },
        { "chord": "mod+shift+j", "command": "paint" }
    ] }));
    assert_eq!(
        parity(&v),
        breach("keybindings/1", "/keybindings/1/command")
    );
    // Qualified with the plugin's own id, a menu entry and a keymap's binding reach it as well.
    let v = manifest(json!({
        "menus": [{ "command": "plugin:@acme/glue/paint", "where": "palette" }],
        "keymaps": [{ "name": "mine", "title": "cmd.apply", "bindings": [
            { "chord": "mod+shift+l", "command": "paint" }
        ] }]
    }));
    let mut want = breach("menus/0", "/menus/0/command");
    want.extend(breach(
        "keymaps/0/bindings/0",
        "/keymaps/0/bindings/0/command",
    ));
    assert_eq!(parity(&v), want);
}

#[test]
fn op_targets_never_breach() {
    // Handles, inspectors and editors write through ordinary ops the agent can also make: no
    // reach edge, whatever commands the plugin has.
    let v = manifest(json!({
        "handles": [{ "id": "pos", "on": "preview", "for": "item:clip", "shape": "point", "space": "canvas",
            "binds": { "at": "transform.position" }, "label": "handle.pos" }],
        "inspectors": [{ "id": "move", "for": "item:clip", "entries": [{ "param": "transform.position" }] }],
        "surfaces": pane(json!([button("peek", "btn.paint")])),
        "editors": [{ "id": "look-editor", "title": "editor.look", "for": "item:clip", "surface": "main", "zones": ["right"] }]
    }));
    let e = errs(&v, SourceClass::Registry);
    assert!(e.iter().all(|e| e.code != "UI_AGENT_PARITY"), "{e:#?}");
    // The writer that no surface reaches is refused as a command (8K Decision 5), not as U7.
    assert!(
        e.iter().all(|e| e.reason() == Some("uiOnlyCommand")),
        "{e:#?}"
    );
}

#[test]
fn parity_same_for_every_source() {
    let v = manifest(json!({ "surfaces": pane(json!([button("paint", "btn.paint")])) }));
    for source in [
        SourceClass::Bundled,
        SourceClass::Registry,
        SourceClass::Dev,
        SourceClass::Local,
    ] {
        assert_eq!(
            parity_from(&v, source),
            breach("main", "/surfaces/panes/0/tree/0/command/name"),
            "{source:?}"
        );
    }
}
