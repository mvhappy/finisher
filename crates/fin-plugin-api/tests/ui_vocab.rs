//! The closed vocabulary of declarative surfaces, message keys, host context and live sources in
//! bindings, state schemas, inspectors and rail items (plan 8K Task 2; first-class spec §5.3,
//! §5.4, §5.13, §5.17).

use crate::support;

use fin_plugin_api::features::{Feature, PREVIEW};
use fin_plugin_api::manifest::ui::state::{MAX_STATE_BYTES, check_state};
use fin_plugin_api::manifest::ui::vocab::{
    ELEMENTS, Element, FIELD_KINDS, FieldInput, LIVE_ELEMENTS, RESERVED_ELEMENTS,
};
use fin_plugin_api::schema_subset::{CompiledArgs, SchemaSubset};
use fin_plugin_api::{ContributionKind, Invalid, Manifest, SourceClass, ValidateCtx};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, set};

const ORIGIN: &str = "https://api.acme.example";

/// Every message key the tests' surfaces use.
const KEYS: &[&str] = &[
    "cmd.apply",
    "cmd.search",
    "pane.looks",
    "pane.looks.section",
    "pane.looks.count",
    "pane.looks.none",
    "field.strength",
    "field.mode",
    "button.apply",
    "button.docs",
    "meter.master",
    "drop.here",
    "progress.busy",
    "status.looks",
    "status.text",
    "badge.graded",
    "toast.done",
    "insp.grade",
    "insp.strength",
    "insp.levels",
    "rail.looks",
    "state.items",
];

/// `apply` (writes) and `search`: the commands surfaces may run.
fn commands() -> Value {
    json!([
        {
            "name": "apply",
            "title": "cmd.apply",
            "writes": true,
            "args": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" } },
                    "strength": { "type": "number", "minimum": 0, "maximum": 1 },
                    "mode": { "type": "string", "enum": ["soft", "hard"] },
                    "opts": {
                        "type": "object",
                        "additionalProperties": false,
                        "properties": { "deep": { "type": "boolean" }, "steps": { "type": "integer" } }
                    }
                }
            }
        },
        { "name": "search", "title": "cmd.search", "args": { "type": "object", "additionalProperties": false } }
    ])
}

/// A pane using every element of the vocabulary but `view`.
fn pane() -> Value {
    json!({
        "id": "looks",
        "title": "pane.looks",
        "icon": "sparkles",
        "state": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "items": {
                    "type": "array",
                    "description": "state.items",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "properties": { "name": { "type": "string" }, "asset": { "type": "string" } }
                    }
                },
                "busy": { "type": "number" }
            }
        },
        "dependsOn": ["selection.ids", "settings.mode"],
        "when": { "gt": [{ "path": "selection.count" }, 0] },
        "tree": [{
            "type": "section",
            "title": { "key": "pane.looks.section" },
            "children": [
                { "type": "text", "text": { "key": "pane.looks.count", "params": { "n": { "context": "selection.count" } } } },
                {
                    "type": "list",
                    "items": { "state": "/items" },
                    "item": {
                        "type": "row",
                        "children": [
                            { "type": "text", "text": { "content": { "item": "/name" } } },
                            { "type": "thumb", "ref": { "item": "/asset" } }
                        ]
                    },
                    "empty": { "type": "empty", "text": { "key": "pane.looks.none" } }
                },
                {
                    "type": "field",
                    "label": "field.strength",
                    "input": { "kind": "number", "min": 0, "max": 1 },
                    "bind": { "arg": { "command": "apply", "pointer": "/strength" } }
                },
                {
                    "type": "field",
                    "label": "field.mode",
                    "input": { "kind": "enum", "values": ["soft", "hard"] },
                    "bind": { "arg": { "command": "apply", "pointer": "/mode" } }
                },
                { "type": "button", "label": "button.apply", "command": { "name": "apply", "args": { "ids": { "context": "selection.ids" } } } },
                { "type": "progress", "value": { "state": "/busy" }, "label": "progress.busy" },
                { "type": "meter", "value": { "live": "audio.levels.master" }, "label": "meter.master" },
                { "type": "drop", "label": "drop.here", "accept": ["asset", "item"], "command": { "name": "apply" } },
                { "type": "button", "label": "button.docs", "url": "https://api.acme.example/docs/looks" },
                { "type": "thumb", "ref": "a12" }
            ]
        }]
    })
}

fn ui() -> Value {
    json!({
        "surfaces": {
            "panes": [pane()],
            "statusItems": [{
                "id": "looks-status",
                "label": "status.looks",
                "icon": "sparkles",
                "text": { "key": "status.text", "params": { "t": { "live": "transport.time" } } },
                "progress": { "context": "jobs.media.render.progress" },
                "command": { "name": "search" },
                "when": { "path": "artifact.scenes.present" }
            }],
            "badges": [{
                "id": "graded",
                "on": "item",
                "label": "badge.graded",
                "icon": "check",
                "when": { "ne": [{ "path": "slot.@acme/glue:look/levels" }, null] }
            }],
            "toasts": [{ "id": "done", "message": "toast.done", "level": "success" }]
        },
        "inspectors": [
            {
                "id": "grade",
                "for": "effect:@acme/glue:grade",
                "title": "insp.grade",
                "entries": [
                    { "param": "strength", "label": "insp.strength" },
                    { "slot": "@acme/glue:look/levels", "label": "insp.levels", "input": { "kind": "int", "min": 0, "max": 10 } }
                ]
            },
            { "id": "blur", "for": "effect:blur", "entries": [{ "param": "radius" }, { "param": "enabled" }] },
            { "id": "move", "for": "item:clip", "entries": [{ "param": "transform.position" }] }
        ],
        "railItems": [{ "id": "looks-rail", "label": "rail.looks", "icon": "sparkles", "opens": { "pane": "looks" } }]
    })
}

/// The `ui.*` kinds `ui` (a `contributes.ui` value) contributes, read from the JSON as written
/// (its keys, and the non-null members of `surfaces` and `overlays`) rather than from a typed
/// parse, so a manifest built to fail the schema still gets its `requires` and `preview`.
fn ui_kinds(ui: &Value) -> Vec<String> {
    let mut kinds = Vec::new();
    for (key, v) in ui.as_object().into_iter().flatten() {
        if v.is_null() {
            continue;
        }
        let sub = match key.as_str() {
            "surfaces" => "cards",
            "overlays" => "clip",
            k => {
                kinds.push(format!("ui.{k}"));
                continue;
            }
        };
        let members = || {
            v.as_object()
                .into_iter()
                .flatten()
                .filter(|(_, x)| !x.is_null())
        };
        if members().any(|(k, _)| k != sub) {
            kinds.push(format!("ui.{key}"));
        }
        if members().any(|(k, _)| k == sub) {
            kinds.push(format!("ui.{key}.{sub}"));
        }
    }
    kinds
}

/// A code plugin with `apply` and `search`, a `net` origin and `ui`, requiring what it uses and
/// listing its preview kinds.
fn pack(ui: Value) -> Value {
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "commands": commands(), "ui": ui }),
    );
    let mut v = set(v, "/messages", json!("i18n"));
    v = set(v, "/locales", json!(["en"]));
    v["permissions"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "perm": "net", "origins": [ORIGIN] }));
    let preview = ui_kinds(&v["contributes"]["ui"]);
    let mut requires: Vec<String> = std::iter::once("commands".to_string())
        .chain(preview.iter().cloned())
        .map(|k| format!("kind:{k}"))
        .collect();
    if !preview.is_empty() {
        v = set(v, "/preview", json!(preview));
        requires.push(PREVIEW.id().to_string());
    }
    set(v, "/requires", json!(requires))
}

fn files() -> MemFiles {
    let en: serde_json::Map<String, Value> =
        KEYS.iter().map(|k| (k.to_string(), json!("x"))).collect();
    MemFiles::full().with("i18n/en.json", Value::Object(en).to_string().as_bytes())
}

/// A host that consumes every UI kind (as Task 7's will), so only this task's checks answer.
fn host() -> ValidateCtx<'static> {
    let mut c = ctx(SourceClass::Registry);
    c.features.extend(
        ContributionKind::ALL
            .iter()
            .filter(|k| k.key().starts_with("ui."))
            .map(|k| Feature::Kind(*k).id()),
    );
    c
}

fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &files(), &host())
}

/// The pack with `pointer` (into `contributes.ui`) set to `value`.
fn with(pointer: &str, value: Value) -> Value {
    pack(set(ui(), pointer, value))
}

/// The one error `v` fails with.
fn only(v: &Value) -> Invalid {
    let errs = run(v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:#?}");
    errs.into_iter().next().unwrap()
}

/// `PLUGIN_MANIFEST_INVALID` at `path` with `reason`.
fn refused(v: &Value, path: &str, reason: &str) -> Invalid {
    let e = only(v);
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{e:?}");
    assert_eq!((e.path(), e.reason()), (Some(path), Some(reason)), "{e:?}");
    e
}

const TREE: &str = "/surfaces/panes/0/tree/0/children";
const AT: &str = "/contributes/ui/surfaces/panes/0/tree/0/children";

#[test]
fn the_full_vocabulary_validates() {
    let m = run(&pack(ui())).unwrap();
    let ui = m.contributes.ui.unwrap();
    let s = ui.surfaces.unwrap();
    assert_eq!(s.panes.as_ref().unwrap()[0].id, "looks");
    assert_eq!(s.status_items.unwrap().len(), 1);
    assert_eq!(ui.inspectors.unwrap().len(), 3);
    assert_eq!(ui.rail_items.unwrap()[0].id, "looks-rail");
    // It round-trips.
    let again: Value = serde_json::to_value(s.panes.unwrap()).unwrap();
    assert_eq!(again[0], pane());
}

#[test]
fn vocab_is_closed() {
    assert_eq!(
        ELEMENTS,
        [
            "section", "row", "text", "list", "field", "button", "progress", "thumb", "empty",
            "meter", "drop"
        ]
    );
    assert_eq!(RESERVED_ELEMENTS, ["view"]);
    // The hand lists are the types' own tags: the elements and field kinds the schema export
    // names (`view` is not in it), and the live elements among them.
    let schema_elements = tags(schemars::schema_for!(Element).to_value(), "type");
    assert_eq!(schema_elements, ELEMENTS);
    assert!(
        RESERVED_ELEMENTS
            .iter()
            .all(|r| !schema_elements.contains(&r.to_string()))
    );
    assert!(LIVE_ELEMENTS.iter().all(|l| ELEMENTS.contains(l)));
    assert_eq!(
        tags(schemars::schema_for!(FieldInput).to_value(), "kind"),
        FIELD_KINDS
    );
    for el in [
        json!({ "type": "html", "html": "<b>x</b>" }),
        json!({ "type": "markdown", "text": "**x**" }),
        json!({ "type": "image", "src": "https://acme.example/a.png" }),
        json!({ "type": "link", "href": "https://acme.example" }),
        json!({ "type": "script" }),
        json!({ "text": { "key": "pane.looks.count" } }),
        // A known element with a field it does not have.
        json!({ "type": "text", "text": { "key": "pane.looks.count" }, "style": "bold" }),
        json!({ "type": "button", "label": "button.apply", "command": { "name": "apply" }, "onClick": "run()" }),
    ] {
        let errs = run(&with(&format!("{TREE}/0"), el.clone())).unwrap_err();
        assert_eq!(errs.len(), 1, "{el}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("schema"), "{el}");
    }
    // An unknown key on a surface member is a schema error too.
    let errs = run(&with("/surfaces/panes/0/script", json!("x"))).unwrap_err();
    assert_eq!(errs[0].reason(), Some("schema"));
}

/// The `const` of property `tag` of each variant of a tagged enum's schema, in order.
fn tags(schema: Value, tag: &str) -> Vec<String> {
    let variants = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no variants: {schema}"));
    variants
        .iter()
        .map(|v| {
            let t = &v["properties"][tag];
            t.get("const")
                .or_else(|| t.get("enum").and_then(|e| e.get(0)))
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("no {tag}: {v}"))
                .to_string()
        })
        .collect()
}

#[test]
fn malformed_surface_is_a_schema_error_even_unconsumed() {
    // The typed members fail the parse wherever listed: on a host that consumes no UI kind, a
    // malformed pane is `PLUGIN_MANIFEST_INVALID {reason: schema}` (before Task 2 it was
    // refused as an unsupported kind), while a well-formed one is still unsupported.
    let plain = support::ctx_without_ui(SourceClass::Registry);
    let with_ui = |ui: Value| {
        set(
            fixture("code-node"),
            "/contributes",
            json!({ "commands": commands(), "ui": ui }),
        )
    };
    for ui in [
        json!({ "surfaces": { "panes": [{ "id": "x" }] } }),
        json!({ "surfaces": { "statusItems": [{ "id": "x", "label": "status.looks", "html": "<b/>" }] } }),
        json!({ "inspectors": [{ "id": "x", "for": "asset" }] }),
        json!({ "railItems": [{ "id": "x", "label": "rail.looks", "icon": "s", "opens": { "url": "https://x" } }] }),
    ] {
        let errs = support::past_declarations(
            check_with(&with_ui(ui.clone()), &files(), &plain).unwrap_err(),
        );
        assert_eq!(errs.len(), 1, "{ui}: {errs:?}");
        assert_eq!(
            (errs[0].code.as_str(), errs[0].reason()),
            ("PLUGIN_MANIFEST_INVALID", Some("schema")),
            "{ui}"
        );
    }
    let errs = check_with(
        &with_ui(json!({ "surfaces": { "panes": [pane()] } })),
        &files(),
        &plain,
    )
    .unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED"),
        "{errs:?}"
    );
    assert!(
        errs.iter().all(|e| e.reason() != Some("schema")),
        "{errs:?}"
    );
}

#[test]
fn view_element_reserved() {
    let view = json!({ "type": "view", "shader": "scope.wgsl", "source": "preview", "params": {} });
    let e = refused(
        &with(&format!("{TREE}/0"), view),
        &format!("{AT}/0"),
        "reserved",
    );
    assert_eq!(e.details["name"], json!("view"));
    // Anywhere in the tree, a list's item template among it.
    let e = refused(
        &with(&format!("{TREE}/1/item"), json!({ "type": "view" })),
        &format!("{AT}/1/item"),
        "reserved",
    );
    assert_eq!(e.details["name"], json!("view"));
}

#[test]
fn meter_and_drop_parse() {
    let m = run(&pack(ui())).unwrap();
    let tree =
        serde_json::to_value(&m.contributes.ui.unwrap().surfaces.unwrap().panes.unwrap()[0].tree)
            .unwrap();
    let children = tree[0]["children"].as_array().unwrap();
    assert!(children.iter().any(|c| c["type"] == "meter"));
    assert!(
        children
            .iter()
            .any(|c| c["type"] == "drop" && c["accept"] == json!(["asset", "item"]))
    );
    // `drop` accepts ids of a closed set of things, and runs one of the plugin's commands.
    refused(
        &with(&format!("{TREE}/7/accept"), json!(["file"])),
        "",
        "schema",
    );
    refused(
        &with(&format!("{TREE}/7/accept"), json!([])),
        &format!("{AT}/7/accept"),
        "dropAccept",
    );
    refused(
        &with(&format!("{TREE}/7/command"), json!({ "name": "nope" })),
        &format!("{AT}/7/command/name"),
        "commandUnknown",
    );
    // A meter shows a value; it has no command.
    refused(
        &with(&format!("{TREE}/6/command"), json!({ "name": "apply" })),
        "",
        "schema",
    );
}

#[test]
fn text_is_key_or_typed_content() {
    // A bare string is neither a message key nor typed content.
    refused(
        &with(&format!("{TREE}/0/text"), json!("Hello")),
        "",
        "schema",
    );
    refused(
        &with(&format!("{TREE}/0/text"), json!({ "html": "<b>Hi</b>" })),
        "",
        "schema",
    );
    // Exactly one of `key` and `content`; `params` only with a key.
    for text in [
        json!({}),
        json!({ "key": "pane.looks.count", "content": { "state": "/busy" } }),
        json!({ "content": { "state": "/busy" }, "params": { "n": { "state": "/busy" } } }),
    ] {
        refused(
            &with(&format!("{TREE}/0/text"), text.clone()),
            &format!("{AT}/0/text"),
            "text",
        );
    }
    // Content is a bound value, shown as plain text: never a literal string of markup.
    refused(
        &with(&format!("{TREE}/0/text"), json!({ "content": "<b>Hi</b>" })),
        "",
        "schema",
    );
    // A key is a message key.
    refused(
        &with(&format!("{TREE}/0/text"), json!({ "key": "Not A Key" })),
        &format!("{AT}/0/text/key"),
        "messageKey",
    );
    run(&with(
        &format!("{TREE}/0/text"),
        json!({ "content": { "state": "/busy" } }),
    ))
    .unwrap();
}

#[test]
fn link_button_url_fixed_under_net_origin() {
    for url in [
        "https://api.acme.example",
        "https://api.acme.example/",
        "https://api.acme.example/docs?x=1#y",
    ] {
        run(&with(&format!("{TREE}/8/url"), json!(url))).unwrap();
    }
    // An origin the plugin did not declare, or not https, or not an absolute URL.
    for url in [
        "https://evil.example/docs",
        "https://api.acme.example.evil.example/",
        "https://api.acme.example:8443/docs",
        "http://api.acme.example/docs",
        "https://user@api.acme.example/docs",
        "javascript:alert(1)",
        "/docs",
        "",
    ] {
        refused(
            &with(&format!("{TREE}/8/url"), json!(url)),
            &format!("{AT}/8/url"),
            "linkOrigin",
        );
    }
    // A URL with a binding: no part of it comes from state or context.
    refused(
        &with(&format!("{TREE}/8/url"), json!({ "state": "/link" })),
        "",
        "schema",
    );
    for url in [
        "https://api.acme.example/{state.id}",
        "https://api.acme.example/${id}",
        "https://api.acme.example/{{id}}",
    ] {
        refused(
            &with(&format!("{TREE}/8/url"), json!(url)),
            &format!("{AT}/8/url"),
            "linkOrigin",
        );
    }
    // A button runs a command or opens a URL, exactly one.
    refused(
        &with(&format!("{TREE}/8/command"), json!({ "name": "search" })),
        &format!("{AT}/8"),
        "buttonTarget",
    );
    refused(
        &with(
            &format!("{TREE}/8"),
            json!({ "type": "button", "label": "button.docs" }),
        ),
        &format!("{AT}/8"),
        "buttonTarget",
    );
    // A URL button needs a declared net origin: without `net`, every URL is refused.
    let mut v = pack(ui());
    v["permissions"].as_array_mut().unwrap().pop();
    refused(&v, &format!("{AT}/8/url"), "linkOrigin");
}

#[test]
fn thumb_takes_refs_not_urls() {
    for r in [
        json!("a12"),
        json!("a3_7kq3"),
        json!("ar:scenes:0123456789abcdef"),
        json!("ar:@acme/vision:faces:0123456789abcdef"),
        json!({ "state": "/items/0/asset" }),
    ] {
        run(&with(&format!("{TREE}/9/ref"), r)).unwrap();
    }
    for r in [
        "https://acme.example/a.png",
        "file:///tmp/a.png",
        "/tmp/a.png",
        "media/a.png",
        "data:image/png;base64,AAAA",
        "t1",
        "a3_x",
        "ar:scenes:0123",
        "ar:nope:0123456789abcdef",
        "",
    ] {
        refused(
            &with(&format!("{TREE}/9/ref"), json!(r)),
            &format!("{AT}/9/ref"),
            "thumbRef",
        );
    }
}

#[test]
fn field_kinds_are_the_subset() {
    assert_eq!(FIELD_KINDS, ["bool", "int", "number", "string", "enum"]);
    for kind in ["date", "color", "file", "html", "object", "array"] {
        refused(
            &with(&format!("{TREE}/2/input"), json!({ "kind": kind })),
            "",
            "schema",
        );
    }
    // `enum` names its values; nothing else takes them.
    refused(
        &with(
            &format!("{TREE}/3/input"),
            json!({ "kind": "enum", "values": [] }),
        ),
        &format!("{AT}/3/input"),
        "fieldInput",
    );
    refused(
        &with(
            &format!("{TREE}/3/input"),
            json!({ "kind": "string", "values": ["a"] }),
        ),
        "",
        "schema",
    );
    refused(
        &with(
            &format!("{TREE}/2/input"),
            json!({ "kind": "number", "min": 2, "max": 1 }),
        ),
        &format!("{AT}/2/input"),
        "fieldInput",
    );
    // `bool` takes nothing but its kind.
    refused(
        &with(
            &format!("{TREE}/2/input"),
            json!({ "kind": "bool", "values": ["a"] }),
        ),
        "",
        "schema",
    );
    // A field bound to a pending command argument names it by JSON pointer into the command's
    // `args` schema (the plan's open point), checked here: the command is the plugin's own,
    // the pointer resolves, and the field's kind is the argument's type.
    let arg =
        |command: &str, pointer: &str| json!({ "arg": { "command": command, "pointer": pointer } });
    let bool_field = json!({ "type": "field", "label": "field.strength", "input": { "kind": "bool" }, "bind": arg("apply", "/opts/deep") });
    run(&with(&format!("{TREE}/2"), bool_field)).unwrap();
    let int_field = json!({ "type": "field", "label": "field.strength", "input": { "kind": "int" }, "bind": arg("apply", "/opts/steps") });
    run(&with(&format!("{TREE}/2"), int_field)).unwrap();
    for (bind, reason) in [
        (arg("nope", "/strength"), "commandUnknown"),
        (arg("apply", "/missing"), "argPointer"),
        (arg("apply", "/opts/deep/x"), "argPointer"),
        (arg("apply", "strength"), "argPointer"),
        (arg("apply", ""), "argPointer"),
        (arg("apply", "/mode"), "fieldKind"),
        (arg("apply", "/ids"), "fieldKind"),
    ] {
        refused(
            &with(&format!("{TREE}/2/bind"), bind.clone()),
            &format!("{AT}/2/bind"),
            reason,
        );
    }
    // The field admits only what the argument does: its enum values are among the argument's,
    // and where the argument's schema sets a bound, the field sets one at most as wide.
    // `strength` is a number in [0, 1]; `mode` is `soft` or `hard`.
    for (at, input) in [
        (2, json!({ "kind": "number", "min": 0.25, "max": 0.75 })),
        (3, json!({ "kind": "enum", "values": ["hard"] })),
    ] {
        run(&with(&format!("{TREE}/{at}/input"), input.clone()))
            .unwrap_or_else(|e| panic!("{input}: {e:?}"));
    }
    for (at, input) in [
        (2, json!({ "kind": "number", "min": 0, "max": 2 })),
        (2, json!({ "kind": "number", "min": -1, "max": 1 })),
        (2, json!({ "kind": "number", "max": 1 })),
        (2, json!({ "kind": "number" })),
        (3, json!({ "kind": "enum", "values": ["soft", "medium"] })),
    ] {
        let e = refused(
            &with(&format!("{TREE}/{at}/input"), input.clone()),
            &format!("{AT}/{at}/bind"),
            "fieldRange",
        );
        assert_eq!(e.details["command"], json!("apply"), "{input}");
    }
    // Other targets: a param, a slot, a setting.
    for bind in [
        json!({ "param": "blur.radius" }),
        json!({ "slot": "@acme/glue:look/levels/0" }),
        json!({ "setting": "look.strength" }),
    ] {
        run(&with(&format!("{TREE}/2/bind"), bind)).unwrap();
    }
    refused(
        &with(&format!("{TREE}/2/bind"), json!({ "slot": "look" })),
        &format!("{AT}/2/bind"),
        "fieldTarget",
    );
}

#[test]
fn message_keys_exist_in_en() {
    // Every label, title and text key of every surface is in the `en` catalogue.
    for (pointer, at) in [
        (format!("{TREE}/5/label"), format!("{AT}/5/label")),
        (format!("{TREE}/0/text/key"), format!("{AT}/0/text/key")),
        (
            "/surfaces/panes/0/title".to_string(),
            "/contributes/ui/surfaces/panes/0/title".to_string(),
        ),
        (
            "/surfaces/toasts/0/message".to_string(),
            "/contributes/ui/surfaces/toasts/0/message".to_string(),
        ),
        (
            "/surfaces/badges/0/label".to_string(),
            "/contributes/ui/surfaces/badges/0/label".to_string(),
        ),
        (
            "/surfaces/statusItems/0/text/key".to_string(),
            "/contributes/ui/surfaces/statusItems/0/text/key".to_string(),
        ),
        (
            "/inspectors/0/entries/1/label".to_string(),
            "/contributes/ui/inspectors/0/entries/1/label".to_string(),
        ),
        (
            "/railItems/0/label".to_string(),
            "/contributes/ui/railItems/0/label".to_string(),
        ),
    ] {
        let e = refused(
            &with(&pointer, json!("ui.missing")),
            &at,
            "messageKeyMissing",
        );
        assert_eq!(e.details["key"], json!("ui.missing"), "{pointer}");
    }
    // A state schema's descriptions are message keys like an argument schema's.
    let e = refused(
        &with(
            "/surfaces/panes/0/state/properties/items/description",
            json!("state.missing"),
        ),
        "/contributes/ui/surfaces/panes/0/state/properties/items/description",
        "messageKeyMissing",
    );
    assert_eq!(e.details["key"], json!("state.missing"));
    // Without a catalogue, the keys need one.
    let v = {
        let mut v = pack(ui());
        v.as_object_mut().unwrap().remove("messages");
        v.as_object_mut().unwrap().remove("locales");
        v
    };
    let errs = run(&v).unwrap_err();
    assert!(
        errs.iter().any(|e| e.reason() == Some("messagesMissing")),
        "{errs:?}"
    );
}

#[test]
fn live_source_refused_in_when_and_args() {
    // In a `when` clause (an expression never reads one).
    let e = refused(
        &with(
            "/surfaces/panes/0/when",
            json!({ "path": "transport.playing" }),
        ),
        "/contributes/ui/surfaces/panes/0/when/path",
        "liveSource",
    );
    assert_eq!(e.details["source"], json!("transport.playing"));
    refused(
        &with(
            &format!("{TREE}/5/when"),
            json!({ "and": [true, { "gt": [{ "path": "render.progress" }, 0] }] }),
        ),
        &format!("{AT}/5/when/and/1/gt/0/path"),
        "liveSource",
    );
    // In a command's bound arguments (a button's, a status item's, a drop's).
    refused(
        &with(
            &format!("{TREE}/4/command/args/ids"),
            json!({ "live": "job.progress" }),
        ),
        &format!("{AT}/4/command/args/ids"),
        "liveSource",
    );
    refused(
        &with(
            "/surfaces/statusItems/0/command",
            json!({ "name": "apply", "args": { "ids": { "live": "transport.time" } } }),
        ),
        "/contributes/ui/surfaces/statusItems/0/command/args/ids",
        "liveSource",
    );
    // In anything else a host builds: a list's items, a thumb's ref, a section's title.
    for (pointer, at) in [
        (format!("{TREE}/1/items"), format!("{AT}/1/items")),
        (format!("{TREE}/9/ref"), format!("{AT}/9/ref")),
    ] {
        refused(
            &with(&pointer, json!({ "live": "transport.time" })),
            &at,
            "liveSource",
        );
    }
    refused(
        &with(
            "/surfaces/panes/0/tree/0/title",
            json!({ "content": { "live": "transport.time" } }),
        ),
        "/contributes/ui/surfaces/panes/0/tree/0/title/content",
        "liveSource",
    );
    // A live source read as host context is refused as one too.
    refused(
        &with(
            &format!("{TREE}/0/text/params/n"),
            json!({ "context": "transport.time" }),
        ),
        &format!("{AT}/0/text/params/n"),
        "liveSource",
    );
    // An unknown path or source is its own refusal, naming the path read in `value` (the
    // error's `path` stays its pointer).
    let e = refused(
        &with(
            &format!("{TREE}/0/text/params/n"),
            json!({ "context": "selection.foo" }),
        ),
        &format!("{AT}/0/text/params/n"),
        "contextPath",
    );
    assert_eq!(e.details["value"], json!("selection.foo"));
    refused(
        &with(
            &format!("{TREE}/6/value"),
            json!({ "live": "selection.count" }),
        ),
        &format!("{AT}/6/value"),
        "liveSourceUnknown",
    );
}

#[test]
fn live_source_refused_as_render_dependency() {
    // fc §5.13 (revision 17): a live source never reruns `ui.render`, so a surface declaring
    // one among its dependencies is a schema error.
    for (pointer, at) in [
        (
            "/surfaces/panes/0/dependsOn/1",
            "/contributes/ui/surfaces/panes/0/dependsOn/1",
        ),
        (
            "/surfaces/statusItems/0/dependsOn",
            "/contributes/ui/surfaces/statusItems/0/dependsOn/0",
        ),
    ] {
        let value = if pointer.ends_with("dependsOn") {
            json!(["audio.levels.t3"])
        } else {
            json!("transport.time")
        };
        let v = if pointer.starts_with("/surfaces/statusItems") {
            // A status item with a state document of its own.
            let v = with(
                "/surfaces/statusItems/0/state",
                json!({ "type": "object", "additionalProperties": false }),
            );
            pack(set(v["contributes"]["ui"].clone(), pointer, value))
        } else {
            with(pointer, value)
        };
        let e = refused(&v, at, "schema");
        assert!(e.message.contains("live source"), "{}", e.message);
    }
    // A dependency is a host-context path; dependencies need a state document to rerun.
    let e = refused(
        &with("/surfaces/panes/0/dependsOn/1", json!("selection.foo")),
        "/contributes/ui/surfaces/panes/0/dependsOn/1",
        "contextPath",
    );
    assert_eq!(e.details["value"], json!("selection.foo"));
    refused(
        &with(
            "/surfaces/statusItems/0/dependsOn",
            json!(["selection.ids"]),
        ),
        "/contributes/ui/surfaces/statusItems/0/dependsOn",
        "stateUndeclared",
    );
    // So does any `{state}` binding.
    let mut v = with("/surfaces/panes/0/dependsOn", json!([]));
    v["contributes"]["ui"]["surfaces"]["panes"][0]
        .as_object_mut()
        .unwrap()
        .remove("state");
    let errs = run(&v).unwrap_err();
    assert!(
        errs.iter().all(|e| e.reason() == Some("stateUndeclared")),
        "{errs:?}"
    );
    assert_eq!(errs.len(), 2, "the list's items and the progress: {errs:?}");
}

#[test]
fn live_source_allowed_in_meter_progress_text() {
    assert_eq!(LIVE_ELEMENTS, ["text", "progress", "meter"]);
    for (pointer, value) in [
        (
            format!("{TREE}/6/value"),
            json!({ "live": "transport.time" }),
        ),
        (
            format!("{TREE}/5/value"),
            json!({ "live": "render.progress" }),
        ),
        (
            format!("{TREE}/0/text"),
            json!({ "content": { "live": "transport.time" } }),
        ),
        (
            format!("{TREE}/0/text/params/n"),
            json!({ "live": "audio.levels.t3" }),
        ),
        (
            "/surfaces/statusItems/0/progress".to_string(),
            json!({ "live": "job.progress" }),
        ),
    ] {
        run(&with(&pointer, value.clone())).unwrap_or_else(|e| panic!("{pointer} {value}: {e:?}"));
    }
}

#[test]
fn state_schema_in_subset_and_64k() {
    assert_eq!(MAX_STATE_BYTES, 64 * 1024);
    // A state schema is in the argument schema subset.
    for (schema, problem) in [
        (json!({ "type": "object" }), "additionalProperties"),
        (json!({ "type": "string" }), "topType"),
        (
            json!({ "type": "object", "additionalProperties": false, "$ref": "#/x" }),
            "keyword",
        ),
        (
            json!({ "type": "object", "additionalProperties": false, "properties": { "u": { "type": "string", "format": "uri" } } }),
            "keyword",
        ),
    ] {
        let e = refused(
            &with("/surfaces/panes/0/state", schema.clone()),
            "/contributes/ui/surfaces/panes/0/state",
            "stateSchema",
        );
        assert_eq!(e.details["problem"], json!(problem), "{schema}");
    }
    refused(&with("/surfaces/panes/0/state", Value::Null), "", "schema");
    // A state document is checked against it and is at most 64 KiB.
    let schema = SchemaSubset::new(pane()["state"].clone());
    let compiled = CompiledArgs::new(&schema).unwrap();
    check_state(
        &compiled,
        &json!({ "items": [{ "name": "a", "asset": "a1" }], "busy": 0.5 }),
    )
    .unwrap();
    let bad = check_state(&compiled, &json!({ "busy": "x" })).unwrap_err();
    assert_eq!(bad[0].reason, "type");
    let big = "x".repeat(MAX_STATE_BYTES);
    let bad = check_state(&compiled, &json!({ "items": [{ "name": big }] })).unwrap_err();
    assert_eq!(bad.len(), 1);
    assert_eq!((bad[0].path.as_str(), bad[0].reason.as_str()), ("", "size"));
    // Exactly at the cap is accepted.
    let open = CompiledArgs::new(&SchemaSubset::new(json!({
        "type": "object", "additionalProperties": false, "properties": { "s": { "type": "string" } }
    })))
    .unwrap();
    let pad = MAX_STATE_BYTES - r#"{"s":""}"#.len();
    check_state(&open, &json!({ "s": "y".repeat(pad) })).unwrap();
    assert!(check_state(&open, &json!({ "s": "y".repeat(pad + 1) })).is_err());
}

#[test]
fn inspector_kernel_params_keep_host_title() {
    // A kernel param is shown under the host's own title: a message key on one is refused.
    let e = refused(
        &with("/inspectors/1/entries/0/label", json!("insp.strength")),
        "/contributes/ui/inspectors/1/entries/0/label",
        "kernelParamTitle",
    );
    assert_eq!(e.details["param"], json!("blur.radius"));
    refused(
        &with("/inspectors/2/entries/0/label", json!("insp.strength")),
        "/contributes/ui/inspectors/2/entries/0/label",
        "kernelParamTitle",
    );
    // Another plugin's effect's params are not the plugin's to label either.
    refused(
        &with("/inspectors/0/for", json!("effect:@other/pack:grade")),
        "/contributes/ui/inspectors/0/entries/0/label",
        "foreignParamTitle",
    );
    // A kernel param exists.
    refused(
        &with("/inspectors/1/entries/0/param", json!("sharpness")),
        "/contributes/ui/inspectors/1/entries/0/param",
        "paramUnknown",
    );
    refused(
        &with("/inspectors/2/entries/0/param", json!("blur.radius")),
        "/contributes/ui/inspectors/2/entries/0/param",
        "paramUnknown",
    );
    // An inspector targets an item kind, an effect kind or assets.
    for target in ["effect:nope", "item:nope", "track", "effect:", "asset:x"] {
        refused(
            &with("/inspectors/1/for", json!(target)),
            "/contributes/ui/inspectors/1/for",
            "inspectorTarget",
        );
    }
    // An inspector only groups, orders and labels (fc §5.3): a kernel param keeps the host's
    // control, and another plugin's param or slot its own; `input` is for the plugin's own.
    let int = json!({ "kind": "int", "min": 0, "max": 10 });
    let e = refused(
        &with("/inspectors/1/entries/0/input", int.clone()),
        "/contributes/ui/inspectors/1/entries/0/input",
        "kernelParamInput",
    );
    assert_eq!(e.details["param"], json!("blur.radius"));
    refused(
        &with("/inspectors/2/entries/0/input", int.clone()),
        "/contributes/ui/inspectors/2/entries/0/input",
        "kernelParamInput",
    );
    let mut v = with("/inspectors/0/for", json!("effect:@other/pack:grade"));
    v["contributes"]["ui"]["inspectors"][0]["entries"][0] =
        json!({ "param": "strength", "input": int });
    refused(
        &v,
        "/contributes/ui/inspectors/0/entries/0/input",
        "foreignParamInput",
    );
    refused(
        &with(
            "/inspectors/0/entries/1",
            json!({ "slot": "@other/pack:look", "input": { "kind": "bool" } }),
        ),
        "/contributes/ui/inspectors/0/entries/1/input",
        "foreignParamInput",
    );
    // The plugin's own effect param and slot take an input, itself checked.
    run(&with(
        "/inspectors/0/entries/0/input",
        json!({ "kind": "number", "min": 0, "max": 1 }),
    ))
    .unwrap();
    refused(
        &with(
            "/inspectors/0/entries/1/input",
            json!({ "kind": "enum", "values": [] }),
        ),
        "/contributes/ui/inspectors/0/entries/1/input",
        "fieldInput",
    );
    // The plugin's own slot is labelled with its own key; an entry is a param or a slot.
    refused(
        &with(
            "/inspectors/0/entries/1",
            json!({ "slot": "@acme/glue:look", "label": "insp.levels", "param": "x" }),
        ),
        "/contributes/ui/inspectors/0/entries/1",
        "inspectorEntry",
    );
    refused(
        &with(
            "/inspectors/0/entries/1",
            json!({ "slot": "@acme/glue:look" }),
        ),
        "/contributes/ui/inspectors/0/entries/1",
        "inspectorEntry",
    );
}

#[test]
fn surfaces_ids_commands_and_rail_targets() {
    // Surface ids are content names, unique across the plugin's surfaces: a repeat is refused
    // at its second occurrence, reading statusItems, badges, toasts, panes, inspectors and
    // railItems in that order (the pane `looks` comes after a toast `looks`).
    let e = refused(
        &with("/surfaces/toasts/0/id", json!("looks")),
        "/contributes/ui/surfaces/panes/0/id",
        "duplicateSurface",
    );
    assert_eq!(e.details["id"], json!("looks"));
    refused(
        &with("/railItems/0/id", json!("grade")),
        "/contributes/ui/railItems/0/id",
        "duplicateSurface",
    );
    refused(
        &with("/inspectors/2/id", json!("graded")),
        "/contributes/ui/inspectors/2/id",
        "duplicateSurface",
    );
    refused(
        &with("/surfaces/toasts/0/id", json!("Bad Id")),
        "/contributes/ui/surfaces/toasts/0/id",
        "surfaceId",
    );
    // A button runs one of the plugin's own commands, binding only its arguments.
    refused(
        &with(
            &format!("{TREE}/4/command/name"),
            json!("@other/pack:apply"),
        ),
        &format!("{AT}/4/command/name"),
        "commandUnknown",
    );
    refused(
        &with(
            &format!("{TREE}/4/command/args/nope"),
            json!({ "context": "selection.ids" }),
        ),
        &format!("{AT}/4/command/args/nope"),
        "argUnknown",
    );
    // An `{item}` binding is read only inside a list's item template.
    refused(
        &with(
            &format!("{TREE}/0/text/params/n"),
            json!({ "item": "/name" }),
        ),
        &format!("{AT}/0/text/params/n"),
        "itemOutsideList",
    );
    // A state pointer is a JSON pointer.
    refused(
        &with(&format!("{TREE}/1/items"), json!({ "state": "items" })),
        &format!("{AT}/1/items"),
        "statePointer",
    );
    // A rail item opens one of the plugin's panes, a panel or a host browser.
    refused(
        &with("/railItems/0/opens", json!({ "pane": "nope" })),
        "/contributes/ui/railItems/0/opens",
        "surfaceUnknown",
    );
    run(&with("/railItems/0/opens", json!({ "browser": "styles" }))).unwrap();
    refused(
        &with("/railItems/0/opens", json!({ "browser": "files" })),
        "",
        "schema",
    );
    // Badges sit on a closed set of things; toasts have a closed set of levels.
    refused(
        &with("/surfaces/badges/0/on", json!("window")),
        "",
        "schema",
    );
    refused(
        &with("/surfaces/toasts/0/level", json!("fatal")),
        "",
        "schema",
    );
}
