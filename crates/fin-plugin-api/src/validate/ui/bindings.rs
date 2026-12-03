//! What UI contributions bind to in the kernel and the plugin (first-class spec §5.3, §5.12,
//! §5.13; plan 8K Tasks 2–3): the targets an inspector, a handle or a clip overlay is for
//! (`item:<kind>`, `effect:<kind>`, `asset`, `slot:<qualified>`), kernel params through
//! `fin_core::params::specs()`, the plugin's own slots, and coordinate spaces. Reasons, all
//! `PLUGIN_MANIFEST_INVALID` at the offending pointer but the first:
//! - `UI_SPACE_UNKNOWN {space}`: a space outside the closed table; `spaceTarget`: a known space
//!   not drawn where the contribution is (the picture's spaces on the preview, time and tracks
//!   on the timeline);
//! - `slotPath`; `slotUndeclared {slot}`: the plugin's own slot that its `slots`
//!   contribution does not declare by name (the kind itself is refused as
//!   `PLUGIN_CONTRIBUTION_UNSUPPORTED {kind: slots}` until the host serves it, 8H Task 13);
//!   `foreignSlot {slot}`: another plugin's slot where only the plugin's own may be written.
//!
//! A pack effect's params are checked by name only until its ParamSpecs exist (8H; plan 8K
//! Task 15 checks slot, path and pack-effect bindings in full).

use fin_core::params::{ParamSpec, Scope as ParamScope, effect_kinds, specs};
use serde_json::json;

use super::super::Invalid;
use crate::manifest::Manifest;
use crate::manifest::ui::context::{qualified, slot_plugin, slot_target};
use crate::manifest::ui::spaces::{On, Space};

/// What an inspector, a handle or a clip overlay is for.
pub(super) enum Target<'a> {
    Asset,
    Item(&'a str),
    KernelEffect(&'a str),
    PackEffect {
        own: bool,
    },
    /// A qualified slot `@<publisher>/<name>:<slot>`.
    Slot(&'a str),
}

pub(super) fn target<'a>(m: &Manifest, t: &'a str) -> Option<Target<'a>> {
    if t == "asset" {
        return Some(Target::Asset);
    }
    if let Some(k) = t.strip_prefix("item:") {
        let known = specs().iter().any(
            |s| matches!(&s.scope, ParamScope::Item { kinds } if kinds.iter().any(|x| x == k)),
        );
        return known.then_some(Target::Item(k));
    }
    if let Some(s) = t.strip_prefix("slot:") {
        return qualified(s).then_some(Target::Slot(s));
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

/// The kernel param spec `p` names on `t` (an item kind's path, or an effect kind's param).
pub(super) fn kernel_spec(t: &Target, p: &str) -> Option<&'static ParamSpec> {
    let find = |path: String, ok: &dyn Fn(&ParamScope) -> bool| {
        specs().iter().find(|s| s.path == path && ok(&s.scope))
    };
    match *t {
        Target::Item(k) => find(
            p.to_string(),
            &|s| matches!(s, ParamScope::Item { kinds } if kinds.iter().any(|x| x == k)),
        ),
        Target::KernelEffect(k) => find(
            format!("{k}.{p}"),
            &|s| matches!(s, ParamScope::Effect { kind } if *kind == k),
        ),
        Target::Asset | Target::PackEffect { .. } | Target::Slot(_) => None,
    }
}

/// The kernel param path an entry's `param` names, when it is a kernel param that exists.
pub(super) fn kernel_param(t: &Target, p: &str) -> Option<String> {
    kernel_spec(t, p).map(|s| s.path.to_string())
}

/// Whether the manifest's `slots` declares the slot `slot` (`@<publisher>/<name>:<slot><pointer>`)
/// names: the part after the `:` up to the pointer is one of its slot names.
fn slot_declared(m: &Manifest, slot: &str) -> bool {
    let name = slot
        .split_once(':')
        .map(|(_, rest)| rest.split('/').next().unwrap_or(rest));
    name.is_some_and(|n| m.contributes.slots.iter().flatten().any(|s| s.name == n))
}

/// A slot path `slot` (`@<publisher>/<name>:<slot><pointer>`) a contribution writes or reads:
/// well formed, and when the plugin's own, declared in its `slots`; another plugin's is refused
/// unless `foreign_ok` (a read). `true` when it passed.
pub(super) fn slot(
    m: &Manifest,
    slot: &str,
    foreign_ok: bool,
    at: &str,
    out: &mut Vec<Invalid>,
) -> bool {
    let (reason, message) = if !slot_target(slot) {
        (
            "slotPath",
            format!("{slot:?} is not a slot path @<publisher>/<name>:<slot><pointer>"),
        )
    } else if slot_plugin(slot) != Some(m.id.to_string().as_str()) {
        if foreign_ok {
            return true;
        }
        (
            "foreignSlot",
            format!("{slot} is another plugin's slot: a plugin writes only its own"),
        )
    } else if !slot_declared(m, slot) {
        (
            "slotUndeclared",
            format!("{slot} is the plugin's slot, which its `slots` contribution does not declare"),
        )
    } else {
        return true;
    };
    let e = Invalid::manifest(at, reason, message);
    out.push(if reason == "slotPath" {
        e
    } else {
        e.with("slot", slot)
    });
    false
}

/// The space named `s`, drawn on `on`: `UI_SPACE_UNKNOWN {space}` for a name outside the table,
/// `spaceTarget` for one drawn elsewhere.
pub(super) fn space(s: &str, on: On, at: &str, out: &mut Vec<Invalid>) -> Option<Space> {
    let Some(sp) = Space::parse(s) else {
        out.push(Invalid::new(
            "UI_SPACE_UNKNOWN",
            format!(
                "{s:?} is not a coordinate space (canvas, item, source, time, itemTime, track)"
            ),
            json!({ "space": s, "path": at }),
        ));
        return None;
    };
    if sp.on() != on {
        out.push(Invalid::manifest(
            at,
            "spaceTarget",
            format!("{s} is not drawn on the {}", on_name(on)),
        ));
        return None;
    }
    Some(sp)
}

pub(super) fn on_name(on: On) -> &'static str {
    match on {
        On::Preview => "preview",
        On::Timeline => "timeline",
    }
}
