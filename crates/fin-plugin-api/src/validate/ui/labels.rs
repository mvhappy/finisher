//! The accessibility lint (first-class spec §5.16; plan 8K Task 6). A `button` (icon-only or
//! not), a tool, a handle or a rail item without a `label` message key is
//! `UI_LABEL_MISSING {surface, path}`: every control has a name a screen reader can say. The
//! typed members require `label`, so a missing one fails to parse; [`pre_read`] reads the
//! manifest's JSON when it does not parse and answers with this code before the generic schema
//! error. An overlay mapping without a `label` projection is only a warning ([`warnings`],
//! `overlayUnlabelled {surface, path}`), which `fin-plugin validate` prints.
//!
//! `surface` is the control's own id (a tool, handle or rail item), or for a button the id of
//! the pane it is in, or its card's pointer under `contributes.ui` (`surfaces/cards/<i>`).

use serde_json::{Value, json};

use super::super::Invalid;
use crate::manifest::Manifest;

const UI: &str = "/contributes/ui";

/// A lint warning: its code and details.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelWarning {
    /// `overlayUnlabelled`.
    pub code: &'static str,
    /// `{surface, path}`.
    pub details: Value,
}

/// Every control of `text`'s `contributes.ui` without a `label`, as `UI_LABEL_MISSING`, in this
/// order: panes' and cards' trees (depth first), tools, handles, rail items. `None` when every
/// control has one (or the JSON does not reach that far).
///
/// A registry archive is parsed by `fin-registry`'s package reader before `validate` runs, so
/// there the same manifest is refused as a schema error; `fin-plugin validate` (run before
/// publishing) and every other path answer with this code.
pub(in crate::validate) fn pre_read(text: &str) -> Option<Vec<Invalid>> {
    let v: Value = serde_json::from_str(text).ok()?;
    let ui = v.pointer(UI)?;
    let mut hits = Vec::new();
    let list = |p: &str| {
        ui.pointer(p)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    for (i, pane) in list("/surfaces/panes").enumerate() {
        let surface = id_or(pane, &format!("surfaces/panes/{i}"));
        let at = format!("{UI}/surfaces/panes/{i}/tree");
        trees(pane.get("tree"), &surface, &at, &mut hits);
    }
    for (i, card) in list("/surfaces/cards").enumerate() {
        let surface = format!("surfaces/cards/{i}");
        let at = format!("{UI}/surfaces/cards/{i}/tree");
        trees(card.get("tree"), &surface, &at, &mut hits);
    }
    for key in ["tools", "handles", "railItems"] {
        for (i, x) in list(&format!("/{key}")).enumerate() {
            if x.is_object() && x.get("label").is_none() {
                hits.push((id_or(x, &format!("{key}/{i}")), format!("{UI}/{key}/{i}")));
            }
        }
    }
    (!hits.is_empty()).then(|| {
        hits.into_iter()
            .map(|(surface, path)| {
                Invalid::new(
                    "UI_LABEL_MISSING",
                    format!(
                        "{path} has no label: every control needs a label message key (fc §5.16)"
                    ),
                    json!({ "surface": surface, "path": path }),
                )
            })
            .collect()
    })
}

fn id_or(x: &Value, fallback: &str) -> String {
    x.get("id")
        .and_then(Value::as_str)
        .map_or_else(|| fallback.to_string(), str::to_string)
}

fn trees(tree: Option<&Value>, surface: &str, at: &str, hits: &mut Vec<(String, String)>) {
    for (i, e) in tree
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        element(e, surface, &format!("{at}/{i}"), hits);
    }
}

fn element(e: &Value, surface: &str, at: &str, hits: &mut Vec<(String, String)>) {
    let Some(o) = e.as_object() else { return };
    if o.get("type").and_then(Value::as_str) == Some("button") && !o.contains_key("label") {
        hits.push((surface.to_string(), at.to_string()));
    }
    trees(o.get("children"), surface, &format!("{at}/children"), hits);
    for k in ["item", "empty"] {
        if let Some(x) = o.get(k) {
            element(x, surface, &format!("{at}/{k}"), hits);
        }
    }
}

/// `overlayUnlabelled {surface, path}` for each timeline, preview and clip overlay without a
/// `label`, in that order.
pub fn warnings(m: &Manifest) -> Vec<LabelWarning> {
    let Some(o) = m.contributes.ui.as_ref().and_then(|u| u.overlays.as_ref()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut warn = |id: &str, at: String| {
        out.push(LabelWarning {
            code: "overlayUnlabelled",
            details: json!({ "surface": id, "path": at }),
        })
    };
    for (key, list) in [("timeline", &o.timeline), ("preview", &o.preview)] {
        for (i, x) in list.iter().flatten().enumerate() {
            if x.label.is_none() {
                warn(&x.id, format!("{UI}/overlays/{key}/{i}"));
            }
        }
    }
    for (i, x) in o.clip.iter().flatten().enumerate() {
        if x.label.is_none() {
            warn(&x.id, format!("{UI}/overlays/clip/{i}"));
        }
    }
    out
}
