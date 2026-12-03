//! Coordinate spaces, gestures and options, `ui.handles` and `ui.tools` (plan 8K Task 3;
//! first-class spec §5.12, §5.17).

use crate::support;

use fin_plugin_api::manifest::ui::handles::{HANDLE_SHAPES, HandleShape};
use fin_plugin_api::manifest::ui::spaces::{
    GESTURE_OPTIONS, GESTURES, Gesture, GestureOption, On, SPACES, Space,
};
use fin_plugin_api::manifest::ui::tools::{Tool, unsupported};
use fin_plugin_api::manifest::ui::{Handle, tables};
use serde_json::{Value, json};
use support::set;
use support::ui::{enum_values, only, pack, refused, run};

const KEYS: &[&str] = &[
    "cmd.crop",
    "cmd.mark",
    "cmd.tag",
    "cmd.trace",
    "cmd.spot",
    "handle.pos",
    "handle.crop",
    "handle.spin",
    "handle.blur",
    "handle.grade",
    "handle.fade",
    "tool.crop",
    "tool.crop.label",
    "tool.mark",
    "tool.mark.label",
    "tool.tag",
    "tool.tag.label",
    "tool.trace",
    "tool.trace.label",
    "tool.spot",
    "tool.spot.label",
];

fn num() -> Value {
    json!({ "type": "number" })
}

fn obj(props: &[&str]) -> Value {
    let p: serde_json::Map<String, Value> = props.iter().map(|k| (k.to_string(), num())).collect();
    json!({ "type": "object", "additionalProperties": false, "properties": p })
}

/// A command `name` taking `args` (name → schema).
fn command(name: &str, writes: bool, args: Value) -> Value {
    json!({
        "name": name,
        "title": format!("cmd.{name}"),
        "writes": writes,
        "args": { "type": "object", "additionalProperties": false, "properties": args }
    })
}

fn commands() -> Value {
    json!([
        command(
            "crop",
            true,
            json!({ "rect": obj(&["x", "y", "w", "h"]), "ids": { "type": "array", "items": { "type": "string" } } })
        ),
        command("mark", true, json!({ "range": obj(&["start", "end"]) })),
        command("tag", true, json!({ "pick": { "type": "string" } })),
        command(
            "trace",
            true,
            json!({ "path": { "type": "array", "items": obj(&["x", "y"]) } })
        ),
        command("spot", false, json!({ "point": obj(&["x", "y"]) })),
    ])
}

fn handles() -> Value {
    json!([
        { "id": "pos", "on": "preview", "for": "item:clip", "shape": "point", "space": "canvas", "binds": { "at": "transform.position" }, "label": "handle.pos" },
        { "id": "crop", "on": "preview", "for": "item:clip", "shape": "box", "space": "item",
          "binds": { "x": "crop.left", "y": "crop.top", "w": "crop.right", "h": "crop.bottom" }, "label": "handle.crop" },
        { "id": "spin", "on": "preview", "for": "item:clip", "shape": "angle", "space": "canvas", "binds": { "angle": "transform.rotation" }, "label": "handle.spin",
          "when": { "eq": [{ "path": "selection.count" }, 1] } },
        { "id": "blur", "on": "preview", "for": "effect:blur", "shape": "point", "space": "source", "binds": { "x": "radius", "y": "radius" }, "label": "handle.blur" },
        { "id": "grade", "on": "preview", "for": "effect:@acme/glue:grade", "shape": "point", "space": "source", "binds": { "x": "centerX", "y": "centerY" }, "label": "handle.grade" },
        { "id": "fade", "on": "timeline", "for": "item:clip", "shape": "range", "space": "itemTime", "binds": { "start": "audio.fadeIn", "end": "audio.fadeOut" }, "label": "handle.fade" }
    ])
}

fn tools() -> Value {
    json!([
        { "id": "crop-tool", "title": "tool.crop", "icon": "crop", "on": "preview", "gesture": "rect", "space": "canvas",
          "draft": { "shape": "box" }, "commit": { "command": "crop", "args": { "ids": { "context": "selection.ids" } } },
          "options": ["constrain", "fine"], "cursor": "crosshair", "label": "tool.crop.label", "keybinding": "c" },
        { "id": "mark-tool", "title": "tool.mark", "icon": "flag", "on": "timeline", "gesture": "range", "space": "time",
          "draft": { "handles": ["fade"] }, "commit": { "command": "mark" }, "cursor": "text", "label": "tool.mark.label" },
        { "id": "tag-tool", "title": "tool.tag", "icon": "tag", "on": "timeline", "gesture": "pick", "pick": "track", "space": "track",
          "commit": { "command": "tag" }, "cursor": "pointer", "label": "tool.tag.label" },
        { "id": "trace-tool", "title": "tool.trace", "icon": "pen", "on": "preview", "gesture": "drag", "space": "source",
          "draft": { "shape": "polyline" }, "commit": { "command": "trace" }, "cursor": "crosshair", "label": "tool.trace.label" },
        { "id": "spot-tool", "title": "tool.spot", "icon": "dot", "on": "preview", "gesture": "point", "space": "item",
          "commit": { "command": "spot" }, "cursor": "crosshair", "label": "tool.spot.label",
          "when": { "path": "artifact.transcript.present" } }
    ])
}

fn ui() -> Value {
    json!({ "handles": handles(), "tools": tools() })
}

/// The pack with `pointer` (into `contributes.ui`) set to `value`.
fn with(pointer: &str, value: Value) -> Value {
    pack(commands(), set(ui(), pointer, value))
}

const UI: &str = "/contributes/ui";

#[test]
fn handles_and_tools_validate() {
    let m = run(&pack(commands(), ui()), KEYS).unwrap();
    let ui = m.contributes.ui.unwrap();
    let h: Vec<Handle> = ui.handles.unwrap();
    assert_eq!(h.len(), 6);
    assert_eq!(h[1].shape, HandleShape::Box);
    let t: Vec<Tool> = ui.tools.unwrap();
    assert_eq!(t[0].gesture, Gesture::Rect);
    assert_eq!(
        t[0].options.as_deref(),
        Some(&[GestureOption::Constrain, GestureOption::Fine][..])
    );
    // It round-trips.
    assert_eq!(serde_json::to_value(&t).unwrap(), tools());
    assert_eq!(serde_json::to_value(&h).unwrap(), handles());
}

#[test]
fn spaces_table_closed() {
    assert_eq!(
        SPACES,
        ["canvas", "item", "source", "time", "itemTime", "track"]
    );
    assert_eq!(enum_values(schemars::schema_for!(Space).to_value()), SPACES);
    assert!(
        Space::ALL
            .iter()
            .all(|s| Space::parse(s.as_str()) == Some(*s))
    );
    let on: Vec<On> = Space::ALL.iter().map(|s| s.on()).collect();
    assert_eq!(
        on,
        [
            On::Preview,
            On::Preview,
            On::Preview,
            On::Timeline,
            On::Timeline,
            On::Timeline
        ]
    );
    // The export carries the table, each space with where it is drawn.
    let t = serde_json::to_value(tables::export()).unwrap();
    assert_eq!(
        t["spaces"][4],
        json!({ "name": "itemTime", "on": "timeline" })
    );
    // An unknown space, in a handle or a tool, is `UI_SPACE_UNKNOWN {space}` at its pointer.
    for (pointer, at) in [
        ("/handles/0/space", "/handles/0/space"),
        ("/tools/0/space", "/tools/0/space"),
    ] {
        for space in ["frame", "Canvas", "pixels", ""] {
            let e = only(&with(pointer, json!(space)), KEYS);
            assert_eq!(e.code, "UI_SPACE_UNKNOWN", "{e:?}");
            assert_eq!(e.details["space"], json!(space));
            assert_eq!(e.path(), Some(format!("{UI}{at}").as_str()));
        }
    }
    // A known space drawn where the handle or tool is not.
    refused(
        &with("/handles/0/space", json!("time")),
        KEYS,
        &format!("{UI}/handles/0/space"),
        "spaceTarget",
    );
    refused(
        &with("/tools/1/space", json!("canvas")),
        KEYS,
        &format!("{UI}/tools/1/space"),
        "spaceTarget",
    );
}

#[test]
fn gesture_and_options_closed() {
    assert_eq!(GESTURES, ["point", "drag", "rect", "path", "range", "pick"]);
    assert_eq!(GESTURE_OPTIONS, ["constrain", "alternate", "fine"]);
    assert_eq!(
        enum_values(schemars::schema_for!(Gesture).to_value()),
        GESTURES
    );
    assert_eq!(
        enum_values(schemars::schema_for!(GestureOption).to_value()),
        GESTURE_OPTIONS
    );
    assert_eq!(HANDLE_SHAPES, ["point", "box", "path", "angle", "range"]);
    assert_eq!(
        enum_values(schemars::schema_for!(HandleShape).to_value()),
        HANDLE_SHAPES
    );
    // No key or button name parses, as an option or a gesture.
    for opt in [
        "shift",
        "alt",
        "ctrl",
        "meta",
        "Shift",
        "leftButton",
        "right",
        "space",
    ] {
        let errs = run(&with("/tools/0/options", json!([opt])), KEYS).unwrap_err();
        assert_eq!(errs.len(), 1, "{opt}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("schema"), "{opt}");
    }
    for g in ["click", "doubleClick", "shift+drag", "scroll", "lasso"] {
        let errs = run(&with("/tools/0/gesture", json!(g)), KEYS).unwrap_err();
        assert_eq!(errs[0].reason(), Some("schema"), "{g}");
    }
    // An option listed twice.
    refused(
        &with("/tools/0/options", json!(["fine", "fine"])),
        KEYS,
        &format!("{UI}/tools/0/options/1"),
        "toolOptions",
    );
    // Where each gesture is drawn, and the argument its geometry binds.
    let g = |gesture: Gesture, on| gesture.geometry(on);
    assert_eq!(g(Gesture::Rect, On::Preview), Some("rect"));
    assert_eq!(g(Gesture::Drag, On::Preview), Some("path"));
    assert_eq!(g(Gesture::Drag, On::Timeline), Some("range"));
    assert_eq!(g(Gesture::Rect, On::Timeline), None);
    assert_eq!(g(Gesture::Range, On::Preview), None);
    let v = set(
        with("/tools/0/on", json!("timeline")),
        "/contributes/ui/tools/0/space",
        json!("time"),
    );
    let v = support::remove(v, "/contributes/ui/tools/0/draft");
    refused(&v, KEYS, &format!("{UI}/tools/0/gesture"), "gestureTarget");
}

#[test]
fn a_client_skips_tools_whose_gesture_it_lacks() {
    let tools: Vec<Tool> = serde_json::from_value(tools()).unwrap();
    assert_eq!(
        unsupported(&tools, &[Gesture::Point, Gesture::Rect, Gesture::Pick]),
        [("mark-tool", Gesture::Range), ("trace-tool", Gesture::Drag)]
    );
    assert!(unsupported(&tools, &Gesture::ALL).is_empty());
}

#[test]
fn handle_shape_matches_bind_parts() {
    // A box needs x y w h; an angle one part; a point `at` or `x` and `y`.
    for (i, binds) in [
        (1, json!({ "x": "crop.left", "y": "crop.top" })),
        (
            1,
            json!({ "x": "crop.left", "y": "crop.top", "w": "crop.right", "h": "crop.bottom", "d": "opacity" }),
        ),
        (2, json!({ "angle": "transform.rotation", "x": "opacity" })),
        (2, json!({})),
        (0, json!({ "at": "transform.position", "x": "opacity" })),
        (5, json!({ "start": "audio.fadeIn" })),
    ] {
        let e = refused(
            &with(&format!("/handles/{i}/binds"), binds.clone()),
            KEYS,
            &format!("{UI}/handles/{i}/binds"),
            "handleParts",
        );
        assert!(e.details.contains_key("shape"), "{binds}: {e:?}");
    }
    // A shape drawn where the handle is not: a range on the preview, a box on the timeline.
    refused(
        // (Without tool 1's draft, which names this handle: it would be drawn on its other side.)
        &support::remove(
            set(
                with("/handles/5/on", json!("preview")),
                "/contributes/ui/handles/5/space",
                json!("canvas"),
            ),
            "/contributes/ui/tools/1/draft",
        ),
        KEYS,
        &format!("{UI}/handles/5/shape"),
        "shapeTarget",
    );
    let v = set(
        with("/handles/1/on", json!("timeline")),
        "/contributes/ui/handles/1/space",
        json!("itemTime"),
    );
    refused(&v, KEYS, &format!("{UI}/handles/1/shape"), "shapeTarget");
}

#[test]
fn handle_binds_kernel_param_path() {
    // The pack validates: kernel item and effect params, each of the part's type (a position
    // for `at`, numbers for x y w h and an angle, times for a range).
    run(&pack(commands(), ui()), KEYS).unwrap();
    // A part bound to a param of another type.
    for (i, part, param) in [
        (0, "at", "opacity"),
        (2, "angle", "transform.position"),
        (1, "x", "blend"),
        (5, "start", "opacity"),
    ] {
        let e = refused(
            &with(&format!("/handles/{i}/binds/{part}"), json!(param)),
            KEYS,
            &format!("{UI}/handles/{i}/binds/{part}"),
            "bindType",
        );
        assert_eq!(e.details["param"], json!(param), "{e:?}");
    }
    // A handle's target is an item kind, an effect kind or a slot: not an asset or a bad kind.
    for target in ["asset", "item:nope", "effect:nope", "clip", "slot:nope"] {
        refused(
            &with("/handles/0/for", json!(target)),
            KEYS,
            &format!("{UI}/handles/0/for"),
            "handleTarget",
        );
    }
}

#[test]
fn handle_binds_unknown_param_refused() {
    for (i, part, param) in [
        (0, "at", "transform.nope"),
        (3, "x", "nope"),
        (3, "x", "blur.radius"),
        (0, "at", "radius"),
    ] {
        refused(
            &with(&format!("/handles/{i}/binds/{part}"), json!(param)),
            KEYS,
            &format!("{UI}/handles/{i}/binds/{part}"),
            "paramUnknown",
        );
    }
    // A pack effect's param is checked by name until its ParamSpecs exist (8H, Task 15).
    refused(
        &with("/handles/4/binds/x", json!("Center X")),
        KEYS,
        &format!("{UI}/handles/4/binds/x"),
        "paramUnknown",
    );
}

#[test]
fn slot_binding_requires_slots_kind() {
    let slot = json!("@acme/glue:look/center/x");
    // The plugin's own slot, without its `slots`.
    let v = with("/handles/3/binds/x", slot.clone());
    let e = refused(
        &v,
        KEYS,
        &format!("{UI}/handles/3/binds/x"),
        "slotUndeclared",
    );
    assert_eq!(e.details["slot"], slot);
    // With `slots`, the slot kind is still refused until 8H.
    // (Undeclared in `requires` too, which this host could not meet: no `kind:slots` yet.)
    // (`slots` declares the slot `look` by name: an empty list would not declare it.)
    let look = json!([{ "name": "look", "on": "item", "maxBytes": 1024,
        "schema": { "type": "object", "additionalProperties": false } }]);
    let v = set(
        with("/handles/3/binds/x", slot.clone()),
        "/contributes/slots",
        look,
    );
    let errs = run(&v, KEYS).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED"
                && e.details["kind"] == json!("slots")),
        "{errs:#?}"
    );
    assert!(
        errs.iter().all(|e| e.reason() != Some("slotUndeclared")),
        "{errs:#?}"
    );
    // A slot handle's own target needs it too.
    let v = with("/handles/3/for", json!("slot:@acme/glue:look"));
    refused(&v, KEYS, &format!("{UI}/handles/3/for"), "slotUndeclared");
    // Another plugin's slot is never a handle's.
    refused(
        &with("/handles/3/binds/x", json!("@other/pack:look/x")),
        KEYS,
        &format!("{UI}/handles/3/binds/x"),
        "foreignSlot",
    );
    refused(
        &with("/handles/3/binds/x", json!("@acme/glue:Look")),
        KEYS,
        &format!("{UI}/handles/3/binds/x"),
        "slotPath",
    );
}

#[test]
fn tool_commit_names_own_command() {
    for name in ["nope", "@other/pack:crop", "plugin:@acme/glue/crop"] {
        let e = refused(
            &with("/tools/0/commit/command", json!(name)),
            KEYS,
            &format!("{UI}/tools/0/commit/command"),
            "commandUnknown",
        );
        assert_eq!(e.details["command"], json!(name));
    }
    // The commit's bound arguments are a button's: known, never a live source.
    refused(
        &with(
            "/tools/0/commit/args/nope",
            json!({ "context": "playhead" }),
        ),
        KEYS,
        &format!("{UI}/tools/0/commit/args/nope"),
        "argUnknown",
    );
    refused(
        &with(
            "/tools/0/commit/args/ids",
            json!({ "live": "transport.time" }),
        ),
        KEYS,
        &format!("{UI}/tools/0/commit/args/ids"),
        "liveSource",
    );
}

#[test]
fn tool_args_bind_geometry_by_name() {
    // The command lacks the geometry's argument.
    let mut cmds = commands();
    cmds[0]["args"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("rect");
    let e = refused(
        &pack(cmds, ui()),
        KEYS,
        &format!("{UI}/tools/0/commit/command"),
        "toolGeometry",
    );
    assert_eq!(e.details["geometry"], json!("rect"));
    assert_eq!(e.details["command"], json!("crop"));
    // Ids and numbers only: a geometry argument holding a string or a boolean.
    for bad in [
        json!({ "type": "string" }),
        json!({ "type": "object", "additionalProperties": false, "properties": { "x": { "type": "string" } } }),
        json!({ "type": "object", "additionalProperties": false, "properties": { "x": { "type": "boolean" } } }),
    ] {
        let mut cmds = commands();
        cmds[0]["args"]["properties"]["rect"] = bad.clone();
        refused(
            &pack(cmds, ui()),
            KEYS,
            &format!("{UI}/tools/0/commit/command"),
            "toolGeometry",
        );
    }
    // A pick is an id.
    let mut cmds = commands();
    cmds[2]["args"]["properties"]["pick"] = num();
    refused(
        &pack(cmds, ui()),
        KEYS,
        &format!("{UI}/tools/2/commit/command"),
        "toolGeometry",
    );
    // The geometry is the gesture's, never bound by the manifest.
    refused(
        &with("/tools/0/commit/args/rect", json!({ "state": "/r" })),
        KEYS,
        &format!("{UI}/tools/0/commit/args/rect"),
        "toolGeometry",
    );
    // A pick names what it picks, and only a pick does; a track only on the timeline.
    refused(
        &without(pack(commands(), ui()), "/contributes/ui/tools/2/pick"),
        KEYS,
        &format!("{UI}/tools/2"),
        "toolPick",
    );
    refused(
        &with("/tools/0/pick", json!("item")),
        KEYS,
        &format!("{UI}/tools/0/pick"),
        "toolPick",
    );
}

fn without(v: Value, pointer: &str) -> Value {
    support::remove(v, pointer)
}

#[test]
fn tool_never_default() {
    for key in ["default", "isDefault", "selected"] {
        let errs = run(&with(&format!("/tools/0/{key}"), json!(true)), KEYS).unwrap_err();
        assert_eq!(errs.len(), 1, "{key}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("schema"), "{key}");
    }
}

#[test]
fn tool_draft_declarative_only() {
    // A draft that calls the plugin is reserved (fc §5.17).
    let e = refused(
        &with("/tools/0/draft", json!({ "call": { "command": "crop" } })),
        KEYS,
        &format!("{UI}/tools/0/draft/call"),
        "reserved",
    );
    assert_eq!(e.details["name"], json!("draft.call"));
    // A mark shape or the plugin's handles, exactly one.
    for draft in [json!({}), json!({ "shape": "box", "handles": ["pos"] })] {
        refused(
            &with("/tools/0/draft", draft),
            KEYS,
            &format!("{UI}/tools/0/draft"),
            "toolDraft",
        );
    }
    let e = refused(
        &with("/tools/1/draft", json!({ "handles": ["nope"] })),
        KEYS,
        &format!("{UI}/tools/1/draft/handles/0"),
        "surfaceUnknown",
    );
    assert_eq!(e.details["surface"], json!("nope"));
    // Any other key is a schema error.
    let errs = run(&with("/tools/0/draft", json!({ "script": "x" })), KEYS).unwrap_err();
    assert_eq!(errs[0].reason(), Some("schema"));
}

#[test]
fn handle_and_tool_ids_and_keys() {
    // Ids are surface ids, unique among the plugin's surfaces.
    refused(
        &with("/tools/1/id", json!("crop-tool")),
        KEYS,
        &format!("{UI}/tools/1/id"),
        "duplicateSurface",
    );
    refused(
        &with("/tools/1/id", json!("pos")),
        KEYS,
        &format!("{UI}/tools/1/id"),
        "duplicateSurface",
    );
    refused(
        &with("/handles/0/id", json!("Pos")),
        KEYS,
        &format!("{UI}/handles/0/id"),
        "surfaceId",
    );
    // Labels and titles are message keys in the catalogue.
    let keys: Vec<&str> = KEYS
        .iter()
        .copied()
        .filter(|k| *k != "handle.pos")
        .collect();
    let errs = run(&pack(commands(), ui()), &keys).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(
        errs[0].path(),
        Some(format!("{UI}/handles/0/label").as_str())
    );
    let keys: Vec<&str> = KEYS.iter().copied().filter(|k| *k != "tool.crop").collect();
    let errs = run(&pack(commands(), ui()), &keys).unwrap_err();
    assert_eq!(errs[0].path(), Some(format!("{UI}/tools/0/title").as_str()));
    // A `when` is checked as anywhere.
    refused(
        &with("/handles/2/when", json!({ "path": "transport.time" })),
        KEYS,
        &format!("{UI}/handles/2/when/path"),
        "liveSource",
    );
}

#[test]
fn review_round_one_rules() {
    // Another plugin's effect is never a handle's, as another plugin's slot is not.
    let v = with(
        "/handles/4",
        json!({ "id": "glow", "on": "preview", "for": "effect:@other/fx:glow", "shape": "angle",
                "space": "canvas", "binds": { "angle": "rot" }, "label": "handle.grade" }),
    );
    let e = refused(
        &v,
        KEYS,
        &format!("{UI}/handles/4/binds/angle"),
        "foreignParam",
    );
    assert_eq!(e.details["param"], json!("rot"));
    // A range, or a point on the timeline, is over time: never in track units.
    refused(
        &with("/handles/5/space", json!("track")),
        KEYS,
        &format!("{UI}/handles/5/space"),
        "spaceTarget",
    );
    refused(
        &with("/tools/1/space", json!("track")),
        KEYS,
        &format!("{UI}/tools/1/space"),
        "spaceTarget",
    );
    // On the timeline a point is a time (`at`), not `x y`.
    let v = set(
        set(
            with("/handles/0/on", json!("timeline")),
            "/contributes/ui/handles/0/space",
            json!("time"),
        ),
        "/contributes/ui/handles/0/binds",
        json!({ "x": "opacity", "y": "opacity" }),
    );
    refused(&v, KEYS, &format!("{UI}/handles/0/binds"), "handleParts");
    let v = set(
        set(
            with("/handles/0/on", json!("timeline")),
            "/contributes/ui/handles/0/space",
            json!("itemTime"),
        ),
        "/contributes/ui/handles/0/binds",
        json!({ "at": "audio.fadeIn" }),
    );
    run(&v, KEYS).unwrap();
    // A draft handle drawn on the other side of the tool.
    let e = refused(
        &with("/tools/0/draft", json!({ "handles": ["fade"] })),
        KEYS,
        &format!("{UI}/tools/0/draft/handles/0"),
        "shapeTarget",
    );
    assert_eq!(e.details["surface"], json!("fade"));
    // A geometry argument is a closed object of numbers: open or property-less ones let other
    // values through.
    for bad in [
        json!({ "type": "object" }),
        json!({ "type": "object", "additionalProperties": false, "properties": {} }),
        json!({ "type": "object", "properties": { "x": num() }, "additionalProperties": { "type": "string" } }),
    ] {
        let mut cmds = commands();
        cmds[0]["args"]["properties"]["rect"] = bad.clone();
        let errs = run(&pack(cmds, ui()), KEYS).unwrap_err();
        assert!(
            errs.iter().any(|e| e.reason() == Some("toolGeometry")),
            "{bad}: {errs:#?}"
        );
    }
    // A slot handle binds paths of its own slot only.
    let v = set(
        set(
            with("/handles/3/for", json!("slot:@acme/glue:look")),
            "/contributes/ui/handles/3/binds",
            json!({ "x": "@acme/glue:other/x", "y": "@acme/glue:look/y" }),
        ),
        "/contributes/slots",
        json!([
            { "name": "look", "on": "item", "maxBytes": 1024,
              "schema": { "type": "object", "additionalProperties": false } },
            { "name": "other", "on": "item", "maxBytes": 1024,
              "schema": { "type": "object", "additionalProperties": false } }
        ]),
    );
    let errs = run(&v, KEYS).unwrap_err();
    let hits: Vec<_> = errs
        .iter()
        .filter(|e| e.reason() == Some("slotTarget"))
        .collect();
    assert_eq!(hits.len(), 1, "{errs:#?}");
    assert_eq!(
        hits[0].path(),
        Some(format!("{UI}/handles/3/binds/x").as_str())
    );
}

#[test]
fn tool_keybinding_chords_validated() {
    // Valid free chords (single key and modified) are accepted.
    for valid in ["c", "mod+shift+k", "shift+alt+t"] {
        run(&with("/tools/0/keybinding", json!(valid)), KEYS)
            .unwrap_or_else(|e| panic!("expected {valid:?} to validate: {e:#?}"));
    }

    // Invalid chords are refused with reason `chord` at `/contributes/ui/tools/0/keybinding`.
    for bad in ["Not A Chord!!", "", "ctrl+c", "mod+esc", "mod+foo", "a+b"] {
        let e = refused(
            &with("/tools/0/keybinding", json!(bad)),
            KEYS,
            &format!("{UI}/tools/0/keybinding"),
            "chord",
        );
        assert_eq!(e.details["chord"], json!(bad), "{e:?}");
    }

    // Reserved chords (including `escape`, `mod+q`, and non-canonical modifier spellings) are refused.
    for (raw, canon) in [
        ("escape", "escape"),
        ("mod+q", "mod+q"),
        ("shift+mod+p", "mod+shift+p"),
        ("mod+escape", "mod+escape"),
    ] {
        let e = refused(
            &with("/tools/0/keybinding", json!(raw)),
            KEYS,
            &format!("{UI}/tools/0/keybinding"),
            "reservedChord",
        );
        assert_eq!(e.details["chord"], json!(canon), "{e:?}");
    }

    // A tool chord equal to a `ui.keybindings` chord (same canonical chord, no `when` on tools) is refused.
    let mut ui_with_kb = ui();
    ui_with_kb["keybindings"] = json!([
        { "chord": "shift+mod+k", "command": "crop" }
    ]);
    let v = set(
        pack(commands(), ui_with_kb),
        "/contributes/ui/tools/0/keybinding",
        json!("mod+shift+k"),
    );
    let e = refused(
        &v,
        KEYS,
        &format!("{UI}/tools/0/keybinding"),
        "duplicateKeybinding",
    );
    assert_eq!(e.details["chord"], json!("mod+shift+k"), "{e:?}");

    // Same chord across a tool (even one with its own `when`) and an unconditioned `ui.keybindings` entry is refused.
    let mut ui_with_kb2 = ui();
    ui_with_kb2["keybindings"] = json!([
        { "chord": "v", "command": "spot" }
    ]);
    let v = set(
        pack(commands(), ui_with_kb2),
        "/contributes/ui/tools/4/keybinding",
        json!("v"),
    );
    let e = refused(
        &v,
        KEYS,
        &format!("{UI}/tools/4/keybinding"),
        "duplicateKeybinding",
    );
    assert_eq!(e.details["chord"], json!("v"), "{e:?}");

    // Two tools sharing the same canonical chord are also refused.
    let v = set(
        with("/tools/0/keybinding", json!("shift+mod+k")),
        "/contributes/ui/tools/1/keybinding",
        json!("mod+shift+k"),
    );
    let e = refused(
        &v,
        KEYS,
        &format!("{UI}/tools/1/keybinding"),
        "duplicateKeybinding",
    );
    assert_eq!(e.details["chord"], json!("mod+shift+k"), "{e:?}");
}
