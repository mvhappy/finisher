//! `ui.handles` and `ui.tools` (first-class spec §5.12, §5.17; plan 8K Task 3), checked wherever
//! listed. Besides [`super::bindings`]' space and slot reasons, all `PLUGIN_MANIFEST_INVALID` at
//! the offending pointer:
//! - handles: `handleTarget` (not `item:<kind>`, `effect:<kind>` or `slot:<qualified>`),
//!   `shapeTarget` (a shape not drawn where the handle is), `spaceTarget` (also a range or a
//!   timeline point, which are over time, in `track` space), `handleParts {shape}` (`binds` is
//!   not exactly one of the shape's part sets; on the timeline a point is `at` only),
//!   `paramUnknown`, `foreignParam {param}` (another plugin's effect: a handle writes only the
//!   plugin's own, as with slots), `slotTarget {slot}` (a slot handle binding another slot's
//!   paths), `bindType {param}` (a kernel param of another type than the part takes: a position
//!   for a preview point's `at`, a time for a timeline's, numbers for `x y w h` and `angle`, times
//!   for `start end`; no kernel param is a path);
//! - tools: `gestureTarget` (a gesture not drawn where the tool is), `spaceTarget` (also a range
//!   in `track` space), `toolPick` (a pick without what it picks, a `pick` on another gesture, or
//!   a track picked on the preview), `toolOptions` (an option listed twice), `toolDraft` (a draft
//!   that is not exactly a mark shape or handles), `shapeTarget` (a draft shape or handle drawn on
//!   the other side), `reserved {name: draft.call}` (fc §5.17), `surfaceUnknown {surface}` (a
//!   draft handle the plugin lacks), `commandUnknown {command}` (not one of the plugin's own),
//!   `toolGeometry {command, geometry}` (the command has no argument named after the gesture's
//!   geometry, the argument holds anything but numbers (in closed objects; an id for `pick`), or
//!   `commit.args` binds it), `argUnknown`, a bound argument's own reasons
//!   ([`super::tree::bind`]), and `keybinding` chord checks (`chord`, `reservedChord`,
//!   `duplicateKeybinding`, shared with `ui.keybindings` via [`super::keys::check_chord`]).

use std::collections::BTreeSet;

use fin_core::params::ParamType;
use serde_json::Value;

use super::super::Invalid;
use super::bindings::{Target, kernel_spec, on_name, slot, space, target};
use super::tree::{Scope, bind, esc, when};
use crate::manifest::Manifest;
use crate::manifest::ui::context::dotted;
use crate::manifest::ui::handles::{Handle, HandleShape};
use crate::manifest::ui::spaces::{Gesture, On, Space};
use crate::manifest::ui::tools::{PickTarget, Tool};

const UI: &str = "/contributes/ui";

pub(super) fn check(
    m: &Manifest,
    seen_chords: &mut BTreeSet<(String, Option<String>)>,
    out: &mut Vec<Invalid>,
) {
    let Some(ui) = &m.contributes.ui else { return };
    let handles = ui.handles.as_deref().unwrap_or_default();
    for (i, h) in handles.iter().enumerate() {
        handle(m, h, &format!("{UI}/handles/{i}"), out);
    }
    let ids: Vec<(&str, On)> = handles.iter().map(|h| (h.id.as_str(), h.on)).collect();
    for (i, t) in ui.tools.iter().flatten().enumerate() {
        tool(m, t, &ids, &format!("{UI}/tools/{i}"), seen_chords, out);
    }
}

fn handle(m: &Manifest, h: &Handle, at: &str, out: &mut Vec<Invalid>) {
    when(h.when.as_ref(), &format!("{at}/when"), out);
    let over_time = h.shape == HandleShape::Range || h.on == On::Timeline;
    if space(&h.space, h.on, &format!("{at}/space"), out) == Some(Space::Track) && over_time {
        out.push(time_space(&format!("{at}/space"), "the handle"));
    }
    if !h.shape.drawn_on(h.on) {
        out.push(Invalid::manifest(
            &format!("{at}/shape"),
            "shapeTarget",
            format!(
                "a {} handle is not drawn on the {}",
                h.shape.as_str(),
                on_name(h.on)
            ),
        ));
    }
    let for_at = format!("{at}/for");
    let t = match target(m, &h.target) {
        None | Some(Target::Asset) => {
            return out.push(Invalid::manifest(
                &for_at,
                "handleTarget",
                format!(
                    "{:?} is not a handle target (item:<kind>, effect:<kind> or slot:<qualified>)",
                    h.target
                ),
            ));
        }
        Some(Target::Slot(s)) => {
            if !slot(m, s, false, &for_at, out) {
                return;
            }
            Target::Slot(s)
        }
        Some(t) => t,
    };
    let parts: Vec<&str> = h.binds.keys().map(String::as_str).collect();
    // On the timeline a point is a time (`at`), never an `x y` pair.
    let timeline_xy = h.shape == HandleShape::Point && h.on == On::Timeline && parts != ["at"];
    if !h.shape.parts().contains(&parts.as_slice()) || timeline_xy {
        let sets: Vec<String> = h.shape.parts().iter().map(|s| s.join(" ")).collect();
        return out.push(
            Invalid::manifest(
                &format!("{at}/binds"),
                "handleParts",
                format!(
                    "a {} handle binds exactly {}",
                    h.shape.as_str(),
                    sets.join(", or ")
                ),
            )
            .with("shape", h.shape.as_str()),
        );
    }
    for (part, b) in &h.binds {
        let ptr = format!("{at}/binds/{}", esc(part));
        if b.starts_with('@') {
            if slot(m, b, false, &ptr, out)
                && let Target::Slot(own) = &t
                && !(b.as_str() == *own || b.starts_with(&format!("{own}/")))
            {
                out.push(
                    Invalid::manifest(
                        &ptr,
                        "slotTarget",
                        format!("a handle for {own} binds paths of that slot"),
                    )
                    .with("slot", b.as_str()),
                );
            }
            continue;
        }
        let unknown = |why: String| Invalid::manifest(&ptr, "paramUnknown", why);
        match &t {
            Target::Item(_) | Target::KernelEffect(_) => match kernel_spec(&t, b) {
                None => out.push(unknown(format!("{b:?} is not a param of {}", h.target))),
                Some(spec) if !fits(part, h.on, &spec.ty) => out.push(
                    Invalid::manifest(
                        &ptr,
                        "bindType",
                        format!("{} is not of the type the {part} part takes", spec.path),
                    )
                    .with("param", b.as_str()),
                ),
                Some(_) => {}
            },
            Target::PackEffect { .. } if !dotted(b) => {
                out.push(unknown(format!("{b:?} is not a param name")))
            }
            Target::PackEffect { own: false } => out.push(
                Invalid::manifest(
                    &ptr,
                    "foreignParam",
                    format!(
                        "{} is another plugin's effect: a plugin's handle writes only its own",
                        h.target
                    ),
                )
                .with("param", b.as_str()),
            ),
            Target::PackEffect { own: true } => {}
            Target::Slot(_) => out.push(unknown(format!(
                "{b:?}: a slot handle binds slot paths (@<publisher>/<name>:<slot><pointer>)"
            ))),
            Target::Asset => unreachable!("refused above"),
        }
    }
}

/// `spaceTarget` for a time geometry (a range, a timeline point) in track units.
fn time_space(at: &str, what: &str) -> Invalid {
    Invalid::manifest(
        at,
        "spaceTarget",
        format!("{what} is over time: its space is time or itemTime, not track"),
    )
}

/// Whether a kernel param of type `ty` fits a part.
fn fits(part: &str, on: On, ty: &ParamType) -> bool {
    match part {
        "at" if on == On::Preview => matches!(ty, ParamType::Vec2 { .. }),
        "at" | "start" | "end" => matches!(ty, ParamType::Time { .. }),
        "x" | "y" | "w" | "h" | "angle" => matches!(ty, ParamType::Number { .. }),
        _ => false,
    }
}

/// A geometry argument's schema holds numbers only (an id for a pick).
fn geometry_ok(geometry: &str, node: &Value) -> bool {
    if geometry == "pick" {
        return node.get("type").and_then(Value::as_str) == Some("string");
    }
    numbers_only(node)
}

fn numbers_only(node: &Value) -> bool {
    match node.get("type").and_then(Value::as_str) {
        Some("number" | "integer") => true,
        // Closed (`additionalProperties: false`) and with every property numbers only.
        Some("object") => {
            node.get("additionalProperties") == Some(&Value::Bool(false))
                && node
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_some_and(|p| !p.is_empty() && p.values().all(numbers_only))
        }
        Some("array") => node.get("items").is_some_and(numbers_only),
        _ => false,
    }
}

fn tool(
    m: &Manifest,
    t: &Tool,
    handles: &[(&str, On)],
    at: &str,
    seen_chords: &mut BTreeSet<(String, Option<String>)>,
    out: &mut Vec<Invalid>,
) {
    when(t.when.as_ref(), &format!("{at}/when"), out);
    if let Some(kb) = &t.keybinding {
        super::keys::check_chord(
            kb,
            &format!("{at}/keybinding"),
            None,
            false,
            seen_chords,
            out,
        );
    }
    let sp = space(&t.space, t.on, &format!("{at}/space"), out);
    let geometry = t.gesture.geometry(t.on);
    if geometry == Some("range") && sp == Some(Space::Track) {
        out.push(time_space(&format!("{at}/space"), "a range"));
    }
    if geometry.is_none() {
        out.push(Invalid::manifest(
            &format!("{at}/gesture"),
            "gestureTarget",
            format!(
                "a {} gesture is not drawn on the {}",
                t.gesture.as_str(),
                on_name(t.on)
            ),
        ));
    }
    let pick = |p: &str, m: &str| Invalid::manifest(p, "toolPick", m.to_string());
    match (t.gesture == Gesture::Pick, t.pick) {
        (true, None) => out.push(pick(at, "a pick names what it picks (pick)")),
        (false, Some(_)) => out.push(pick(&format!("{at}/pick"), "only a pick gesture picks")),
        (true, Some(PickTarget::Track)) if t.on == On::Preview => out.push(pick(
            &format!("{at}/pick"),
            "a track is picked on the timeline",
        )),
        _ => {}
    }
    let mut seen = BTreeSet::new();
    for (i, o) in t.options.iter().flatten().enumerate() {
        if !seen.insert(*o as u8) {
            out.push(Invalid::manifest(
                &format!("{at}/options/{i}"),
                "toolOptions",
                "an option is listed once",
            ));
        }
    }
    if let Some(d) = &t.draft {
        let dat = format!("{at}/draft");
        match (&d.call, d.shape, &d.handles) {
            (Some(_), _, _) => out.push(
                Invalid::manifest(
                    &format!("{dat}/call"),
                    "reserved",
                    "a draft that calls the plugin is reserved (U8)",
                )
                .with("name", "draft.call"),
            ),
            (None, Some(s), None) if !s.drawn_on(t.on) => out.push(Invalid::manifest(
                &format!("{dat}/shape"),
                "shapeTarget",
                format!("a {} is not drawn on the {}", s.as_str(), on_name(t.on)),
            )),
            (None, Some(_), None) => {}
            (None, None, Some(hs)) => {
                for (i, h) in hs.iter().enumerate() {
                    let hat = format!("{dat}/handles/{i}");
                    match handles.iter().find(|(id, _)| id == h) {
                        None => out.push(
                            Invalid::manifest(
                                &hat,
                                "surfaceUnknown",
                                format!("{h:?} is not one of the plugin's handles"),
                            )
                            .with("surface", h.as_str()),
                        ),
                        Some((_, on)) if *on != t.on => out.push(
                            Invalid::manifest(
                                &hat,
                                "shapeTarget",
                                format!("handle {h} is not drawn on the {}", on_name(t.on)),
                            )
                            .with("surface", h.as_str()),
                        ),
                        Some(_) => {}
                    }
                }
            }
            _ => out.push(Invalid::manifest(
                &dat,
                "toolDraft",
                "a draft is a mark shape or the plugin's handles, exactly one",
            )),
        }
    }
    commit(m, t, geometry, at, out);
}

fn commit(m: &Manifest, t: &Tool, geometry: Option<&str>, at: &str, out: &mut Vec<Invalid>) {
    let name = t.commit.command.as_str();
    let cmd_at = format!("{at}/commit/command");
    let Some(cmd) = m.contributes.commands.iter().find(|c| c.name == name) else {
        return out.push(
            Invalid::manifest(
                &cmd_at,
                "commandUnknown",
                format!("{name:?} is not one of the plugin's commands"),
            )
            .with("command", name),
        );
    };
    let props = cmd.args.as_value().get("properties");
    let geometry_err = |p: &str, g: &str, why: String| {
        Invalid::manifest(p, "toolGeometry", why)
            .with("command", name)
            .with("geometry", g)
    };
    if let Some(g) = geometry {
        match props.and_then(|p| p.get(g)) {
            None => out.push(geometry_err(
                &cmd_at,
                g,
                format!("{name} has no argument {g:?} for the gesture's geometry"),
            )),
            Some(node) if !geometry_ok(g, node) => out.push(geometry_err(
                &cmd_at,
                g,
                format!("{name}'s {g:?} takes other than ids and numbers"),
            )),
            Some(_) => {}
        }
    }
    let scope = Scope {
        m,
        state: false,
        item: false,
    };
    for (arg, b) in t.commit.args.iter().flatten() {
        let ptr = format!("{at}/commit/args/{}", esc(arg));
        if Some(arg.as_str()) == geometry {
            out.push(geometry_err(
                &ptr,
                arg,
                format!("{arg} is the gesture's geometry, never bound by the manifest"),
            ));
        } else if props.and_then(|p| p.get(arg)).is_none() {
            out.push(
                Invalid::manifest(
                    &ptr,
                    "argUnknown",
                    format!("{name} has no argument {arg:?}"),
                )
                .with("command", name),
            );
        } else {
            bind(b, &ptr, false, scope, out);
        }
    }
}
