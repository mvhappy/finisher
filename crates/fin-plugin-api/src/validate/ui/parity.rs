//! U7, no UI-only capability (first-class spec §5.1 U7; plan 8K Task 6, Decision 4): the reach
//! graph from the plugin's UI to its commands, computed at validation. Its edges are a `button`'s
//! or a `drop`'s command in a pane's or a card's tree, a status item's command, a tool's
//! `commit.command`, a menu entry's, a keybinding's or one of the plugin's keymaps' command (by
//! name, or qualified with the plugin's own id), and a panel's `commands`. A reached
//! `writes: true` command whose `audience` lacks `agent` is `UI_AGENT_PARITY {surface, command,
//! path}`: a person could change the project through the UI in a way an agent cannot. Op targets
//! (handles, inspectors, editors) write by ordinary ops an agent can also make, so they are no
//! edge. The rule reads the manifest only, so it is the same for every source (fc §2.3).
//!
//! `surface` is the surface's id, or for one without an id its pointer under `contributes.ui`
//! (`surfaces/cards/0`, `menus/1`, `keybindings/0`, `keymaps/0/bindings/2`); `path` is the JSON
//! pointer of the command's name. A command that is not the plugin's own is refused where it is
//! named (`commandUnknown`, `foreignCommand`), not here; menus, keybindings and keymaps may
//! qualify the plugin's own command (`plugin:<id>/<name>`), every other edge names it bare.

use serde_json::json;

use super::super::Invalid;
use crate::manifest::ui::vocab::Element;
use crate::manifest::{CommandAudience, CommandContribution, Manifest};

const UI: &str = "/contributes/ui";

/// One edge: the surface, the pointer of the command's name, and the name as written.
struct Edge<'a> {
    surface: String,
    at: String,
    command: &'a str,
}

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    for e in edges(m) {
        let Some(c) = own(m, e.command) else { continue };
        if c.writes && !c.has_audience(CommandAudience::Agent) {
            out.push(Invalid::new(
                "UI_AGENT_PARITY",
                format!(
                    "{} reaches {}, which writes and which an agent cannot call (audience {:?}): \
                     every change a surface can make is one an agent can make too (U7)",
                    e.surface,
                    c.name,
                    c.effective_audience()
                ),
                json!({ "surface": e.surface, "command": c.name, "path": e.at }),
            ));
        }
    }
}

/// The plugin's own command `name` names: bare, or `plugin:<its id>/<name>`.
fn own<'a>(m: &'a Manifest, name: &str) -> Option<&'a CommandContribution> {
    let bare = match name.strip_prefix("plugin:") {
        Some(q) => q.strip_prefix(&format!("{}/", m.id))?,
        None => name,
    };
    m.contributes.commands.iter().find(|c| c.name == bare)
}

fn edges(m: &Manifest) -> Vec<Edge<'_>> {
    let mut out = Vec::new();
    let Some(ui) = &m.contributes.ui else {
        return out;
    };
    if let Some(s) = &ui.surfaces {
        for (i, x) in s.status_items.iter().flatten().enumerate() {
            if let Some(c) = &x.command {
                out.push(Edge {
                    surface: x.id.clone(),
                    at: format!("{UI}/surfaces/statusItems/{i}/command/name"),
                    command: &c.name,
                });
            }
        }
        for (i, x) in s.panes.iter().flatten().enumerate() {
            for (j, e) in x.tree.iter().enumerate() {
                tree(
                    &x.id,
                    e,
                    &format!("{UI}/surfaces/panes/{i}/tree/{j}"),
                    &mut out,
                );
            }
        }
        for (i, x) in s.cards.iter().flatten().enumerate() {
            let surface = format!("surfaces/cards/{i}");
            for (j, e) in x.tree.iter().enumerate() {
                tree(
                    &surface,
                    e,
                    &format!("{UI}/surfaces/cards/{i}/tree/{j}"),
                    &mut out,
                );
            }
        }
    }
    for (i, t) in ui.tools.iter().flatten().enumerate() {
        out.push(Edge {
            surface: t.id.clone(),
            at: format!("{UI}/tools/{i}/commit/command"),
            command: &t.commit.command,
        });
    }
    for (i, x) in ui.menus.iter().flatten().enumerate() {
        if let Some(c) = &x.command {
            out.push(Edge {
                surface: format!("menus/{i}"),
                at: format!("{UI}/menus/{i}/command"),
                command: c,
            });
        }
    }
    for (i, x) in ui.keybindings.iter().flatten().enumerate() {
        if let Some(c) = &x.command {
            out.push(Edge {
                surface: format!("keybindings/{i}"),
                at: format!("{UI}/keybindings/{i}/command"),
                command: c,
            });
        }
    }
    for (i, k) in ui.keymaps.iter().flatten().enumerate() {
        for (j, x) in k.bindings.iter().enumerate() {
            if let Some(c) = &x.command {
                out.push(Edge {
                    surface: format!("keymaps/{i}/bindings/{j}"),
                    at: format!("{UI}/keymaps/{i}/bindings/{j}/command"),
                    command: c,
                });
            }
        }
    }
    for (i, p) in ui.panels.iter().flatten().enumerate() {
        for (j, c) in p.commands.iter().enumerate() {
            out.push(Edge {
                surface: p.id.clone(),
                at: format!("{UI}/panels/{i}/commands/{j}"),
                command: c,
            });
        }
    }
    out
}

/// The edges of a tree element at `at` and below.
fn tree<'a>(surface: &str, e: &'a Element, at: &str, out: &mut Vec<Edge<'a>>) {
    let kids = |k: &str, children: &'a [Element], out: &mut Vec<Edge<'a>>| {
        for (i, c) in children.iter().enumerate() {
            tree(surface, c, &format!("{at}/{k}/{i}"), out);
        }
    };
    match e {
        Element::Section { children, .. } | Element::Row { children, .. } => {
            kids("children", children, out)
        }
        Element::List { item, empty, .. } => {
            tree(surface, item, &format!("{at}/item"), out);
            if let Some(x) = empty {
                tree(surface, x, &format!("{at}/empty"), out);
            }
        }
        Element::Button {
            command: Some(c), ..
        }
        | Element::Drop { command: c, .. } => out.push(Edge {
            surface: surface.to_string(),
            at: format!("{at}/command/name"),
            command: &c.name,
        }),
        _ => {}
    }
}
