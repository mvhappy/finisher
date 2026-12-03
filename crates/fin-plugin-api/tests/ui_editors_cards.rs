//! `ui.editors`, `ui.surfaces.cards` and the `ui.panels` schema (plan 8K Task 6; first-class spec
//! §5.8, §5.9, §5.14, §5.15, §5.17). Panels are typed and checked here, still unconsumed.

use crate::support;

use fin_plugin_api::manifest::ui::panels::{BRIDGE_METHODS, RESERVED_BRIDGE_METHODS};
use serde_json::{Value, json};
use support::ui::{files, host, pack, refused};
use support::{check_with, set};

const UI: &str = "/contributes/ui";

const KEYS: &[&str] = &[
    "cmd.apply",
    "cmd.find",
    "pane.main",
    "panel.board",
    "editor.look",
    "btn.apply",
];

fn commands() -> Value {
    let args = json!({ "type": "object", "additionalProperties": false, "properties": {
        "ids": { "type": "array", "items": { "type": "string" } }
    } });
    json!([
        { "name": "apply", "title": "cmd.apply", "writes": true, "args": args },
        { "name": "find", "title": "cmd.find", "args": args },
    ])
}

fn panel() -> Value {
    json!({
        "id": "board", "title": "panel.board", "entry": "ui/panel.html", "zones": ["right", "floating"],
        "minSize": { "width": 20, "height": 10 }, "uses": ["command.run", "doc.get", "doc.edit", "context.get"],
        "commands": ["apply", "find"], "keepAlive": false, "revealable": true
    })
}

fn ui() -> Value {
    json!({
        "surfaces": {
            "panes": [{ "id": "main", "title": "pane.main", "tree": [] }],
            "cards": [{
                "for": "find",
                "state": { "type": "object", "additionalProperties": false, "properties": {
                    "hits": { "type": "array", "items": { "type": "string" } }
                } },
                "tree": [
                    { "type": "list", "items": { "state": "/hits" }, "item": { "type": "text", "text": { "content": { "item": "" } } } },
                    { "type": "button", "label": "btn.apply", "command": { "name": "apply" } }
                ]
            }]
        },
        "panels": [panel()],
        "editors": [
            { "id": "clip-editor", "title": "editor.look", "for": "item:clip", "surface": "board", "zones": ["right"] },
            { "id": "words", "title": "editor.look", "for": "artifact:transcript", "surface": "main", "zones": ["bottom"] }
        ]
    })
}

/// The pack with `ui`, requiring `field:ui.surfaces[].revealable` too (the panel sets it).
fn manifest(ui: Value) -> Value {
    let v = pack(commands(), ui);
    let mut req = v["requires"].as_array().unwrap().clone();
    req.push(json!("field:ui.surfaces[].revealable"));
    set(v, "/requires", Value::Array(req))
}

fn with(pointer: &str, value: Value) -> Value {
    manifest(set(ui(), pointer, value))
}

/// The package with the panel's entry file.
fn ok(v: &Value) -> Result<fin_plugin_api::Manifest, Vec<fin_plugin_api::Invalid>> {
    let f = files(KEYS).with("ui/panel.html", b"<!doctype html>");
    check_with(v, &f, &host())
}

fn one(v: &Value) -> fin_plugin_api::Invalid {
    let errs = ok(v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:#?}");
    errs.into_iter().next().unwrap()
}

fn at(v: &Value, path: &str, reason: &str) -> fin_plugin_api::Invalid {
    let e = one(v);
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{e:?}");
    assert_eq!(
        (e.path(), e.reason()),
        (Some(format!("{UI}{path}").as_str()), Some(reason)),
        "{e:?}"
    );
    e
}

#[test]
fn the_typed_shapes_parse() {
    let m = ok(&manifest(ui())).unwrap_or_else(|e| panic!("{e:#?}"));
    let ui = m.contributes.ui.unwrap();
    let p = &ui.panels.as_ref().unwrap()[0];
    assert_eq!(p.id, "board");
    assert_eq!(p.commands, ["apply", "find"]);
    assert!(p.is_revealable());
    let e = &ui.editors.as_ref().unwrap()[1];
    assert_eq!(
        (e.target.as_str(), e.surface.as_str()),
        ("artifact:transcript", "main")
    );
    let c = &ui.surfaces.as_ref().unwrap().cards.as_ref().unwrap()[0];
    assert_eq!(c.command, "find");
    // A round trip keeps the panel as written: absent lists stay absent.
    let v = with(
        "/panels/0",
        json!({ "id": "board", "title": "panel.board", "entry": "ui/panel.html", "zones": ["right"] }),
    );
    let v = set(v, "/contributes/ui/editors", json!([]));
    let m = ok(&v).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        serde_json::to_value(&m).unwrap()["contributes"]["ui"]["panels"],
        v["contributes"]["ui"]["panels"]
    );
    // The bridge's closed method table (fc §5.9) holds no reserved method.
    assert!(BRIDGE_METHODS.contains(&"doc.edit"));
    assert!(RESERVED_BRIDGE_METHODS.contains(&"clipboard.writeText"));
    assert!(!BRIDGE_METHODS.contains(&"clipboard.writeText"));
    // A member is a value: unknown fields are schema errors.
    let v = with("/panels/0/html", json!("<b>"));
    assert_eq!(one(&v).reason(), Some("schema"));
}

#[test]
fn editor_for_slot_item_or_artifact() {
    for target in [
        "item:clip",
        "artifact:transcript",
        "artifact:@acme/vision:faces",
    ] {
        ok(&with("/editors/1/for", json!(target))).unwrap_or_else(|e| panic!("{target}: {e:#?}"));
    }
    for target in [
        "item:nonsense",
        "effect:blur",
        "clip",
        "artifact:",
        "slot:look",
        "",
    ] {
        let e = at(
            &with("/editors/1/for", json!(target)),
            "/editors/1/for",
            "editorTarget",
        );
        assert_eq!(e.details["target"], json!(target));
    }
    // A slot editor edits the plugin's own slot, declared in its `slots` (8H).
    at(
        &with("/editors/1/for", json!("slot:@acme/glue:look")),
        "/editors/1/for",
        "slotUndeclared",
    );
    at(
        &with("/editors/1/for", json!("slot:@acme/other:look")),
        "/editors/1/for",
        "foreignSlot",
    );
    // The surface is one of the plugin's panes or panels, in dock zones.
    let e = at(
        &with("/editors/1/surface", json!("nope")),
        "/editors/1/surface",
        "surfaceUnknown",
    );
    assert_eq!(e.details["surface"], json!("nope"));
    at(
        &with("/editors/0/zones", json!([])),
        "/editors/0/zones",
        "zonesEmpty",
    );
    at(
        &with("/editors/0/zones", json!(["right", "right"])),
        "/editors/0/zones/1",
        "duplicateZone",
    );
    // Editors are surfaces: one id among all of them.
    let e = at(
        &with("/editors/1/id", json!("main")),
        "/editors/1/id",
        "duplicateSurface",
    );
    assert_eq!(e.details["id"], json!("main"));
}

#[test]
fn editor_asset_for_reserved() {
    let e = at(
        &with("/editors/1/for", json!("asset:storyboard")),
        "/editors/1/for",
        "reserved",
    );
    assert_eq!(e.details["name"], json!("asset"));
}

#[test]
fn artifact_editor_has_no_write_path() {
    // An artifact's summary is read only: its panel may not list `doc.edit`.
    let v = with("/editors/1/surface", json!("board"));
    at(&v, "/editors/1/surface", "editorWrite");
    // Read-only bridge methods are fine.
    let v = manifest(set(
        set(ui(), "/editors/1/surface", json!("board")),
        "/panels/0/uses",
        json!(["command.run", "doc.get", "doc.subscribe"]),
    ));
    ok(&v).unwrap_or_else(|e| panic!("{e:#?}"));
    // A panel's `doc.*` methods need an editor bound to it.
    let v = manifest(set(
        set(ui(), "/editors", json!([])),
        "/panels/0/uses",
        json!(["command.run", "doc.get", "context.get"]),
    ));
    let e = at(&v, "/panels/0/uses/1", "panelDoc");
    assert_eq!(e.details["method"], json!("doc.get"));
}

#[test]
fn card_for_names_own_command_and_result_type() {
    for name in ["nope", "plugin:@acme/other/find"] {
        let e = at(
            &with("/surfaces/cards/0/for", json!(name)),
            "/surfaces/cards/0/for",
            "commandUnknown",
        );
        assert_eq!(e.details["command"], json!(name));
    }
    // The result's type is the card's `state` schema, in the argument subset.
    let v = with(
        "/surfaces/cards/0/state",
        json!({ "type": "object", "patternProperties": {} }),
    );
    let e = at(&v, "/surfaces/cards/0/state", "stateSchema");
    assert!(e.details.contains_key("problem"));
    let mut card = ui()["surfaces"]["cards"][0].clone();
    card.as_object_mut().unwrap().remove("state");
    assert_eq!(
        one(&with("/surfaces/cards/0", card)).reason(),
        Some("schema")
    );
    // One card per command.
    let card = ui()["surfaces"]["cards"][0].clone();
    let v = with("/surfaces/cards", json!([card.clone(), card]));
    let e = at(&v, "/surfaces/cards/1/for", "duplicateSurface");
    assert_eq!(e.details["id"], json!("find"));
    // Its tree is checked as a pane's (an unknown command in a button).
    let v = with("/surfaces/cards/0/tree/1/command/name", json!("nope"));
    at(
        &v,
        "/surfaces/cards/0/tree/1/command/name",
        "commandUnknown",
    );
}

#[test]
fn panel_entry_in_package_and_uses_closed() {
    // The entry is an `.html` file of the package, by a relative path.
    let e = refused(
        &manifest(ui()),
        KEYS,
        &format!("{UI}/panels/0/entry"),
        "panelEntry",
    );
    assert_eq!(e.details["entry"], json!("ui/panel.html"));
    for entry in [
        "/ui/panel.html",
        "../panel.html",
        "ui/panel.js",
        "https://x.test/p.html",
        "ui//p.html",
    ] {
        at(
            &with("/panels/0/entry", json!(entry)),
            "/panels/0/entry",
            "panelEntry",
        );
    }
    // `uses` is the bridge's closed table; `clipboard.writeText` is reserved (fc §5.17).
    let e = at(
        &with("/panels/0/uses/3", json!("net.fetch")),
        "/panels/0/uses/3",
        "panelMethod",
    );
    assert_eq!(e.details["method"], json!("net.fetch"));
    let e = at(
        &with("/panels/0/uses/3", json!("clipboard.writeText")),
        "/panels/0/uses/3",
        "reserved",
    );
    assert_eq!(e.details["name"], json!("clipboard.writeText"));
    at(
        &with("/panels/0/uses/3", json!("doc.get")),
        "/panels/0/uses/3",
        "panelMethod",
    );
    // `commands` are the plugin's own, and need `command.run`.
    let e = at(
        &with("/panels/0/commands/1", json!("nope")),
        "/panels/0/commands/1",
        "commandUnknown",
    );
    assert_eq!(e.details["command"], json!("nope"));
    let e = at(
        &with("/panels/0/commands/1", json!("apply")),
        "/panels/0/commands/1",
        "panelCommands",
    );
    assert_eq!(e.details["command"], json!("apply"));
    at(
        &with("/panels/0/uses", json!(["doc.get", "doc.edit"])),
        "/panels/0/commands",
        "panelCommands",
    );
    // Panels are surfaces too.
    // (Renamed with the editor shown in it, which names it.)
    let rename = |id: &str| {
        manifest(set(
            set(ui(), "/panels/0/id", json!(id)),
            "/editors/0/surface",
            json!(id),
        ))
    };
    // A panel and an editor share one id space, panels read first.
    let e = at(&rename("words"), "/editors/1/id", "duplicateSurface");
    assert_eq!(e.details["id"], json!("words"));
    at(&rename("Board"), "/panels/0/id", "surfaceId");
    // Sizes are density units, as a pane's.
    at(
        &with("/panels/0/minSize", json!({ "width": 0, "height": 10 })),
        "/panels/0/minSize",
        "densitySize",
    );
}

#[test]
fn panel_placement_never_preview_layer() {
    for zone in ["preview", "canvas", "overlay", "timeline"] {
        let e = at(
            &with("/panels/0/zones/1", json!(zone)),
            "/panels/0/zones/1",
            "panelPlacement",
        );
        assert_eq!(e.details["zone"], json!(zone));
    }
    at(
        &with("/panels/0/zones", json!([])),
        "/panels/0/zones",
        "zonesEmpty",
    );
    at(
        &with("/panels/0/zones/1", json!("right")),
        "/panels/0/zones/1",
        "duplicateZone",
    );
    // A layer over the preview is no key at all.
    assert_eq!(
        one(&with("/panels/0/layer", json!("preview"))).reason(),
        Some("schema")
    );
}

#[test]
fn panels_typed_but_unconsumed() {
    // A host that does not consume the kind still refuses it (fc §3.1): served by Task 17.
    let v = manifest(json!({ "panels": [panel()] }));
    let f = files(KEYS).with("ui/panel.html", b"<!doctype html>");
    let errs =
        check_with(&v, &f, &support::ctx(fin_plugin_api::SourceClass::Registry)).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED"
                && e.details["kind"] == json!("ui.panels")),
        "{errs:#?}"
    );
}

#[test]
fn panel_entry_never_under_the_host_reserved_prefix() {
    // `/_finisher/` on a panel origin is the host's (plan 8K Task 16): an entry there, in any
    // case, is refused even when the file exists, since it would never be served.
    for entry in ["_finisher/panel.html", "_FINISHER/panel.html"] {
        let f = files(KEYS)
            .with("ui/panel.html", b"<!doctype html>")
            .with(entry, b"<!doctype html>");
        let errs = check_with(&with("/panels/0/entry", json!(entry)), &f, &host()).unwrap_err();
        assert_eq!(errs.len(), 1, "{errs:#?}");
        assert_eq!(errs[0].reason(), Some("panelEntry"), "{errs:#?}");
    }
}
