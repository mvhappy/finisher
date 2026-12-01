//! Status items, badges, toasts, panes, inspectors and rail items (first-class spec §5.3, §5.4,
//! §5.13; plan 8K Task 2), checked wherever listed (a host that does not consume the kind also
//! refuses it, `content`). Reasons, all `PLUGIN_MANIFEST_INVALID` at the offending pointer:
//! `surfaceId` (an id that is not a content name), `duplicateSurface` (one id for two of the
//! plugin's surfaces), `stateSchema {problem, at}` (a `state` outside the argument schema
//! subset), `stateUndeclared` (`dependsOn` with no `state`), `schema` (a live source among the
//! dependencies that rerun `ui.render`, fc §5.13 revision 17), `contextPath`, `surfaceUnknown`
//! (a rail item opening a pane the plugin lacks), and for inspectors `inspectorTarget`,
//! `inspectorEntry`, `paramUnknown`, `slotPath`, `kernelParamTitle {param}` and
//! `kernelParamInput {param}` (a kernel param keeps the host's title and control: fc §5.3, an
//! inspector only groups, orders and labels), and `foreignParamTitle` and `foreignParamInput`
//! (another plugin's effect param or slot); the tree's own in [`super::tree`].
//!
//! Surface ids are unique across the plugin's surfaces, read in this order: `statusItems`,
//! `badges`, `toasts`, `panes`, `inspectors`, `railItems`, each list by index; a repeated id is
//! `duplicateSurface` at its second occurrence in that order.

use std::collections::BTreeMap;

use fin_core::params::{Scope as ParamScope, effect_kinds, specs};

use super::super::Invalid;
use super::tree::{Scope, bind, call, element, input, text, when};
use crate::content_ref::is_content_name;
use crate::manifest::Manifest;
use crate::manifest::ui::context::{PathClass, classify, qualified, slot_plugin, slot_target};
use crate::manifest::ui::surfaces::{Inspector, RailTarget};
use crate::schema_subset::SchemaSubset;

const UI: &str = "/contributes/ui";

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    let Some(ui) = &m.contributes.ui else { return };
    ids(m, out);
    let plain = Scope {
        m,
        state: false,
        item: false,
    };
    let surfaces = ui.surfaces.as_ref();
    for (i, s) in surfaces
        .and_then(|s| s.status_items.as_ref())
        .into_iter()
        .flatten()
        .enumerate()
    {
        let at = format!("{UI}/surfaces/statusItems/{i}");
        let sc = Scope {
            state: s.state.is_some(),
            ..plain
        };
        state(s.state.as_ref(), s.depends_on.as_deref(), &at, out);
        if let Some(t) = &s.text {
            text(t, &format!("{at}/text"), true, sc, out);
        }
        if let Some(b) = &s.progress {
            bind(b, &format!("{at}/progress"), true, sc, out);
        }
        if let Some(c) = &s.command {
            call(c, &format!("{at}/command"), sc, out);
        }
        when(s.when.as_ref(), &format!("{at}/when"), out);
    }
    for (i, b) in surfaces
        .and_then(|s| s.badges.as_ref())
        .into_iter()
        .flatten()
        .enumerate()
    {
        when(
            b.when.as_ref(),
            &format!("{UI}/surfaces/badges/{i}/when"),
            out,
        );
    }
    for (i, p) in surfaces
        .and_then(|s| s.panes.as_ref())
        .into_iter()
        .flatten()
        .enumerate()
    {
        let at = format!("{UI}/surfaces/panes/{i}");
        let sc = Scope {
            state: p.state.is_some(),
            ..plain
        };
        state(p.state.as_ref(), p.depends_on.as_deref(), &at, out);
        super::layouts::check_pane_geometry(p, &at, out);
        for (j, e) in p.tree.iter().enumerate() {
            element(e, &format!("{at}/tree/{j}"), sc, out);
        }
        when(p.when.as_ref(), &format!("{at}/when"), out);
    }
    for (i, x) in ui.inspectors.iter().flatten().enumerate() {
        inspector(m, x, &format!("{UI}/inspectors/{i}"), out);
    }
    let panes: Vec<&str> = surfaces
        .and_then(|s| s.panes.as_ref())
        .into_iter()
        .flatten()
        .map(|p| p.id.as_str())
        .collect();
    let panels: Vec<&str> = ui
        .panels
        .iter()
        .flatten()
        .filter_map(|p| p.get("id").and_then(serde_json::Value::as_str))
        .collect();
    for (i, r) in ui.rail_items.iter().flatten().enumerate() {
        let at = format!("{UI}/railItems/{i}");
        match &r.opens {
            RailTarget::Pane(id) if !panes.contains(&id.as_str()) => {
                out.push(
                    Invalid::manifest(
                        &format!("{at}/opens"),
                        "surfaceUnknown",
                        format!("{id:?} is not one of the plugin's panes"),
                    )
                    .with("surface", id.as_str()),
                );
            }
            RailTarget::Panel(id) if !panels.contains(&id.as_str()) => {
                out.push(
                    Invalid::manifest(
                        &format!("{at}/opens"),
                        "surfaceUnknown",
                        format!("{id:?} is not one of the plugin's panels"),
                    )
                    .with("surface", id.as_str()),
                );
            }
            _ => {}
        }
        when(r.when.as_ref(), &format!("{at}/when"), out);
    }
}

/// Every surface id with its pointer.
fn ids(m: &Manifest, out: &mut Vec<Invalid>) {
    let Some(ui) = &m.contributes.ui else { return };
    let mut all: Vec<(String, &str)> = Vec::new();
    if let Some(s) = &ui.surfaces {
        let groups: [(&str, Vec<&str>); 4] = [
            (
                "statusItems",
                s.status_items
                    .iter()
                    .flatten()
                    .map(|x| x.id.as_str())
                    .collect(),
            ),
            (
                "badges",
                s.badges.iter().flatten().map(|x| x.id.as_str()).collect(),
            ),
            (
                "toasts",
                s.toasts.iter().flatten().map(|x| x.id.as_str()).collect(),
            ),
            (
                "panes",
                s.panes.iter().flatten().map(|x| x.id.as_str()).collect(),
            ),
        ];
        for (key, ids) in groups {
            for (i, id) in ids.into_iter().enumerate() {
                all.push((format!("{UI}/surfaces/{key}/{i}/id"), id));
            }
        }
    }
    for (i, x) in ui.inspectors.iter().flatten().enumerate() {
        all.push((format!("{UI}/inspectors/{i}/id"), x.id.as_str()));
    }
    for (i, x) in ui.rail_items.iter().flatten().enumerate() {
        all.push((format!("{UI}/railItems/{i}/id"), x.id.as_str()));
    }
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for (at, id) in &all {
        if !is_content_name(id) {
            out.push(Invalid::manifest(
                at,
                "surfaceId",
                format!("{id:?} is not a surface id ([a-z0-9][a-z0-9-]{{0,63}})"),
            ));
        } else if let Some(first) = seen.insert(id, at) {
            out.push(
                Invalid::manifest(at, "duplicateSurface", format!("{id} is also {first}"))
                    .with("id", *id),
            );
        }
    }
}

/// A surface's `state` schema and the `dependsOn` paths that rerun `ui.render`.
fn state(schema: Option<&SchemaSubset>, deps: Option<&[String]>, at: &str, out: &mut Vec<Invalid>) {
    if let Some(s) = schema
        && let Err(e) = s.check()
    {
        out.push(
            Invalid::manifest(
                &format!("{at}/state"),
                "stateSchema",
                format!(
                    "the state schema is outside the subset at {:?}: {}",
                    e.at, e.message
                ),
            )
            .with("problem", e.problem)
            .with("at", e.at),
        );
    }
    let Some(deps) = deps else { return };
    if schema.is_none() && !deps.is_empty() {
        out.push(Invalid::manifest(
            &format!("{at}/dependsOn"),
            "stateUndeclared",
            "dependencies rerun ui.render, which needs the surface's `state` schema",
        ));
        return;
    }
    for (i, p) in deps.iter().enumerate() {
        let ptr = format!("{at}/dependsOn/{i}");
        match classify(p) {
            Some(PathClass::Context) => {}
            Some(PathClass::Live) => out.push(
                Invalid::manifest(
                    &ptr,
                    "schema",
                    format!("{p} is a live source: a live source never reruns ui.render"),
                )
                .with("source", p.as_str()),
            ),
            None => out.push(
                Invalid::manifest(
                    &ptr,
                    "contextPath",
                    format!("{p:?} is not a host-context path"),
                )
                .with("value", p.as_str()),
            ),
        }
    }
}

/// What an inspector is for.
enum Target<'a> {
    Asset,
    Item(&'a str),
    KernelEffect(&'a str),
    PackEffect { own: bool },
}

fn target<'a>(m: &Manifest, t: &'a str) -> Option<Target<'a>> {
    if t == "asset" {
        return Some(Target::Asset);
    }
    if let Some(k) = t.strip_prefix("item:") {
        let known = specs()
            .iter()
            .any(|s| matches!(s.scope, ParamScope::Item { kinds } if kinds.contains(&k)));
        return known.then_some(Target::Item(k));
    }
    let k = t.strip_prefix("effect:")?;
    if effect_kinds().contains(&k) {
        Some(Target::KernelEffect(k))
    } else if qualified(k) {
        let own = k
            .split_once(':')
            .is_some_and(|(id, _)| id == m.id.to_string());
        Some(Target::PackEffect { own })
    } else {
        None
    }
}

/// The kernel param path an entry's `param` names, when it is a kernel param that exists.
fn kernel_param(t: &Target, p: &str) -> Option<String> {
    let found = |path: String, ok: &dyn Fn(&ParamScope) -> bool| {
        specs()
            .iter()
            .any(|s| s.path == path && ok(&s.scope))
            .then_some(path)
    };
    match *t {
        Target::Item(k) => found(
            p.to_string(),
            &|s| matches!(s, ParamScope::Item { kinds } if kinds.contains(&k)),
        ),
        Target::KernelEffect(k) => found(
            format!("{k}.{p}"),
            &|s| matches!(s, ParamScope::Effect { kind } if *kind == k),
        ),
        Target::Asset | Target::PackEffect { .. } => None,
    }
}

/// Whose an inspector entry's param or slot is.
enum Owner {
    /// A kernel param, by its full path.
    Kernel(String),
    /// Another plugin's effect param or slot, described.
    Foreign(String),
    /// The plugin's own effect param.
    OwnParam,
    /// The plugin's own slot.
    OwnSlot,
}

fn inspector(m: &Manifest, x: &Inspector, at: &str, out: &mut Vec<Invalid>) {
    when(x.when.as_ref(), &format!("{at}/when"), out);
    let Some(t) = target(m, &x.target) else {
        return out.push(Invalid::manifest(
            &format!("{at}/for"),
            "inspectorTarget",
            format!(
                "{:?} is not an inspector target (item:<kind>, effect:<kind> or asset)",
                x.target
            ),
        ));
    };
    let me = m.id.to_string();
    for (j, e) in x.entries.iter().enumerate() {
        let at = format!("{at}/entries/{j}");
        let (label_at, input_at) = (format!("{at}/label"), format!("{at}/input"));
        let owner = match (&e.param, &e.slot) {
            (Some(p), None) => match &t {
                Target::Item(_) | Target::KernelEffect(_) => match kernel_param(&t, p) {
                    Some(path) => Owner::Kernel(path),
                    None => {
                        out.push(Invalid::manifest(
                            &format!("{at}/param"),
                            "paramUnknown",
                            format!("{p:?} is not a param of {}", x.target),
                        ));
                        continue;
                    }
                },
                Target::Asset => {
                    out.push(Invalid::manifest(
                        &format!("{at}/param"),
                        "paramUnknown",
                        format!("an asset has no param {p:?}; name a slot"),
                    ));
                    continue;
                }
                Target::PackEffect { own: true } => Owner::OwnParam,
                Target::PackEffect { own: false } => {
                    Owner::Foreign(format!("{} is another plugin's effect", x.target))
                }
            },
            (None, Some(s)) if !slot_target(s) => {
                out.push(Invalid::manifest(
                    &format!("{at}/slot"),
                    "slotPath",
                    format!("{s:?} is not a slot path @<publisher>/<name>:<slot><pointer>"),
                ));
                continue;
            }
            (None, Some(s)) if slot_plugin(s) == Some(me.as_str()) => Owner::OwnSlot,
            (None, Some(s)) => Owner::Foreign(format!("{s} is another plugin's slot")),
            _ => {
                out.push(Invalid::manifest(
                    &at,
                    "inspectorEntry",
                    "an inspector entry names a param or a slot, exactly one",
                ));
                continue;
            }
        };
        match owner {
            Owner::Kernel(path) => {
                if e.label.is_some() {
                    out.push(
                        Invalid::manifest(
                            &label_at,
                            "kernelParamTitle",
                            format!("{path} is a kernel param: it keeps the host's title"),
                        )
                        .with("param", path.as_str()),
                    );
                }
                if e.input.is_some() {
                    out.push(
                        Invalid::manifest(
                            &input_at,
                            "kernelParamInput",
                            format!("{path} is a kernel param: it keeps the host's control"),
                        )
                        .with("param", path.as_str()),
                    );
                }
            }
            Owner::Foreign(what) => {
                if e.label.is_some() {
                    out.push(Invalid::manifest(
                        &label_at,
                        "foreignParamTitle",
                        format!("{what}: it keeps its title"),
                    ));
                }
                if e.input.is_some() {
                    out.push(Invalid::manifest(
                        &input_at,
                        "foreignParamInput",
                        format!("{what}: it keeps its control"),
                    ));
                }
            }
            Owner::OwnSlot if e.label.is_none() => out.push(Invalid::manifest(
                &at,
                "inspectorEntry",
                "the plugin's own slot is labelled with one of its message keys",
            )),
            Owner::OwnSlot | Owner::OwnParam => {
                if let Some(i) = &e.input {
                    input(i, &input_at, out);
                }
            }
        }
    }
}
