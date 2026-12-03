//! Command fields (`audience`, `category`, `icon`, `input`), `revealable` on panes and panels,
//! host icon and category tables, Decision 5 (`ui`-only commands), and their host-API feature
//! ids (plan 8K Task 5; first-class spec §3.8, §5.15).

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::features::{
    COMMAND_AUDIENCE, COMMAND_CATEGORY, COMMAND_ICON, COMMAND_INPUT, DERIVED_FIELDS, Feature,
    UI_SURFACE_REVEALABLE,
};
use fin_plugin_api::icons::{HOST_ICONS, ICONS_STABILITY, is_host_icon};
use fin_plugin_api::manifest::{
    COMMAND_CATEGORIES, CommandAudience, CommandInput, is_command_category,
};
use fin_plugin_api::validate::ui_only_sole_warnings;
use fin_plugin_api::{ContributionKind, SourceClass, Stability, ValidateCtx, host_features};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, reasons, remove, set};

fn consuming(kinds: &[ContributionKind]) -> ValidateCtx<'static> {
    let mut c = ctx(SourceClass::Registry);
    c.features
        .extend(kinds.iter().map(|k| Feature::Kind(*k).id()));
    c
}

fn cmd_files() -> MemFiles {
    MemFiles::full()
        .with(
            "i18n/en.json",
            br#"{
            "style.boldPop": "Bold pop",
            "cmd.tidy": "Tidy",
            "cmd.inspect": "Inspect",
            "pane.looks": "Looks",
            "pane.empty": "Nothing yet"
        }"#,
        )
        .with("ui/picker.html", b"<!doctype html>")
}

fn base_cmd() -> Value {
    json!({
        "name": "tidy",
        "title": "cmd.tidy",
        "args": { "type": "object", "additionalProperties": false }
    })
}

fn code_with_commands(commands: Value, perms: Value, requires: &[&str]) -> Value {
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "commands": commands }),
    );
    let v = set(v, "/permissions", perms);
    let v = set(v, "/messages", json!("i18n"));
    let v = set(v, "/locales", json!(["en"]));
    set(v, "/requires", json!(requires))
}

#[test]
fn audience_defaults_to_both() {
    let v = code_with_commands(json!([base_cmd()]), json!([]), &["kind:commands"]);
    let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
    let cmd = &m.contributes.commands[0];
    assert_eq!(cmd.audience, None);
    assert_eq!(
        cmd.effective_audience(),
        &[CommandAudience::Agent, CommandAudience::Ui]
    );
    assert!(cmd.has_audience(CommandAudience::Agent));
    assert!(cmd.has_audience(CommandAudience::Ui));

    // Explicit `agent`-only hides from palette/menus, valid even when writing.
    let mut c = base_cmd();
    c["writes"] = json!(true);
    c["audience"] = json!(["agent"]);
    let v = code_with_commands(
        json!([c]),
        json!([{ "perm": "project:write" }]),
        &["kind:commands", "field:commands[].audience"],
    );
    let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
    assert_eq!(
        m.contributes.commands[0].effective_audience(),
        &[CommandAudience::Agent]
    );
    assert!(!m.contributes.commands[0].has_audience(CommandAudience::Ui));

    // Empty or duplicate audience is refused; unknown value or null is a schema error.
    for (bad, want) in [
        (json!([]), "commandAudience"),
        (json!(["agent", "agent"]), "commandAudience"),
        (json!(["human"]), "schema"),
        (Value::Null, "schema"),
    ] {
        let mut c = base_cmd();
        c["audience"] = bad.clone();
        let v = code_with_commands(
            json!([c]),
            json!([]),
            &["kind:commands", "field:commands[].audience"],
        );
        assert_eq!(
            reasons(check_with(&v, &cmd_files(), &ctx(SourceClass::Registry))),
            [want],
            "{bad}"
        );
    }
}

#[test]
fn ui_only_needs_read_only_no_net() {
    // Valid: read-only, no net permission.
    let mut c = base_cmd();
    c["writes"] = json!(false);
    c["audience"] = json!(["ui"]);
    let v = code_with_commands(
        json!([c.clone()]),
        json!([]),
        &["kind:commands", "field:commands[].audience"],
    );
    let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
    assert_eq!(
        m.contributes.commands[0].effective_audience(),
        &[CommandAudience::Ui]
    );
    // Decision 5: sole-source warning when no artifact or slot exposes data.
    let warns = ui_only_sole_warnings(&m);
    assert_eq!(warns.len(), 1);
    assert_eq!(warns[0].code, "uiOnlySole");
    assert_eq!(warns[0].details, json!({ "command": "tidy" }));

    // Refused: writes: true.
    let mut writer = c.clone();
    writer["writes"] = json!(true);
    let v = code_with_commands(
        json!([writer]),
        json!([{ "perm": "project:write" }]),
        &["kind:commands", "field:commands[].audience"],
    );
    let errs = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("uiOnlyCommand"));
    assert_eq!(errs[0].path(), Some("/contributes/commands/0/audience"));
    assert_eq!(errs[0].details["command"], json!("tidy"));

    // Refused: plugin holds `net` permission (even with writes: false).
    let v = code_with_commands(
        json!([c.clone()]),
        json!([{ "perm": "net", "origins": ["https://api.example.com"] }]),
        &["kind:commands", "field:commands[].audience"],
    );
    let errs = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("uiOnlyCommand"));
    assert_eq!(errs[0].path(), Some("/contributes/commands/0/audience"));

    // File commands (including `publish`) cannot declare `audience: ["ui"]`.
    let fc = json!({
        "name": "send",
        "title": "cmd.tidy",
        "direction": "publish",
        "accepts": ["video/mp4"],
        "args": { "type": "object", "additionalProperties": false },
        "audience": ["ui"]
    });
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "fileCommands": [fc] }),
    );
    let errs = check_with(
        &v,
        &cmd_files(),
        &consuming(&[ContributionKind::FileCommands]),
    )
    .unwrap_err();
    assert_eq!(errs[0].reason(), Some("schema"), "{errs:?}");
}

#[test]
fn category_and_icon_names_closed() {
    // Tables are non-empty, unique, lowercase kebab-case, and icons are marked preview.
    assert_eq!(ICONS_STABILITY, Stability::Preview);
    assert!(!HOST_ICONS.is_empty());
    assert!(!COMMAND_CATEGORIES.is_empty());
    assert_eq!(
        HOST_ICONS.iter().collect::<BTreeSet<_>>().len(),
        HOST_ICONS.len()
    );
    assert_eq!(
        COMMAND_CATEGORIES.iter().collect::<BTreeSet<_>>().len(),
        COMMAND_CATEGORIES.len()
    );
    assert!(is_host_icon("sparkles"));
    assert!(is_host_icon("check"));
    assert!(!is_host_icon("custom-not-in-host"));
    assert!(is_command_category("edit"));
    assert!(is_command_category("timeline"));
    assert!(!is_command_category("not-a-category"));

    // Valid category and icon accepted.
    let mut c = base_cmd();
    c["category"] = json!("timeline");
    c["icon"] = json!("scissors");
    let v = code_with_commands(
        json!([c]),
        json!([]),
        &[
            "kind:commands",
            "field:commands[].category",
            "field:commands[].icon",
        ],
    );
    let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
    assert_eq!(
        m.contributes.commands[0].category.as_deref(),
        Some("timeline")
    );
    assert_eq!(m.contributes.commands[0].icon.as_deref(), Some("scissors"));

    // Unknown category and unknown icon refused at their exact pointers.
    let mut bad = base_cmd();
    bad["category"] = json!("mystery");
    bad["icon"] = json!("unicorn-sparkle");
    let v = code_with_commands(
        json!([bad]),
        json!([]),
        &[
            "kind:commands",
            "field:commands[].category",
            "field:commands[].icon",
        ],
    );
    let errs = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap_err();
    let got: Vec<_> = errs
        .iter()
        .map(|e| (e.reason().unwrap_or(""), e.path().unwrap_or("")))
        .collect();
    assert_eq!(
        got,
        [
            ("commandCategory", "/contributes/commands/0/category"),
            ("iconUnknown", "/contributes/commands/0/icon"),
        ],
        "{errs:?}"
    );
}

#[test]
fn input_none_or_selection() {
    // Absent defaults to `none`.
    let v = code_with_commands(json!([base_cmd()]), json!([]), &["kind:commands"]);
    let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
    assert_eq!(m.contributes.commands[0].input, None);
    assert_eq!(
        m.contributes.commands[0].effective_input(),
        CommandInput::None
    );

    // Explicit `none` and `selection` accepted (`selection` requires at least one of `item`,
    // `range`, or `timeline` arguments per fc §3.8).
    let mut c_none = base_cmd();
    c_none["input"] = json!("none");
    let v = code_with_commands(
        json!([c_none]),
        json!([]),
        &["kind:commands", "field:commands[].input"],
    );
    let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
    assert_eq!(m.contributes.commands[0].input, Some(CommandInput::None));
    assert_eq!(
        m.contributes.commands[0].effective_input(),
        CommandInput::None
    );

    for arg in ["item", "range", "timeline"] {
        let mut c = base_cmd();
        c["input"] = json!("selection");
        c["args"] = json!({
            "type": "object",
            "properties": { arg: { "type": "string" } },
            "additionalProperties": false
        });
        let v = code_with_commands(
            json!([c]),
            json!([]),
            &["kind:commands", "field:commands[].input"],
        );
        let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
        assert_eq!(
            m.contributes.commands[0].input,
            Some(CommandInput::Selection)
        );
        assert_eq!(
            m.contributes.commands[0].effective_input(),
            CommandInput::Selection
        );
    }

    // `input: selection` with none of `item`, `range`, `timeline` is refused.
    for args in [
        json!({ "type": "object", "additionalProperties": false }),
        json!({
            "type": "object",
            "properties": { "gain": { "type": "number" } },
            "additionalProperties": false
        }),
    ] {
        let mut c = base_cmd();
        c["input"] = json!("selection");
        c["args"] = args.clone();
        let v = code_with_commands(
            json!([c]),
            json!([]),
            &["kind:commands", "field:commands[].input"],
        );
        let errs = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap_err();
        assert_eq!(errs.len(), 1, "{args}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("commandInput"), "{args}");
        assert_eq!(errs[0].path(), Some("/contributes/commands/0/input"));
    }

    // Anything else (including null) is a schema error.
    for bad in [json!("clip"), json!("file"), json!("all"), Value::Null] {
        let mut c = base_cmd();
        c["input"] = bad.clone();
        let v = code_with_commands(
            json!([c]),
            json!([]),
            &["kind:commands", "field:commands[].input"],
        );
        assert_eq!(
            reasons(check_with(&v, &cmd_files(), &ctx(SourceClass::Registry))),
            ["schema"],
            "{bad}"
        );
    }
}

#[test]
fn new_fields_need_ids() {
    let host = host_features();
    for f in [
        COMMAND_AUDIENCE,
        COMMAND_CATEGORY,
        COMMAND_ICON,
        COMMAND_INPUT,
        UI_SURFACE_REVEALABLE,
    ] {
        assert!(host.contains(&f.id()), "{f:?} missing from HOST_FEATURES");
        assert!(
            DERIVED_FIELDS.contains(&f),
            "{f:?} missing from DERIVED_FIELDS"
        );
    }

    // Each of the 4 command fields requires its own `field:` id.
    for (field, val, id) in [
        (
            "audience",
            json!(["agent", "ui"]),
            "field:commands[].audience",
        ),
        ("category", json!("edit"), "field:commands[].category"),
        ("icon", json!("sparkles"), "field:commands[].icon"),
        ("input", json!("selection"), "field:commands[].input"),
    ] {
        let mut c = base_cmd();
        if field == "input" {
            c["args"] = json!({
                "type": "object",
                "properties": { "item": { "type": "string" } },
                "additionalProperties": false
            });
        }
        c[field] = val;
        // Missing from `requires` -> featureUndeclared.
        let v = code_with_commands(json!([c.clone()]), json!([]), &["kind:commands"]);
        let errs = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap_err();
        assert_eq!(errs.len(), 1, "{field}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("featureUndeclared"), "{field}");
        assert_eq!(errs[0].details["features"], json!([id]), "{field}");

        // Legacy manifest (no `requires`) -> featureUndeclared.
        let legacy = remove(v.clone(), "/requires");
        let errs = check_with(&legacy, &cmd_files(), &ctx(SourceClass::Registry)).unwrap_err();
        assert!(
            errs.iter().any(|e| {
                e.reason() == Some("featureUndeclared") && e.details["features"] == json!([id])
            }),
            "{field}: {errs:?}"
        );

        // Host lacking the id -> PLUGIN_HOST_API {missing}.
        let with_req = code_with_commands(json!([c]), json!([]), &["kind:commands", id]);
        let mut older = ctx(SourceClass::Registry);
        older
            .features
            .remove(&fin_plugin_api::FeatureId::parse(id).unwrap());
        let errs = check_with(&with_req, &cmd_files(), &older).unwrap_err();
        assert_eq!(errs[0].code, "PLUGIN_HOST_API", "{field}: {errs:?}");
        assert_eq!(errs[0].details["missing"], json!([id]), "{field}");
    }

    // `revealable` on a pane requires `field:ui.surfaces[].revealable`.
    let pane = json!({
        "id": "looks",
        "title": "pane.looks",
        "revealable": true,
        "tree": [{ "type": "empty", "text": { "key": "pane.empty" } }]
    });
    let ui_ctx = consuming(&[ContributionKind::UiSurfaces, ContributionKind::UiPanels]);
    let mut v = set(
        fixture("content-pack"),
        "/contributes/ui",
        json!({ "surfaces": { "panes": [pane] } }),
    );
    v = set(v, "/preview", json!(["ui.surfaces"]));
    v = set(
        v,
        "/requires",
        json!([
            "kind:fontCatalogs",
            "kind:captionStyles",
            "kind:ui.surfaces",
            "field:preview"
        ]),
    );
    let errs = check_with(&v, &cmd_files(), &ui_ctx).unwrap_err();
    assert_eq!(reasons(Err(errs.clone())), ["featureUndeclared"]);
    assert_eq!(
        errs[0].details["features"],
        json!(["field:ui.surfaces[].revealable"])
    );
    // With the id: passes, and `is_revealable()` is true.
    let v_ok = set(
        v,
        "/requires",
        json!([
            "kind:fontCatalogs",
            "kind:captionStyles",
            "kind:ui.surfaces",
            "field:preview",
            "field:ui.surfaces[].revealable"
        ]),
    );
    let m = check_with(&v_ok, &cmd_files(), &ui_ctx).unwrap();
    let panes = m
        .contributes
        .ui
        .as_ref()
        .unwrap()
        .surfaces
        .as_ref()
        .unwrap()
        .panes
        .as_ref()
        .unwrap();
    assert!(panes[0].is_revealable());

    // `revealable` on a panel also requires `field:ui.surfaces[].revealable` and must be bool.
    let mut vp = set(
        fixture("content-pack"),
        "/contributes/ui",
        json!({ "panels": [{
            "id": "picker", "title": "pane.looks", "entry": "ui/picker.html", "zones": ["right"],
            "revealable": true
        }] }),
    );
    vp = set(vp, "/preview", json!(["ui.panels"]));
    vp = set(
        vp,
        "/requires",
        json!([
            "kind:fontCatalogs",
            "kind:captionStyles",
            "kind:ui.panels",
            "field:preview"
        ]),
    );
    let errs = check_with(&vp, &cmd_files(), &ui_ctx).unwrap_err();
    assert_eq!(reasons(Err(errs.clone())), ["featureUndeclared"]);
    assert_eq!(
        errs[0].details["features"],
        json!(["field:ui.surfaces[].revealable"])
    );
    let vp_ok = set(
        vp,
        "/requires",
        json!([
            "kind:fontCatalogs",
            "kind:captionStyles",
            "kind:ui.panels",
            "field:preview",
            "field:ui.surfaces[].revealable"
        ]),
    );
    assert!(check_with(&vp_ok, &cmd_files(), &ui_ctx).is_ok());
    let vp_bad = set(vp_ok, "/contributes/ui/panels/0/revealable", json!("yes"));
    assert_eq!(
        reasons(check_with(&vp_bad, &cmd_files(), &ui_ctx)),
        ["schema"]
    );

    // `revealable` on a statusItem is refused (panes and panels only).
    let bad_status = set(
        fixture("content-pack"),
        "/contributes/ui",
        json!({
            "surfaces": {
                "statusItems": [{ "id": "st", "label": "pane.looks", "revealable": true }]
            }
        }),
    );
    assert_eq!(
        reasons(check_with(&bad_status, &cmd_files(), &ui_ctx)),
        ["schema"]
    );
}

#[test]
fn ui_only_sole_heuristic_checks_agent_read_sources() {
    let ui_cmd = || {
        let mut c = base_cmd();
        c["writes"] = json!(false);
        c["audience"] = json!(["ui"]);
        c
    };

    // Only a `ui`-only command + a writing agent command -> still warns `uiOnlySole` (no read
    // source for agents).
    let mut writer = base_cmd();
    writer["name"] = json!("apply");
    writer["writes"] = json!(true);
    let v = code_with_commands(
        json!([ui_cmd(), writer]),
        json!([{ "perm": "project:write" }]),
        &["kind:commands", "field:commands[].audience"],
    );
    let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
    let warns = ui_only_sole_warnings(&m);
    assert_eq!(warns.len(), 1, "{warns:?}");
    assert_eq!(warns[0].code, "uiOnlySole");
    assert_eq!(warns[0].details, json!({ "command": "tidy" }));

    // A `ui`-only command alongside an agent-callable read command -> no `uiOnlySole` warning.
    let mut reader = base_cmd();
    reader["name"] = json!("inspect");
    reader["title"] = json!("cmd.inspect");
    reader["writes"] = json!(false);
    let v = code_with_commands(
        json!([ui_cmd(), reader]),
        json!([]),
        &["kind:commands", "field:commands[].audience"],
    );
    let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
    assert!(ui_only_sole_warnings(&m).is_empty());

    // A `ui`-only command in a plugin with an analyzer -> no `uiOnlySole` warning.
    let mut v = code_with_commands(
        json!([ui_cmd()]),
        json!([{ "perm": "media:read" }]),
        &[
            "kind:commands",
            "kind:analyzers",
            "field:commands[].audience",
        ],
    );
    v["contributes"]["analyzers"] = json!([{
        "id": "scenes",
        "version": "1.0.0",
        "artifact": "transcript",
        "kv": 1,
        "inputs": { "type": "audio", "rate": 16000, "channels": 1 },
        "params": { "type": "object", "additionalProperties": false },
        "appliesTo": { "media": ["audio"] },
        "resources": { "memoryMiB": 256, "threads": 1 }
    }]);
    let m = check_with(&v, &cmd_files(), &ctx(SourceClass::Registry)).unwrap();
    assert!(ui_only_sole_warnings(&m).is_empty());
}
