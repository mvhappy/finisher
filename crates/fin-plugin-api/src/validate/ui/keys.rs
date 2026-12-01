//! Validation of `ui.menus`, `ui.keybindings`, `ui.keymaps`, and `ui.panels[].revealable`
//! (first-class spec §3.8, §5.5, §5.15; plan 8K Task 5).
//!
//! Reasons, all `PLUGIN_MANIFEST_INVALID` at the offending pointer:
//! - `menuWhere`: `where` outside `MENU_LOCATIONS` / `toolbar:<zone>`;
//! - `menuTarget`: menu entry does not name exactly one of `command` and `action`;
//! - `menuGroup`: `group` is not a content name;
//! - `menuActionArgs`: `args` set on a menu entry targeting a shell `action`;
//! - `menuArgIdsOnly`: menu `args` binding does not name an id-only host-context path;
//! - `foreignCommand`: menu entry or `ui.keybindings` entry names another plugin's command;
//! - `commandRef`: malformed `plugin:<id>/<name>` command reference;
//! - `commandUnknown`, `argUnknown`, `liveSource`, `contextPath` (same reasons as `tree.rs`);
//! - `actionId`: malformed shell action id;
//! - `trustActionUnbindable`: action is in `TRUST_ACTIONS` (never bindable);
//! - `bindingTarget`: keybinding does not name exactly one of `command` and `action`;
//! - `chord`: chord fails platform-neutral grammar or names a key outside `CHORD_KEYS`;
//! - `reservedChord`: chord (canonicalised) is in `RESERVED_CHORDS`;
//! - `keymapName`, `duplicateKeymap`, `keymapExtends`;
//! - `schema`: non-boolean `revealable` on an untyped `ui.panels[]` entry.

use std::collections::BTreeSet;

use super::super::Invalid;
use super::tree::{esc, when};
use crate::content_ref::is_content_name;
use crate::customise::names::{AliasKind, check_ref};
use crate::manifest::ui::chords::{Chord, is_reserved, is_trust_action};
use crate::manifest::ui::context::{PathClass, classify, dotted, is_context_id_path};
use crate::manifest::ui::keys::{Keybinding, Keymap, MenuEntry, is_menu_where};
use crate::manifest::ui::vocab::Bind;
use crate::manifest::{CommandContribution, Manifest, PluginId};

const UI: &str = "/contributes/ui";

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    let Some(ui) = &m.contributes.ui else { return };
    for (i, entry) in ui.menus.iter().flatten().enumerate() {
        menu(m, entry, &format!("{UI}/menus/{i}"), out);
    }
    for (i, kb) in ui.keybindings.iter().flatten().enumerate() {
        binding(m, kb, &format!("{UI}/keybindings/{i}"), false, out);
    }
    let mut keymap_names = BTreeSet::new();
    for (i, km) in ui.keymaps.iter().flatten().enumerate() {
        keymap(m, km, &format!("{UI}/keymaps/{i}"), &mut keymap_names, out);
    }
    // Until Task 6 types `ui.panels`, validate `revealable` on untyped panel objects.
    for (i, panel) in ui.panels.iter().flatten().enumerate() {
        if let Some(rev) = panel.get("revealable")
            && !rev.is_boolean()
        {
            out.push(Invalid::manifest(
                &format!("{UI}/panels/{i}/revealable"),
                "schema",
                "a panel's revealable must be a boolean",
            ));
        }
    }
}

fn own_command<'a>(m: &'a Manifest, name: &str) -> Option<&'a CommandContribution> {
    m.contributes.commands.iter().find(|c| c.name == name)
}

/// Parses `plugin:<id>/<name>` into `(plugin_id, command_name)`.
fn parse_qualified_command(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix("plugin:")?;
    let (id, cmd) = rest.rsplit_once('/')?;
    (PluginId::parse(id).is_ok() && is_content_name(cmd)).then_some((id, cmd))
}

/// Validates a `command` field in a menu entry, keybinding, or keymap.
/// Returns the resolved own command when it points to one of `m`'s commands.
fn check_command<'a>(
    m: &'a Manifest,
    raw: &str,
    at: &str,
    allow_foreign: bool,
    out: &mut Vec<Invalid>,
) -> Option<&'a CommandContribution> {
    if raw.starts_with("plugin:") {
        let Some((id, name)) = parse_qualified_command(raw) else {
            out.push(
                Invalid::manifest(
                    at,
                    "commandRef",
                    format!("{raw:?} is not a valid plugin command reference plugin:<id>/<name>"),
                )
                .with("command", raw),
            );
            return None;
        };
        if id != m.id.to_string() {
            if !allow_foreign {
                out.push(
                    Invalid::manifest(
                        at,
                        "foreignCommand",
                        format!("{raw} belongs to another plugin; only this plugin's commands or a shell action may be named here"),
                    )
                    .with("command", raw),
                );
            }
            return None;
        }
        return match own_command(m, name) {
            Some(c) => Some(c),
            None => {
                out.push(
                    Invalid::manifest(
                        at,
                        "commandUnknown",
                        format!("{name:?} is not one of the plugin's commands"),
                    )
                    .with("command", name),
                );
                None
            }
        };
    }
    match own_command(m, raw) {
        Some(c) => Some(c),
        None => {
            out.push(
                Invalid::manifest(
                    at,
                    "commandUnknown",
                    format!("{raw:?} is not one of the plugin's commands"),
                )
                .with("command", raw),
            );
            None
        }
    }
}

/// Validates a shell `action` id and refuses unbindable trust actions.
fn check_action(act: &str, at: &str, out: &mut Vec<Invalid>) {
    if !dotted(act) {
        out.push(
            Invalid::manifest(at, "actionId", format!("{act:?} is not a shell action id"))
                .with("action", act),
        );
        return;
    }
    if is_trust_action(act) {
        out.push(
            Invalid::manifest(
                at,
                "trustActionUnbindable",
                format!("{act} is a trust-dialog action and cannot be bound"),
            )
            .with("action", act),
        );
    }
}

fn menu(m: &Manifest, entry: &MenuEntry, at: &str, out: &mut Vec<Invalid>) {
    if !is_menu_where(&entry.location) {
        out.push(
            Invalid::manifest(
                &format!("{at}/where"),
                "menuWhere",
                format!(
                    "{:?} is not a menu location (palette, context:<target> or toolbar:<zone>)",
                    entry.location
                ),
            )
            .with("where", entry.location.as_str()),
        );
    }
    if let Some(g) = &entry.group
        && !is_content_name(g)
    {
        out.push(Invalid::manifest(
            &format!("{at}/group"),
            "menuGroup",
            format!("{g:?} is not a menu group name ([a-z0-9][a-z0-9-]{{0,63}})"),
        ));
    }
    let resolved_cmd = match (&entry.command, &entry.action) {
        (Some(cmd), None) => check_command(m, cmd, &format!("{at}/command"), false, out),
        (None, Some(act)) => {
            check_action(act, &format!("{at}/action"), out);
            if entry.args.is_some() {
                out.push(Invalid::manifest(
                    &format!("{at}/args"),
                    "menuActionArgs",
                    "a menu entry targeting a shell action cannot bind command arguments",
                ));
            }
            None
        }
        _ => {
            out.push(Invalid::manifest(
                at,
                "menuTarget",
                "a menu entry names a command or an action, exactly one",
            ));
            None
        }
    };
    if let (Some(cmd), Some(args)) = (resolved_cmd, &entry.args) {
        let props = cmd.args.as_value().get("properties");
        for (name, b) in args {
            let ptr = format!("{at}/args/{}", esc(name));
            if props.and_then(|p| p.get(name)).is_none() {
                out.push(
                    Invalid::manifest(
                        &ptr,
                        "argUnknown",
                        format!("{} has no argument {name:?}", cmd.name),
                    )
                    .with("command", cmd.name.as_str()),
                );
                continue;
            }
            menu_arg_bind(b, &ptr, out);
        }
    }
    when(entry.when.as_ref(), &format!("{at}/when"), out);
}

/// Validates a menu entry's argument binding: id-only host-context paths only (fc §5.5).
fn menu_arg_bind(b: &Bind, at: &str, out: &mut Vec<Invalid>) {
    match b {
        Bind::Context(p) => match classify(p) {
            Some(PathClass::Context) if is_context_id_path(p) => {}
            Some(PathClass::Context) => out.push(
                Invalid::manifest(
                    at,
                    "menuArgIdsOnly",
                    format!(
                        "{p} does not carry ids only; menu args may bind only id host-context paths"
                    ),
                )
                .with("path", p.as_str()),
            ),
            Some(PathClass::Live) => out.push(
                Invalid::manifest(
                    at,
                    "liveSource",
                    format!("{p} is a live source: never bound in menu arguments"),
                )
                .with("source", p.as_str()),
            ),
            None => out.push(
                Invalid::manifest(
                    at,
                    "contextPath",
                    format!("{p:?} is not a host-context path"),
                )
                .with("value", p.as_str()),
            ),
        },
        Bind::Live(p) => out.push(
            Invalid::manifest(
                at,
                "liveSource",
                format!("{p} is a live source: never bound in menu arguments"),
            )
            .with("source", p.as_str()),
        ),
        Bind::State(_) | Bind::Item(_) => out.push(Invalid::manifest(
            at,
            "menuArgIdsOnly",
            "menu args bind id-only host-context paths, never state or list items",
        )),
    }
}

fn binding(m: &Manifest, kb: &Keybinding, at: &str, allow_foreign: bool, out: &mut Vec<Invalid>) {
    match Chord::parse(&kb.chord) {
        Err(e) => out.push(
            Invalid::manifest(&format!("{at}/chord"), "chord", e.to_string())
                .with("chord", kb.chord.as_str()),
        ),
        Ok(parsed) => {
            if is_reserved(&parsed) {
                let canon = parsed.canonical();
                out.push(
                    Invalid::manifest(
                        &format!("{at}/chord"),
                        "reservedChord",
                        format!("{canon} is a reserved chord; plugins and keymaps cannot bind it"),
                    )
                    .with("chord", canon),
                );
            }
        }
    }
    match (&kb.command, &kb.action) {
        (Some(cmd), None) => {
            check_command(m, cmd, &format!("{at}/command"), allow_foreign, out);
        }
        (None, Some(act)) => check_action(act, &format!("{at}/action"), out),
        _ => out.push(Invalid::manifest(
            at,
            "bindingTarget",
            "a keybinding names a command or an action, exactly one",
        )),
    }
    when(kb.when.as_ref(), &format!("{at}/when"), out);
}

fn keymap<'a>(
    m: &Manifest,
    km: &'a Keymap,
    at: &str,
    seen: &mut BTreeSet<&'a str>,
    out: &mut Vec<Invalid>,
) {
    if !is_content_name(&km.name) {
        out.push(Invalid::manifest(
            &format!("{at}/name"),
            "keymapName",
            format!(
                "{:?} is not a keymap name ([a-z0-9][a-z0-9-]{{0,63}})",
                km.name
            ),
        ));
    } else if !seen.insert(km.name.as_str()) {
        out.push(
            Invalid::manifest(
                &format!("{at}/name"),
                "duplicateKeymap",
                format!("keymap {} is listed twice", km.name),
            )
            .with("name", km.name.as_str()),
        );
    }
    if let Some(ext) = &km.extends
        && check_ref(AliasKind::Keymap, ext).is_err()
    {
        out.push(
            Invalid::manifest(
                &format!("{at}/extends"),
                "keymapExtends",
                format!("{ext:?} is not a valid keymap reference"),
            )
            .with("extends", ext.as_str()),
        );
    }
    for (j, kb) in km.bindings.iter().enumerate() {
        binding(m, kb, &format!("{at}/bindings/{j}"), true, out);
    }
}
