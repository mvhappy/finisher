//! `ui.panels`, `ui.editors` and `ui.surfaces.cards` (first-class spec §5.8, §5.9, §5.14, §5.15,
//! §5.17; plan 8K Task 6), checked wherever listed. Reasons, all `PLUGIN_MANIFEST_INVALID` at the
//! offending pointer:
//! - panels: `panelEntry {entry}` (not a relative path to an `.html` file of the package),
//!   `panelPlacement {zone}` (a zone outside the closed dock zones: a panel is never a layer over
//!   the preview, fc §5.8), `zonesEmpty`, `duplicateZone {zone}`, `densitySize`, `sizeRange`,
//!   `panelMethod {method}` (a `uses` entry outside the bridge's table, or listed twice),
//!   `reserved {name}` (`clipboard.writeText`), `panelDoc {method}` (a `doc.*` method on a panel
//!   no editor is shown in), `panelCommands` (`commands` without `command.run` in `uses`, or a
//!   command listed twice),
//!   `panelBackend` (`backend.call` in a plugin that is not code), `commandUnknown {command}`
//!   (`commands` and a card's `for` name the plugin's own commands bare, as fc §5.8 says);
//! - editors: `editorTarget {target}` (not `slot:`, `item:<kind>` or `artifact:<kind>`),
//!   `reserved {name: asset}`, `slotPath`, `slotUndeclared {slot}`, `foreignSlot {slot}`,
//!   `artifactUnknown`, `surfaceUnknown {surface}` (not one of the plugin's panes or panels),
//!   `editorWrite` (an `artifact:` editor shown in a panel that lists `doc.edit`), `zonesEmpty`,
//!   `duplicateZone {zone}`;
//! - cards: `commandUnknown {command}` (`for` is not one of the plugin's commands, by name),
//!   `duplicateSurface {id}` (a second card for one command), `stateSchema {problem, at}` (the
//!   result's type outside the subset), and the tree's own (`super::tree`), bound to that state.

use std::collections::BTreeSet;

use fin_core::analysis::ArtifactKind;

use super::super::{Invalid, PackageFiles};
use super::bindings::{Target, slot, target};
use super::tree::{Scope, element};
use crate::manifest::ui::panels::{BRIDGE_METHODS, DOC_METHODS, RESERVED_BRIDGE_METHODS};
use crate::manifest::ui::zones::DockZone;
use crate::manifest::{Manifest, PluginKind};

const UI: &str = "/contributes/ui";

/// Without the package's files, an entry's presence is not checked.
pub(super) fn check(m: &Manifest, files: Option<&dyn PackageFiles>, out: &mut Vec<Invalid>) {
    let Some(ui) = &m.contributes.ui else { return };
    let editors = ui.editors.as_deref().unwrap_or_default();
    for (i, p) in ui.panels.iter().flatten().enumerate() {
        let at = format!("{UI}/panels/{i}");
        entry(&p.entry, files, &format!("{at}/entry"), out);
        zones(&p.zones, &format!("{at}/zones"), out);
        super::layouts::check_sizes(p.min_size, p.preferred_size, &at, out);
        let shown = editors.iter().any(|e| e.surface == p.id);
        let mut seen = BTreeSet::new();
        for (j, u) in p.uses.iter().enumerate() {
            let ptr = format!("{at}/uses/{j}");
            let bad = |reason: &str, why: String| Invalid::manifest(&ptr, reason, why);
            if RESERVED_BRIDGE_METHODS.contains(&u.as_str()) {
                out.push(
                    bad("reserved", format!("{u} is reserved (fc §5.17)")).with("name", u.as_str()),
                );
            } else if !BRIDGE_METHODS.contains(&u.as_str()) || !seen.insert(u.as_str()) {
                out.push(
                    bad(
                        "panelMethod",
                        format!("{u:?} is not a bridge method, or is listed twice"),
                    )
                    .with("method", u.as_str()),
                );
            } else if DOC_METHODS.contains(&u.as_str()) && !shown {
                out.push(
                    bad(
                        "panelDoc",
                        format!("{u} reads an editor's document; no editor shows {}", p.id),
                    )
                    .with("method", u.as_str()),
                );
            } else if u == "backend.call" && m.kind != PluginKind::Code {
                out.push(bad(
                    "panelBackend",
                    "backend.call runs the plugin's own process: a code plugin's only".into(),
                ));
            }
        }
        if !p.commands.is_empty() && !p.uses.iter().any(|u| u == "command.run") {
            out.push(Invalid::manifest(
                &format!("{at}/commands"),
                "panelCommands",
                "a panel runs its commands through command.run, which `uses` must list",
            ));
        }
        let mut named = BTreeSet::new();
        for (j, c) in p.commands.iter().enumerate() {
            let ptr = format!("{at}/commands/{j}");
            if !m.contributes.commands.iter().any(|x| x.name == *c) {
                out.push(unknown(&ptr, c));
            } else if !named.insert(c.as_str()) {
                out.push(
                    Invalid::manifest(&ptr, "panelCommands", format!("{c} is listed twice"))
                        .with("command", c.as_str()),
                );
            }
        }
    }
    let panes: Vec<&str> = ui
        .surfaces
        .as_ref()
        .and_then(|s| s.panes.as_ref())
        .into_iter()
        .flatten()
        .map(|p| p.id.as_str())
        .collect();
    for (i, e) in editors.iter().enumerate() {
        let at = format!("{UI}/editors/{i}");
        let artifact = editor_target(m, &e.target, &format!("{at}/for"), out);
        let panel = ui.panels.iter().flatten().find(|p| p.id == e.surface);
        if panel.is_none() && !panes.contains(&e.surface.as_str()) {
            out.push(
                Invalid::manifest(
                    &format!("{at}/surface"),
                    "surfaceUnknown",
                    format!("{:?} is not one of the plugin's panes or panels", e.surface),
                )
                .with("surface", e.surface.as_str()),
            );
        } else if artifact && panel.is_some_and(|p| p.uses.iter().any(|u| u == "doc.edit")) {
            out.push(Invalid::manifest(
                &format!("{at}/surface"),
                "editorWrite",
                format!(
                    "an artifact editor has no write path, and {} lists doc.edit",
                    e.surface
                ),
            ));
        }
        dock_zones(&e.zones, &format!("{at}/zones"), out);
    }
    cards(m, out);
}

/// `editor.for`; `true` when it is an `artifact:` editor.
fn editor_target(m: &Manifest, t: &str, at: &str, out: &mut Vec<Invalid>) -> bool {
    if t.starts_with("asset:") {
        out.push(
            Invalid::manifest(
                at,
                "reserved",
                format!("{t}: asset editors wait for derived assets (fc §5.17)"),
            )
            .with("name", "asset"),
        );
        return false;
    }
    if let Some(a) = t.strip_prefix("artifact:") {
        if let Err(why) = ArtifactKind::parse(a) {
            out.push(Invalid::manifest(at, "editorTarget", why).with("target", t));
        }
        return true;
    }
    match target(m, t) {
        Some(Target::Item(_)) => {}
        Some(Target::Slot(s)) => {
            slot(m, s, false, at, out);
        }
        _ => out.push(
            Invalid::manifest(
                at,
                "editorTarget",
                format!("{t:?} is not slot:<qualified slot>, item:<kind> or artifact:<kind>"),
            )
            .with("target", t),
        ),
    }
    false
}

fn entry(e: &str, files: Option<&dyn PackageFiles>, at: &str, out: &mut Vec<Invalid>) {
    let relative = !e.starts_with('/')
        && !e.contains(':')
        && !e.contains('\\')
        && e.split('/').all(|s| !s.is_empty() && s != "." && s != "..");
    // Never under the host's reserved prefix on the panel origin, in any case: `finisherd`
    // refuses to serve it there (plan 8K Task 16), so such an entry would never load.
    let reserved = format!("/{e}")
        .to_ascii_lowercase()
        .starts_with(crate::panel::HOST_RESERVED_PREFIX);
    if reserved || !(relative && e.ends_with(".html") && files.is_none_or(|f| f.exists(e))) {
        out.push(
            Invalid::manifest(
                at,
                "panelEntry",
                format!(
                    "{e:?} is not a relative path to an .html file of the package outside {}",
                    crate::panel::HOST_RESERVED_PREFIX
                ),
            )
            .with("entry", e),
        );
    }
}

/// A panel's zones, read as names: each a dock zone, at least one, none twice.
fn zones(zs: &[String], at: &str, out: &mut Vec<Invalid>) {
    let mut parsed = Vec::new();
    for (i, z) in zs.iter().enumerate() {
        match DockZone::ALL.iter().find(|d| d.as_str() == z) {
            Some(d) => parsed.push((i, *d)),
            None => out.push(
                Invalid::manifest(
                    &format!("{at}/{i}"),
                    "panelPlacement",
                    format!("{z:?} is not a dock zone: a panel is never a layer over the preview"),
                )
                .with("zone", z.as_str()),
            ),
        }
    }
    if zs.is_empty() {
        out.push(empty_zones(at));
    }
    duplicates(parsed, at, out);
}

fn dock_zones(zs: &[DockZone], at: &str, out: &mut Vec<Invalid>) {
    if zs.is_empty() {
        out.push(empty_zones(at));
    }
    duplicates(zs.iter().copied().enumerate().collect(), at, out);
}

fn empty_zones(at: &str) -> Invalid {
    Invalid::manifest(at, "zonesEmpty", "zones lists at least one dock zone")
}

fn duplicates(zs: Vec<(usize, DockZone)>, at: &str, out: &mut Vec<Invalid>) {
    let mut seen = BTreeSet::new();
    for (i, z) in zs {
        if !seen.insert(z) {
            out.push(
                Invalid::manifest(
                    &format!("{at}/{i}"),
                    "duplicateZone",
                    format!("zone {:?} is listed twice", z.as_str()),
                )
                .with("zone", z.as_str()),
            );
        }
    }
}

fn unknown(at: &str, c: &str) -> Invalid {
    Invalid::manifest(
        at,
        "commandUnknown",
        format!("{c:?} is not one of the plugin's commands"),
    )
    .with("command", c)
}

fn cards(m: &Manifest, out: &mut Vec<Invalid>) {
    let Some(cards) = m
        .contributes
        .ui
        .as_ref()
        .and_then(|u| u.surfaces.as_ref())
        .and_then(|s| s.cards.as_ref())
    else {
        return;
    };
    let sc = Scope {
        m,
        state: true,
        item: false,
    };
    let mut seen = BTreeSet::new();
    for (i, c) in cards.iter().enumerate() {
        let at = format!("{UI}/surfaces/cards/{i}");
        if !m.contributes.commands.iter().any(|x| x.name == c.command) {
            out.push(unknown(&format!("{at}/for"), &c.command));
        } else if !seen.insert(c.command.as_str()) {
            out.push(
                Invalid::manifest(
                    &format!("{at}/for"),
                    "duplicateSurface",
                    format!("{} already has a card", c.command),
                )
                .with("id", c.command.as_str()),
            );
        }
        super::surfaces::state(Some(&c.state), None, &at, out);
        for (j, e) in c.tree.iter().enumerate() {
            element(e, &format!("{at}/tree/{j}"), sc, out);
        }
    }
}
