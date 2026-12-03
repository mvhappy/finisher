//! The accessibility lint (plan 8K Task 6; first-class spec §5.16): an icon-only `button`, a
//! tool, a handle or a rail item without a `label` key is `UI_LABEL_MISSING {surface}`; an
//! overlay mapping without a `label` projection is a warning (`overlayUnlabelled {surface}`).

use crate::support;

use fin_plugin_api::validate::ui::labels::warnings;
use serde_json::{Value, json};
use support::remove;
use support::ui::{only, pack, run};

const UI: &str = "/contributes/ui";

const KEYS: &[&str] = &[
    "cmd.apply",
    "pane.main",
    "btn.apply",
    "tool.paint",
    "tool.paint.label",
    "handle.pos",
    "rail.main",
    "overlay.scenes",
];

fn commands() -> Value {
    json!([{
        "name": "apply", "title": "cmd.apply", "writes": true,
        "args": { "type": "object", "additionalProperties": false, "properties": {
            "rect": { "type": "object", "additionalProperties": false, "properties": {
                "x": { "type": "number" }, "y": { "type": "number" }, "w": { "type": "number" }, "h": { "type": "number" }
            } }
        } }
    }])
}

fn ui() -> Value {
    json!({
        "surfaces": {
            "panes": [{ "id": "main", "title": "pane.main", "tree": [{ "type": "section", "children": [
                { "type": "button", "label": "btn.apply", "icon": "crop", "command": { "name": "apply" } }
            ] }] }],
            "cards": [{
                "for": "apply",
                "state": { "type": "object", "additionalProperties": false, "properties": {} },
                "tree": [{ "type": "button", "label": "btn.apply", "icon": "crop", "command": { "name": "apply" } }]
            }]
        },
        "tools": [{
            "id": "paint", "title": "tool.paint", "icon": "crop", "on": "preview", "gesture": "rect",
            "space": "canvas", "commit": { "command": "apply" }, "cursor": "crosshair", "label": "tool.paint.label"
        }],
        "handles": [{ "id": "pos", "on": "preview", "for": "item:clip", "shape": "point", "space": "canvas",
            "binds": { "at": "transform.position" }, "label": "handle.pos" }],
        "railItems": [{ "id": "main-rail", "label": "rail.main", "icon": "sparkles", "opens": { "pane": "main" } }],
        "overlays": {
            "timeline": [{ "id": "cuts", "artifact": "transcript", "marks": "words", "as": "marker", "space": "time", "label": "overlay.scenes" }],
            "clip": [{ "id": "strip", "for": "item:clip", "artifact": "transcript", "marks": "words", "as": "strip", "space": "itemTime", "label": "overlay.scenes" }]
        }
    })
}

fn manifest(ui: Value) -> Value {
    pack(commands(), ui)
}

fn missing(pointer: &str, surface: &str) {
    let v = remove(manifest(ui()), &format!("{UI}{pointer}/label"));
    let e = only(&v, KEYS);
    assert_eq!(e.code, "UI_LABEL_MISSING", "{e:?}");
    assert_eq!(e.details["surface"], json!(surface), "{e:?}");
    assert_eq!(e.path(), Some(format!("{UI}{pointer}").as_str()), "{e:?}");
}

#[test]
fn labelled_ui_passes() {
    let m = run(&manifest(ui()), KEYS).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(warnings(&m).is_empty());
}

#[test]
fn icon_only_button_without_label_refused() {
    missing("/surfaces/panes/0/tree/0/children/0", "main");
    missing("/surfaces/cards/0/tree/0", "surfaces/cards/0");
}

#[test]
fn tool_handle_rail_without_label_refused() {
    missing("/tools/0", "paint");
    missing("/handles/0", "pos");
    missing("/railItems/0", "main-rail");
    // Every miss is reported at once.
    let mut v = remove(manifest(ui()), &format!("{UI}/tools/0/label"));
    v = remove(v, &format!("{UI}/railItems/0/label"));
    let errs = run(&v, KEYS).unwrap_err();
    let got: Vec<(&str, &str)> = errs
        .iter()
        .map(|e| (e.code.as_str(), e.details["surface"].as_str().unwrap()))
        .collect();
    assert_eq!(
        got,
        [
            ("UI_LABEL_MISSING", "paint"),
            ("UI_LABEL_MISSING", "main-rail")
        ]
    );
}

#[test]
fn overlay_without_label_projection_warns() {
    let v = remove(manifest(ui()), &format!("{UI}/overlays/timeline/0/label"));
    let v = remove(v, &format!("{UI}/overlays/clip/0/label"));
    let m = run(&v, KEYS).unwrap_or_else(|e| panic!("{e:#?}"));
    let w: Vec<(String, Value)> = warnings(&m)
        .into_iter()
        .map(|w| (w.code.to_string(), w.details))
        .collect();
    assert_eq!(
        w,
        vec![
            (
                "overlayUnlabelled".to_string(),
                json!({ "surface": "cuts", "path": format!("{UI}/overlays/timeline/0") })
            ),
            (
                "overlayUnlabelled".to_string(),
                json!({ "surface": "strip", "path": format!("{UI}/overlays/clip/0") })
            ),
        ]
    );
}
