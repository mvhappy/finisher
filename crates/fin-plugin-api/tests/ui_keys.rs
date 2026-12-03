//! Menus, keybindings, keymaps, chords, reserved chords and trust actions (plan 8K Task 5;
//! first-class spec §3.8, §5.5, §5.16).

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::features::Feature;
use fin_plugin_api::manifest::ui::chords::{
    CHORD_KEYS, CHORD_MODIFIERS, Chord, PANEL_ESCAPE_CHORD, RESERVED_CHORDS, TRUST_ACTIONS,
    is_reserved, is_trust_action,
};
use fin_plugin_api::manifest::ui::keys::{
    MAX_KEYMAP_EXTENDS_DEPTH, MAX_KEYMAPS, MENU_LOCATIONS, TOOLBAR_ZONES, is_menu_where,
};
use fin_plugin_api::validate::MAX_MANIFEST_BYTES;
use fin_plugin_api::{
    ContributionKind, LOCAL_SERVER_PACK, LOCAL_USER_PACK, SourceClass, ValidateCtx,
};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, reasons, set};

fn consuming(kinds: &[ContributionKind]) -> ValidateCtx<'static> {
    let mut c = ctx(SourceClass::Registry);
    c.features
        .extend(kinds.iter().map(|k| Feature::Kind(*k).id()));
    c
}

fn ui_ctx() -> ValidateCtx<'static> {
    consuming(&[
        ContributionKind::UiMenus,
        ContributionKind::UiKeybindings,
        ContributionKind::UiKeymaps,
    ])
}

fn files() -> MemFiles {
    MemFiles::full().with(
        "i18n/en.json",
        br#"{
            "style.boldPop": "Bold pop",
            "cmd.tidy": "Tidy",
            "cmd.hidden": "Hidden",
            "keymap.premiere": "Premiere keys",
            "keymap.capcut": "CapCut keys",
            "keymap.third": "Third keys"
        }"#,
    )
}

fn code_with_ui(ui: Value, preview: &[&str], extra_requires: &[&str]) -> Value {
    let cmd = json!({
        "name": "tidy",
        "title": "cmd.tidy",
        "args": {
            "type": "object",
            "properties": {
                "ids": { "type": "array", "items": { "type": "string" } },
                "projectId": { "type": "string" },
                "branchId": { "type": "string" },
                "pos": { "type": "number" }
            },
            "additionalProperties": false
        }
    });
    let mut reqs: Vec<String> = vec!["kind:commands".into(), "field:preview".into()];
    reqs.extend(preview.iter().map(|k| format!("kind:{k}")));
    reqs.extend(extra_requires.iter().map(|s| (*s).to_string()));
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "commands": [cmd], "ui": ui }),
    );
    let v = set(v, "/messages", json!("i18n"));
    let v = set(v, "/locales", json!(["en"]));
    let v = set(v, "/preview", json!(preview));
    set(v, "/requires", json!(reqs))
}

fn content_with_ui(ui: Value, preview: &[&str]) -> Value {
    let mut reqs: Vec<String> = vec![
        "kind:fontCatalogs".into(),
        "kind:captionStyles".into(),
        "field:preview".into(),
    ];
    reqs.extend(preview.iter().map(|k| format!("kind:{k}")));
    let v = set(fixture("content-pack"), "/contributes/ui", ui);
    let v = set(v, "/preview", json!(preview));
    set(v, "/requires", json!(reqs))
}

#[test]
fn menu_where_closed() {
    // Every fixed location and toolbar zone parses and validates.
    for loc in MENU_LOCATIONS {
        assert!(is_menu_where(loc), "{loc}");
    }
    for zone in TOOLBAR_ZONES {
        assert!(is_menu_where(&format!("toolbar:{zone}")), "{zone}");
    }
    let mut entries = Vec::new();
    for loc in [
        "palette",
        "context:item",
        "context:asset",
        "context:track",
        "context:timeline",
        "context:branch",
        "toolbar:main",
        "toolbar:timeline",
        "toolbar:preview",
        "toolbar:inspector",
        "toolbar:transport",
    ] {
        entries.push(json!({ "command": "tidy", "where": loc }));
    }
    let v = code_with_ui(json!({ "menus": entries }), &["ui.menus"], &[]);
    assert!(check_with(&v, &files(), &ui_ctx()).is_ok());

    // Unknown locations and toolbar zones are refused.
    for bad in [
        "context:unknown",
        "toolbar:floating",
        "toolbar:",
        "menubar",
        "sidebar",
        "",
    ] {
        assert!(!is_menu_where(bad), "{bad}");
        let v = code_with_ui(
            json!({ "menus": [{ "command": "tidy", "where": bad }] }),
            &["ui.menus"],
            &[],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "{bad}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("menuWhere"), "{bad}");
        assert_eq!(errs[0].path(), Some("/contributes/ui/menus/0/where"));
    }
}

#[test]
fn menu_names_own_command_or_action() {
    // Own command (bare or qualified with own id) and shell action are accepted.
    let v = code_with_ui(
        json!({
            "menus": [
                { "command": "tidy", "where": "palette" },
                { "command": "plugin:@acme/glue/tidy", "where": "context:item" },
                { "action": "timeline.clip.split", "where": "context:item" }
            ]
        }),
        &["ui.menus"],
        &[],
    );
    assert!(check_with(&v, &files(), &ui_ctx()).is_ok());

    // Another plugin's command is refused as `foreignCommand`.
    let v = code_with_ui(
        json!({
            "menus": [{ "command": "plugin:@other/pack/delete", "where": "context:item" }]
        }),
        &["ui.menus"],
        &[],
    );
    let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("foreignCommand"));
    assert_eq!(errs[0].path(), Some("/contributes/ui/menus/0/command"));

    // Unknown bare own command is `commandUnknown`.
    let v = code_with_ui(
        json!({ "menus": [{ "command": "nope", "where": "palette" }] }),
        &["ui.menus"],
        &[],
    );
    let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
    assert_eq!(errs[0].reason(), Some("commandUnknown"));

    // Both or neither `command`/`action` is `menuTarget`.
    for entry in [
        json!({ "where": "palette" }),
        json!({ "command": "tidy", "action": "transport.play", "where": "palette" }),
    ] {
        let v = code_with_ui(json!({ "menus": [entry.clone()] }), &["ui.menus"], &[]);
        assert_eq!(
            reasons(check_with(&v, &files(), &ui_ctx())),
            ["menuTarget"],
            "{entry}"
        );
    }

    // A menu entry cannot override a title, label or icon.
    for extra in ["label", "title", "icon"] {
        let v = code_with_ui(
            json!({
                "menus": [{ "action": "timeline.clip.split", "where": "context:item", extra: "Preview" }]
            }),
            &["ui.menus"],
            &[],
        );
        assert_eq!(
            reasons(check_with(&v, &files(), &ui_ctx())),
            ["schema"],
            "{extra}"
        );
    }
}

#[test]
fn menu_args_bind_ids_only() {
    // Id-only host-context paths bind cleanly to declared command arguments.
    let v = code_with_ui(
        json!({
            "menus": [{
                "command": "tidy",
                "where": "context:item",
                "args": {
                    "ids": { "context": "selection.ids" },
                    "projectId": { "context": "project.id" },
                    "branchId": { "context": "branch.id" }
                }
            }]
        }),
        &["ui.menus"],
        &[],
    );
    assert!(check_with(&v, &files(), &ui_ctx()).is_ok());

    // Non-id host-context paths, state bindings, and item bindings are refused.
    for (arg_name, bind, want) in [
        ("pos", json!({ "context": "playhead" }), "menuArgIdsOnly"),
        (
            "pos",
            json!({ "context": "selection.count" }),
            "menuArgIdsOnly",
        ),
        (
            "ids",
            json!({ "context": "selection.kinds" }),
            "menuArgIdsOnly",
        ),
        (
            "pos",
            json!({ "context": "settings.gain" }),
            "menuArgIdsOnly",
        ),
        (
            "pos",
            json!({ "context": "slot.@acme/tools:grade/gain" }),
            "menuArgIdsOnly",
        ),
        ("pos", json!({ "state": "/x" }), "menuArgIdsOnly"),
        ("pos", json!({ "item": "/x" }), "menuArgIdsOnly"),
        ("pos", json!({ "live": "transport.time" }), "liveSource"),
        ("pos", json!({ "context": "transport.time" }), "liveSource"),
        (
            "pos",
            json!({ "context": "nonexistent.path" }),
            "contextPath",
        ),
    ] {
        let v = code_with_ui(
            json!({
                "menus": [{
                    "command": "tidy",
                    "where": "context:item",
                    "args": { arg_name: bind.clone() }
                }]
            }),
            &["ui.menus"],
            &[],
        );
        assert_eq!(
            reasons(check_with(&v, &files(), &ui_ctx())),
            [want],
            "{bind}"
        );
    }

    // Unknown arg name refused as `argUnknown`.
    let v = code_with_ui(
        json!({
            "menus": [{
                "command": "tidy",
                "where": "context:item",
                "args": { "missing": { "context": "project.id" } }
            }]
        }),
        &["ui.menus"],
        &[],
    );
    assert_eq!(reasons(check_with(&v, &files(), &ui_ctx())), ["argUnknown"]);

    // Shell actions take no bound args.
    let v = code_with_ui(
        json!({
            "menus": [{
                "action": "timeline.clip.split",
                "where": "context:item",
                "args": { "ids": { "context": "selection.ids" } }
            }]
        }),
        &["ui.menus"],
        &[],
    );
    assert_eq!(
        reasons(check_with(&v, &files(), &ui_ctx())),
        ["menuActionArgs"]
    );
}

#[test]
fn chord_grammar_rejects_key_names_outside_table() {
    // Tables have no duplicates and every reserved chord parses canonically.
    assert_eq!(
        CHORD_MODIFIERS.iter().collect::<BTreeSet<_>>().len(),
        CHORD_MODIFIERS.len()
    );
    assert_eq!(
        CHORD_KEYS.iter().collect::<BTreeSet<_>>().len(),
        CHORD_KEYS.len()
    );
    assert!(RESERVED_CHORDS.contains(&PANEL_ESCAPE_CHORD));
    for r in RESERVED_CHORDS {
        let parsed = Chord::parse(r).unwrap_or_else(|e| panic!("{r}: {e:?}"));
        assert_eq!(parsed.canonical(), *r, "reserved chord not canonical: {r}");
    }

    // Valid chords parse and canonicalise modifier order.
    for (raw, canon) in [
        ("mod+shift+k", "mod+shift+k"),
        ("shift+mod+k", "mod+shift+k"),
        ("alt+shift+mod+f5", "mod+shift+alt+f5"),
        ("space", "space"),
        ("j", "j"),
        ("bracketleft", "bracketleft"),
    ] {
        let parsed = Chord::parse(raw).unwrap_or_else(|e| panic!("{raw}: {e:?}"));
        assert_eq!(parsed.canonical(), canon, "{raw}");
    }

    // Rejected chords: platform-specific modifiers, unknown keys, uppercase, dupes, malformed.
    for bad in [
        "",
        "mod",
        "mod+",
        "+k",
        "mod++k",
        "mod+mod+k",
        "ctrl+k",
        "control+k",
        "cmd+k",
        "command+k",
        "meta+k",
        "option+k",
        "opt+k",
        "super+k",
        "win+k",
        "Mod+k",
        "mod+K",
        "mod+esc",
        "mod+return",
        "mod+del",
        "mod+foo",
        "mod+mouse1",
        "mod+click",
        "a+b",
        "mod + k",
        "mod+k mod+c",
        "f13",
    ] {
        assert!(Chord::parse(bad).is_err(), "should reject {bad:?}");
        let v = code_with_ui(
            json!({
                "keybindings": [{ "chord": bad, "command": "tidy" }]
            }),
            &["ui.keybindings"],
            &[],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "{bad}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("chord"), "{bad}");
        assert_eq!(errs[0].path(), Some("/contributes/ui/keybindings/0/chord"));
    }
}

#[test]
fn keybinding_on_reserved_chord_refused_for_plugins() {
    assert_eq!(PANEL_ESCAPE_CHORD, "escape");
    assert_eq!(RESERVED_CHORDS.len(), 22);
    for expected in [
        "escape",
        "mod+shift+p",
        "mod+comma",
        "mod+q",
        "mod+w",
        "mod+shift+i",
        "mod+alt+i",
        "mod+tab",
        "mod+shift+tab",
        "alt+tab",
        "shift+alt+tab",
        "alt+f4",
        "alt+space",
        "mod+space",
        "mod+escape",
        "mod+shift+escape",
        "alt+escape",
        "mod+alt+escape",
        "mod+alt+delete",
        "mod+shift+3",
        "mod+shift+4",
        "mod+shift+5",
    ] {
        assert!(
            RESERVED_CHORDS.contains(&expected),
            "missing reserved chord {expected}"
        );
    }

    for reserved in RESERVED_CHORDS {
        let c = Chord::parse(reserved).unwrap();
        assert!(is_reserved(&c), "{reserved}");
        let v = code_with_ui(
            json!({
                "keybindings": [{ "chord": reserved, "command": "tidy" }]
            }),
            &["ui.keybindings"],
            &[],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "{reserved}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("reservedChord"), "{reserved}");
        assert_eq!(errs[0].path(), Some("/contributes/ui/keybindings/0/chord"));
    }

    // Reserved chords stay refused for bundled plugins too (the shell binds them in its own key table).
    let mut bundled_ctx = ctx(SourceClass::Bundled);
    bundled_ctx
        .features
        .insert(Feature::Kind(ContributionKind::UiKeybindings).id());
    for reserved in ["escape", "mod+escape"] {
        let v = code_with_ui(
            json!({ "keybindings": [{ "chord": reserved, "command": "tidy" }] }),
            &["ui.keybindings"],
            &[],
        );
        assert_eq!(
            reasons(check_with(&v, &files(), &bundled_ctx)),
            ["reservedChord"],
            "bundled {reserved}"
        );
    }

    // App-menu conventions removed from the reserved table validate in a keybinding.
    for freed in ["mod+h", "mod+m", "mod+r", "mod+shift+r", "f12"] {
        let c = Chord::parse(freed).unwrap();
        assert!(!is_reserved(&c), "{freed} should not be reserved");
        let v = code_with_ui(
            json!({ "keybindings": [{ "chord": freed, "command": "tidy" }] }),
            &["ui.keybindings"],
            &[],
        );
        assert!(check_with(&v, &files(), &ui_ctx()).is_ok(), "{freed}");
    }

    // Non-canonical modifier order cannot bypass the reserved table.
    for non_canon in ["shift+mod+p", "alt+shift+tab", "alt+mod+delete"] {
        let v = code_with_ui(
            json!({
                "keybindings": [{ "chord": non_canon, "command": "tidy" }]
            }),
            &["ui.keybindings"],
            &[],
        );
        assert_eq!(
            reasons(check_with(&v, &files(), &ui_ctx())),
            ["reservedChord"],
            "{non_canon}"
        );
    }

    // A free/non-reserved chord passes.
    let v = code_with_ui(
        json!({
            "keybindings": [{ "chord": "mod+shift+k", "command": "tidy" }]
        }),
        &["ui.keybindings"],
        &[],
    );
    assert!(check_with(&v, &files(), &ui_ctx()).is_ok());

    // Foreign `plugin:` command is refused in `ui.keybindings` (keymap-only, fc §5.5, Decision U10).
    let v = code_with_ui(
        json!({
            "keybindings": [{ "chord": "mod+shift+k", "command": "plugin:@other/pack/tidy" }]
        }),
        &["ui.keybindings"],
        &[],
    );
    let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("foreignCommand"));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/ui/keybindings/0/command")
    );
}

#[test]
fn trust_actions_unbindable() {
    assert!(!TRUST_ACTIONS.is_empty());
    assert_eq!(
        TRUST_ACTIONS.iter().collect::<BTreeSet<_>>().len(),
        TRUST_ACTIONS.len()
    );
    for act in TRUST_ACTIONS {
        assert!(is_trust_action(act), "{act}");

        // Refused in `ui.keybindings`.
        let v = code_with_ui(
            json!({ "keybindings": [{ "chord": "mod+shift+y", "action": act }] }),
            &["ui.keybindings"],
            &[],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "keybindings {act}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("trustActionUnbindable"), "{act}");
        assert_eq!(errs[0].path(), Some("/contributes/ui/keybindings/0/action"));

        // Refused in `ui.keymaps`.
        let v = content_with_ui(
            json!({
                "keymaps": [{
                    "name": "premiere",
                    "title": "keymap.premiere",
                    "bindings": [{ "chord": "mod+shift+y", "action": act }]
                }]
            }),
            &["ui.keymaps"],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "keymaps {act}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("trustActionUnbindable"), "{act}");
        assert_eq!(
            errs[0].path(),
            Some("/contributes/ui/keymaps/0/bindings/0/action")
        );

        // Refused in `ui.menus`.
        let v = code_with_ui(
            json!({ "menus": [{ "action": act, "where": "palette" }] }),
            &["ui.menus"],
            &[],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "menus {act}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("trustActionUnbindable"), "{act}");
    }
}

#[test]
fn keymap_validation_accepts_taken_chords_not_reserved() {
    // Manifest validation only (runtime precedence over the default keymap is 8K Task 11's
    // resolver): a content-pack keymap may name standard taken chords (`space`, `mod+z`, `mod+s`,
    // `j`), the four app-menu chords kept free for selected keymaps in fc §5.5 (`mod+h`, `mod+m`,
    // `mod+r`, `f12`), and another plugin's command by qualified id (checked at use, fc §5.5).
    let v = content_with_ui(
        json!({
            "keymaps": [{
                "name": "premiere",
                "title": "keymap.premiere",
                "extends": "default",
                "bindings": [
                    { "chord": "space", "action": "transport.play" },
                    { "chord": "mod+z", "action": "edit.undo" },
                    { "chord": "mod+s", "action": "project.save" },
                    { "chord": "j", "action": "transport.shuttleBack" },
                    { "chord": "mod+h", "action": "view.toggleHandles" },
                    { "chord": "mod+m", "action": "timeline.marker.add" },
                    { "chord": "mod+r", "action": "timeline.clip.speed" },
                    { "chord": "f12", "action": "timeline.clip.overwrite" },
                    { "chord": "mod+shift+k", "command": "plugin:@other/pack/tidy" }
                ]
            }]
        }),
        &["ui.keymaps"],
    );
    assert!(check_with(&v, &files(), &ui_ctx()).is_ok());

    // Reserved chords are still refused inside a keymap.
    for reserved in [
        PANEL_ESCAPE_CHORD,
        "mod+escape",
        "mod+q",
        "mod+shift+p",
        "alt+f4",
    ] {
        let v = content_with_ui(
            json!({
                "keymaps": [{
                    "name": "premiere",
                    "title": "keymap.premiere",
                    "bindings": [{ "chord": reserved, "action": "transport.play" }]
                }]
            }),
            &["ui.keymaps"],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "{reserved}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("reservedChord"), "{reserved}");
        assert_eq!(
            errs[0].path(),
            Some("/contributes/ui/keymaps/0/bindings/0/chord")
        );
    }

    // Duplicate keymap names and missing `en` title keys are caught.
    let v = content_with_ui(
        json!({
            "keymaps": [
                { "name": "premiere", "title": "keymap.premiere", "bindings": [] },
                { "name": "premiere", "title": "keymap.missing", "bindings": [] }
            ]
        }),
        &["ui.keymaps"],
    );
    let r = reasons(check_with(&v, &files(), &ui_ctx()));
    assert!(r.contains(&"duplicateKeymap".to_string()), "{r:?}");
    assert!(r.contains(&"messageKeyMissing".to_string()), "{r:?}");
}

#[test]
fn binding_carries_no_label() {
    for extra in ["label", "title", "icon"] {
        let v = code_with_ui(
            json!({
                "keybindings": [{ "chord": "mod+shift+k", "command": "tidy", extra: "Preview" }]
            }),
            &["ui.keybindings"],
            &[],
        );
        assert_eq!(
            reasons(check_with(&v, &files(), &ui_ctx())),
            ["schema"],
            "keybinding with {extra}"
        );

        let v = content_with_ui(
            json!({
                "keymaps": [{
                    "name": "premiere",
                    "title": "keymap.premiere",
                    "bindings": [{ "chord": "space", "action": "transport.play", extra: "Play" }]
                }]
            }),
            &["ui.keymaps"],
        );
        assert_eq!(
            reasons(check_with(&v, &files(), &ui_ctx())),
            ["schema"],
            "keymap binding with {extra}"
        );
    }
}

#[test]
fn trust_namespace_refused_case_sensitively() {
    // Whole `trust` namespace (`trust` and `trust.*`) is unbindable, not only the seeded list.
    for act in ["trust", "trust.approve.all", "trust.approveAll"] {
        assert!(is_trust_action(act), "{act}");
        let v = code_with_ui(
            json!({ "keybindings": [{ "chord": "mod+shift+y", "action": act }] }),
            &["ui.keybindings"],
            &[],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "keybindings {act}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("trustActionUnbindable"), "{act}");
        assert_eq!(errs[0].path(), Some("/contributes/ui/keybindings/0/action"));

        let v = code_with_ui(
            json!({ "menus": [{ "action": act, "where": "palette" }] }),
            &["ui.menus"],
            &[],
        );
        assert_eq!(
            reasons(check_with(&v, &files(), &ui_ctx())),
            ["trustActionUnbindable"],
            "menus {act}"
        );
    }

    // Uppercase-leading segments fail the dotted action id grammar (`actionId`).
    for bad_id in ["Trust.approve", "TRUST.approve", "trust.Approve"] {
        let v = code_with_ui(
            json!({ "keybindings": [{ "chord": "mod+shift+y", "action": bad_id }] }),
            &["ui.keybindings"],
            &[],
        );
        assert_eq!(
            reasons(check_with(&v, &files(), &ui_ctx())),
            ["actionId"],
            "{bad_id}"
        );
    }

    // Case-sensitive namespace match: valid dotted ids outside `trust` / `trust.*` pass.
    for ok_id in ["tRust.approve", "trustApprove.all"] {
        assert!(!is_trust_action(ok_id), "{ok_id}");
        let v = code_with_ui(
            json!({ "keybindings": [{ "chord": "mod+shift+y", "action": ok_id }] }),
            &["ui.keybindings"],
            &[],
        );
        assert!(check_with(&v, &files(), &ui_ctx()).is_ok(), "{ok_id}");
    }
}

#[test]
fn agent_only_command_refused_in_menus_and_keybindings() {
    let make = |ui: Value, preview: &[&str]| {
        let cmds = json!([
            {
                "name": "hidden",
                "title": "cmd.hidden",
                "args": { "type": "object", "additionalProperties": false },
                "writes": true,
                "audience": ["agent"]
            },
            {
                "name": "tidy",
                "title": "cmd.tidy",
                "args": { "type": "object", "additionalProperties": false },
                "writes": false,
                "audience": ["ui"]
            }
        ]);
        let mut reqs: Vec<String> = vec![
            "kind:commands".into(),
            "field:commands[].audience".into(),
            "field:preview".into(),
        ];
        reqs.extend(preview.iter().map(|k| format!("kind:{k}")));
        let v = set(
            fixture("code-node"),
            "/contributes",
            json!({ "commands": cmds, "ui": ui }),
        );
        let v = set(v, "/permissions", json!([{ "perm": "project:write" }]));
        let v = set(v, "/messages", json!("i18n"));
        let v = set(v, "/locales", json!(["en"]));
        let v = set(v, "/preview", json!(preview));
        set(v, "/requires", json!(reqs))
    };

    // Refused in `ui.menus` (bare and qualified).
    for cmd_ref in ["hidden", "plugin:@acme/glue/hidden"] {
        let v = make(
            json!({ "menus": [{ "command": cmd_ref, "where": "palette" }] }),
            &["ui.menus"],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "menu {cmd_ref}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("agentOnlyCommand"));
        assert_eq!(errs[0].path(), Some("/contributes/ui/menus/0/command"));
        assert_eq!(errs[0].details["command"], json!("hidden"));
    }

    // Refused in `ui.keybindings` (bare and qualified).
    for cmd_ref in ["hidden", "plugin:@acme/glue/hidden"] {
        let v = make(
            json!({ "keybindings": [{ "chord": "mod+shift+k", "command": cmd_ref }] }),
            &["ui.keybindings"],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "keybinding {cmd_ref}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("agentOnlyCommand"));
        assert_eq!(
            errs[0].path(),
            Some("/contributes/ui/keybindings/0/command")
        );
        assert_eq!(errs[0].details["command"], json!("hidden"));
    }

    // Refused in `ui.keymaps` when binding own `agent`-only command.
    for cmd_ref in ["hidden", "plugin:@acme/glue/hidden"] {
        let v = make(
            json!({
                "keymaps": [{
                    "name": "premiere",
                    "title": "keymap.premiere",
                    "bindings": [{ "chord": "mod+shift+k", "command": cmd_ref }]
                }]
            }),
            &["ui.keymaps"],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "keymap {cmd_ref}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("agentOnlyCommand"));
        assert_eq!(
            errs[0].path(),
            Some("/contributes/ui/keymaps/0/bindings/0/command")
        );
    }

    // A `ui`-only command is accepted in menus and keybindings.
    let v = make(
        json!({
            "menus": [{ "command": "tidy", "where": "palette" }],
            "keybindings": [{ "chord": "mod+shift+k", "command": "tidy" }]
        }),
        &["ui.menus", "ui.keybindings"],
    );
    assert!(check_with(&v, &files(), &ui_ctx()).is_ok());
}

#[test]
fn duplicate_chords_refused_within_pack() {
    // Two `ui.keybindings` on the same canonical chord without `when` -> refused.
    let v = code_with_ui(
        json!({
            "keybindings": [
                { "chord": "mod+shift+k", "command": "tidy" },
                { "chord": "shift+mod+k", "action": "transport.play" }
            ]
        }),
        &["ui.keybindings"],
        &[],
    );
    let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("duplicateKeybinding"));
    assert_eq!(errs[0].path(), Some("/contributes/ui/keybindings/1/chord"));
    assert_eq!(errs[0].details["chord"], json!("mod+shift+k"));

    // Same chord with the same `when` -> refused.
    let cond = json!({ "gt": [{ "path": "selection.count" }, 0] });
    let v = code_with_ui(
        json!({
            "keybindings": [
                { "chord": "mod+shift+k", "command": "tidy", "when": cond.clone() },
                { "chord": "mod+shift+k", "action": "transport.play", "when": cond.clone() }
            ]
        }),
        &["ui.keybindings"],
        &[],
    );
    assert_eq!(
        reasons(check_with(&v, &files(), &ui_ctx())),
        ["duplicateKeybinding"]
    );

    // Same chord with different `when` (or one conditioned, one unconditioned) -> allowed.
    let v = code_with_ui(
        json!({
            "keybindings": [
                { "chord": "mod+shift+k", "command": "tidy" },
                { "chord": "mod+shift+k", "action": "transport.play", "when": cond.clone() },
                {
                    "chord": "mod+shift+k",
                    "action": "timeline.clip.split",
                    "when": { "eq": [{ "path": "selection.count" }, 0] }
                }
            ]
        }),
        &["ui.keybindings"],
        &[],
    );
    assert!(check_with(&v, &files(), &ui_ctx()).is_ok());

    // Two bindings inside one keymap on the same chord with same `when` -> refused.
    let v = content_with_ui(
        json!({
            "keymaps": [{
                "name": "premiere",
                "title": "keymap.premiere",
                "bindings": [
                    { "chord": "space", "action": "transport.play" },
                    { "chord": "space", "action": "transport.pause" }
                ]
            }]
        }),
        &["ui.keymaps"],
    );
    let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("duplicateKeybinding"));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/ui/keymaps/0/bindings/1/chord")
    );

    // Same chord across two distinct keymaps -> allowed.
    let v = content_with_ui(
        json!({
            "keymaps": [
                {
                    "name": "premiere",
                    "title": "keymap.premiere",
                    "bindings": [{ "chord": "space", "action": "transport.play" }]
                },
                {
                    "name": "capcut",
                    "title": "keymap.capcut",
                    "bindings": [{ "chord": "space", "action": "transport.toggle" }]
                }
            ]
        }),
        &["ui.keymaps"],
    );
    assert!(check_with(&v, &files(), &ui_ctx()).is_ok());
}

#[test]
fn keymap_extends_cycles_refused() {
    // Self-extension (qualified and bare).
    for ext in ["@acme/caption-pack:premiere", "premiere"] {
        let v = content_with_ui(
            json!({
                "keymaps": [{
                    "name": "premiere",
                    "title": "keymap.premiere",
                    "extends": ext,
                    "bindings": []
                }]
            }),
            &["ui.keymaps"],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "{ext}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("keymapExtendsCycle"), "{ext}");
        assert_eq!(errs[0].path(), Some("/contributes/ui/keymaps/0/extends"));
    }

    // Direct 2-cycle within the pack.
    let v = content_with_ui(
        json!({
            "keymaps": [
                {
                    "name": "premiere",
                    "title": "keymap.premiere",
                    "extends": "@acme/caption-pack:capcut",
                    "bindings": []
                },
                {
                    "name": "capcut",
                    "title": "keymap.capcut",
                    "extends": "@acme/caption-pack:premiere",
                    "bindings": []
                }
            ]
        }),
        &["ui.keymaps"],
    );
    let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert!(
        errs.iter()
            .all(|e| e.reason() == Some("keymapExtendsCycle"))
    );

    // Indirect 3-cycle within the pack.
    let v = content_with_ui(
        json!({
            "keymaps": [
                {
                    "name": "premiere",
                    "title": "keymap.premiere",
                    "extends": "@acme/caption-pack:capcut",
                    "bindings": []
                },
                {
                    "name": "capcut",
                    "title": "keymap.capcut",
                    "extends": "@acme/caption-pack:third",
                    "bindings": []
                },
                {
                    "name": "third",
                    "title": "keymap.third",
                    "extends": "@acme/caption-pack:premiere",
                    "bindings": []
                }
            ]
        }),
        &["ui.keymaps"],
    );
    let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
    assert_eq!(errs.len(), 3, "{errs:?}");
    assert!(
        errs.iter()
            .all(|e| e.reason() == Some("keymapExtendsCycle"))
    );

    // Acyclic chain and foreign same-name ref pass.
    let v = content_with_ui(
        json!({
            "keymaps": [
                {
                    "name": "premiere",
                    "title": "keymap.premiere",
                    "extends": "default",
                    "bindings": []
                },
                {
                    "name": "capcut",
                    "title": "keymap.capcut",
                    "extends": "@acme/caption-pack:premiere",
                    "bindings": []
                },
                {
                    "name": "third",
                    "title": "keymap.third",
                    "extends": "@other/pack:third",
                    "bindings": []
                }
            ]
        }),
        &["ui.keymaps"],
    );
    assert!(check_with(&v, &files(), &ui_ctx()).is_ok());
}

#[test]
fn menu_args_binding_type_matches_schema() {
    // `selection.ids` is string[], so binding it to a string or number arg is refused.
    // `project.id` and `branch.id` are string, so binding them to array or number is refused.
    for (arg_name, path) in [
        ("projectId", "selection.ids"),
        ("pos", "selection.ids"),
        ("ids", "project.id"),
        ("pos", "branch.id"),
    ] {
        let v = code_with_ui(
            json!({
                "menus": [{
                    "command": "tidy",
                    "where": "context:item",
                    "args": { arg_name: { "context": path } }
                }]
            }),
            &["ui.menus"],
            &[],
        );
        let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
        assert_eq!(errs.len(), 1, "{arg_name} <- {path}: {errs:?}");
        assert_eq!(
            errs[0].reason(),
            Some("menuArgType"),
            "{arg_name} <- {path}"
        );
        assert_eq!(
            errs[0].path(),
            Some(format!("/contributes/ui/menus/0/args/{arg_name}").as_str())
        );
    }

    // `selection.ids` bound to an array of numbers (not strings) is also refused.
    let mut v = code_with_ui(
        json!({
            "menus": [{
                "command": "tidy",
                "where": "context:item",
                "args": { "ids": { "context": "selection.ids" } }
            }]
        }),
        &["ui.menus"],
        &[],
    );
    v["contributes"]["commands"][0]["args"]["properties"]["ids"] =
        json!({ "type": "array", "items": { "type": "number" } });
    assert_eq!(
        reasons(check_with(&v, &files(), &ui_ctx())),
        ["menuArgType"]
    );
}

#[test]
fn keymap_count_capped_at_max() {
    let make = |n: usize| {
        let kms: Vec<Value> = (0..n)
            .map(|i| {
                json!({
                    "name": format!("k{i}"),
                    "title": "keymap.premiere",
                    "bindings": []
                })
            })
            .collect();
        content_with_ui(json!({ "keymaps": kms }), &["ui.keymaps"])
    };

    // At the cap: accepted.
    assert!(check_with(&make(MAX_KEYMAPS), &files(), &ui_ctx()).is_ok());

    // One over the cap: refused with `keymapCount`.
    let errs = check_with(&make(MAX_KEYMAPS + 1), &files(), &ui_ctx()).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("keymapCount"));
    assert_eq!(errs[0].path(), Some("/contributes/ui/keymaps"));
    assert_eq!(errs[0].details["count"], json!(MAX_KEYMAPS + 1));
    assert_eq!(errs[0].details["max"], json!(MAX_KEYMAPS));
}

#[test]
fn keymap_extends_depth_capped_at_max() {
    // Chain of `hops` local/external `extends` edges ending at `"default"`:
    // k0 -> k1 -> ... -> k{hops-1} -> default.
    let chain_to_default = |hops: usize| {
        let kms: Vec<Value> = (0..hops)
            .map(|i| {
                let ext = if i + 1 < hops {
                    format!("k{}", i + 1)
                } else {
                    "default".to_string()
                };
                json!({
                    "name": format!("k{i}"),
                    "title": "keymap.premiere",
                    "extends": ext,
                    "bindings": []
                })
            })
            .collect();
        content_with_ui(json!({ "keymaps": kms }), &["ui.keymaps"])
    };

    assert!(
        check_with(
            &chain_to_default(MAX_KEYMAP_EXTENDS_DEPTH),
            &files(),
            &ui_ctx()
        )
        .is_ok()
    );
    let errs = check_with(
        &chain_to_default(MAX_KEYMAP_EXTENDS_DEPTH + 1),
        &files(),
        &ui_ctx(),
    )
    .unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("keymapExtendsDepth"));
    assert_eq!(errs[0].path(), Some("/contributes/ui/keymaps/0/extends"));
    assert_eq!(
        errs[0].details["depth"],
        json!(MAX_KEYMAP_EXTENDS_DEPTH + 1)
    );
    assert_eq!(errs[0].details["max"], json!(MAX_KEYMAP_EXTENDS_DEPTH));

    // Chain of `hops` local `extends` edges ending at a keymap with no `extends`:
    // k0 -> k1 -> ... -> k{hops}.
    let local_chain = |hops: usize| {
        let kms: Vec<Value> = (0..=hops)
            .map(|i| {
                let mut obj = json!({
                    "name": format!("k{i}"),
                    "title": "keymap.premiere",
                    "bindings": []
                });
                if i < hops {
                    obj["extends"] = json!(format!("k{}", i + 1));
                }
                obj
            })
            .collect();
        content_with_ui(json!({ "keymaps": kms }), &["ui.keymaps"])
    };

    assert!(check_with(&local_chain(MAX_KEYMAP_EXTENDS_DEPTH), &files(), &ui_ctx()).is_ok());
    let errs = check_with(
        &local_chain(MAX_KEYMAP_EXTENDS_DEPTH + 1),
        &files(),
        &ui_ctx(),
    )
    .unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("keymapExtendsDepth"));
    assert_eq!(errs[0].path(), Some("/contributes/ui/keymaps/0/extends"));
    assert_eq!(
        errs[0].details["depth"],
        json!(MAX_KEYMAP_EXTENDS_DEPTH + 1)
    );
    assert_eq!(errs[0].details["max"], json!(MAX_KEYMAP_EXTENDS_DEPTH));
}

#[test]
fn keymap_long_extends_chain_and_cycle_linear() {
    // 3,000 keymaps in one `extends` chain (`k0 -> k1 -> ... -> k2999`) plus one 2-cycle
    // (`c0 -> c1 -> c0`), fitting under the 256 KiB manifest size cap.
    const CHAIN_LEN: usize = 3_000;
    let mut kms: Vec<Value> = (0..CHAIN_LEN)
        .map(|i| {
            let mut obj = json!({
                "name": format!("k{i}"),
                "title": "keymap.premiere",
                "bindings": []
            });
            if i + 1 < CHAIN_LEN {
                obj["extends"] = json!(format!("k{}", i + 1));
            }
            obj
        })
        .collect();
    kms.push(json!({
        "name": "c0",
        "title": "keymap.premiere",
        "extends": "c1",
        "bindings": []
    }));
    kms.push(json!({
        "name": "c1",
        "title": "keymap.premiere",
        "extends": "c0",
        "bindings": []
    }));

    let v = content_with_ui(json!({ "keymaps": kms }), &["ui.keymaps"]);
    let raw = serde_json::to_vec(&v).unwrap();
    assert!(
        raw.len() <= MAX_MANIFEST_BYTES,
        "manifest must fit under {MAX_MANIFEST_BYTES} bytes (got {})",
        raw.len()
    );

    let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
    let count_err = errs
        .iter()
        .find(|e| e.reason() == Some("keymapCount"))
        .expect("expected keymapCount");
    assert_eq!(count_err.path(), Some("/contributes/ui/keymaps"));
    assert_eq!(count_err.details["count"], json!(CHAIN_LEN + 2));
    assert_eq!(count_err.details["max"], json!(MAX_KEYMAPS));

    let depth_err = errs
        .iter()
        .find(|e| {
            e.reason() == Some("keymapExtendsDepth")
                && e.path() == Some("/contributes/ui/keymaps/0/extends")
        })
        .expect("expected keymapExtendsDepth at k0");
    assert_eq!(depth_err.details["depth"], json!(CHAIN_LEN - 1));
    assert_eq!(depth_err.details["max"], json!(MAX_KEYMAP_EXTENDS_DEPTH));

    let cycle_paths: Vec<Option<&str>> = errs
        .iter()
        .filter(|e| e.reason() == Some("keymapExtendsCycle"))
        .map(|e| e.path())
        .collect();
    assert_eq!(
        cycle_paths,
        vec![
            Some("/contributes/ui/keymaps/3000/extends"),
            Some("/contributes/ui/keymaps/3001/extends"),
        ]
    );

    // A short prefix leading into a cycle reports `keymapExtendsCycle` only on the cycle members.
    let v = content_with_ui(
        json!({
            "keymaps": [
                { "name": "premiere", "title": "keymap.premiere", "extends": "capcut", "bindings": [] },
                { "name": "capcut", "title": "keymap.capcut", "extends": "third", "bindings": [] },
                { "name": "third", "title": "keymap.third", "extends": "capcut", "bindings": [] }
            ]
        }),
        &["ui.keymaps"],
    );
    let errs = check_with(&v, &files(), &ui_ctx()).unwrap_err();
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("keymapExtendsCycle"));
    assert_eq!(errs[0].path(), Some("/contributes/ui/keymaps/1/extends"));
    assert_eq!(errs[1].reason(), Some("keymapExtendsCycle"));
    assert_eq!(errs[1].path(), Some("/contributes/ui/keymaps/2/extends"));
}

#[test]
fn local_user_pack_bindings_may_take_reserved_chords() {
    // fc §2.3, §5.5: reserved chords are rebindable by the person's own `@local/user` bindings;
    // never by `@local/server` (the workspace), never inside a keymap, never by another source.
    let mut local = ctx(SourceClass::Local);
    local.features.extend(
        [ContributionKind::UiKeybindings, ContributionKind::UiKeymaps]
            .iter()
            .map(|k| Feature::Kind(*k).id()),
    );
    let pack =
        |id: &str, ui: Value, preview: &[&str]| set(content_with_ui(ui, preview), "/id", json!(id));
    let bindings =
        json!({ "keybindings": [{ "chord": "shift+mod+p", "action": "transport.stop" }] });

    let v = pack(LOCAL_USER_PACK, bindings.clone(), &["ui.keybindings"]);
    assert!(check_with(&v, &files(), &local).is_ok());

    let v = pack(LOCAL_SERVER_PACK, bindings.clone(), &["ui.keybindings"]);
    assert_eq!(reasons(check_with(&v, &files(), &local)), ["reservedChord"]);

    // The same id from any other source is refused as before (reserved publisher and chord).
    let mut registry = ui_ctx();
    registry.source = SourceClass::Registry;
    let v = pack(LOCAL_USER_PACK, bindings, &["ui.keybindings"]);
    let got = reasons(check_with(&v, &files(), &registry));
    assert!(got.contains(&"reservedChord".to_string()), "{got:?}");

    let keymap = json!({ "keymaps": [{
        "name": "mine",
        "title": "keymap.premiere",
        "bindings": [{ "chord": "mod+shift+p", "action": "transport.stop" }]
    }] });
    let v = pack(LOCAL_USER_PACK, keymap, &["ui.keymaps"]);
    assert_eq!(reasons(check_with(&v, &files(), &local)), ["reservedChord"]);
}
