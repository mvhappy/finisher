//! The message keys the UI contributions reference (first-class spec §5.3: strings are message
//! keys in the plugin's catalogue), as (JSON pointer, key), for `validate::messages`, which
//! checks each is well formed and in the `en` catalogue: surfaces' labels, titles and messages,
//! every key in a tree (titles, texts, labels), inspector titles and entry labels, rail item
//! labels, the `description`s of state schemas, handles' labels, tools' titles and labels, and
//! overlays' labels.

use crate::manifest::Manifest;
use crate::manifest::ui::vocab::{Element, Text};

const UI: &str = "/contributes/ui";

type Keys = Vec<(String, String)>;

fn key(out: &mut Keys, at: String, k: &str) {
    out.push((at, k.to_string()));
}

fn text(out: &mut Keys, at: &str, t: &Text) {
    if let Some(k) = &t.key {
        key(out, format!("{at}/key"), k);
    }
}

fn element(out: &mut Keys, at: &str, e: &Element) {
    let child = |k: &str| format!("{at}/{k}");
    match e {
        Element::Section {
            title, children, ..
        } => {
            if let Some(t) = title {
                text(out, &child("title"), t);
            }
            for (i, c) in children.iter().enumerate() {
                element(out, &format!("{at}/children/{i}"), c);
            }
        }
        Element::Row { children, .. } => {
            for (i, c) in children.iter().enumerate() {
                element(out, &format!("{at}/children/{i}"), c);
            }
        }
        Element::Text { text: t, .. } => text(out, &child("text"), t),
        Element::Empty { text: t } => {
            if let Some(t) = t {
                text(out, &child("text"), t);
            }
        }
        Element::List { item, empty, .. } => {
            element(out, &child("item"), item);
            if let Some(e) = empty {
                element(out, &child("empty"), e);
            }
        }
        Element::Field { label, .. }
        | Element::Button { label, .. }
        | Element::Drop { label, .. } => key(out, child("label"), label),
        Element::Progress { label, .. } | Element::Meter { label, .. } => {
            if let Some(l) = label {
                key(out, child("label"), l);
            }
        }
        Element::Thumb { .. } | Element::View(_) => {}
    }
}

fn state(out: &mut Keys, at: &str, s: Option<&crate::schema_subset::SchemaSubset>) {
    for (ptr, k) in s.iter().flat_map(|s| s.descriptions()) {
        out.push((format!("{at}/state{ptr}"), k));
    }
}

pub(in crate::validate) fn keys(m: &Manifest) -> Keys {
    let mut out = Vec::new();
    let Some(ui) = &m.contributes.ui else {
        return out;
    };
    if let Some(s) = &ui.surfaces {
        for (i, x) in s.status_items.iter().flatten().enumerate() {
            let at = format!("{UI}/surfaces/statusItems/{i}");
            key(&mut out, format!("{at}/label"), &x.label);
            if let Some(t) = &x.text {
                text(&mut out, &format!("{at}/text"), t);
            }
            state(&mut out, &at, x.state.as_ref());
        }
        for (i, x) in s.badges.iter().flatten().enumerate() {
            key(
                &mut out,
                format!("{UI}/surfaces/badges/{i}/label"),
                &x.label,
            );
        }
        for (i, x) in s.toasts.iter().flatten().enumerate() {
            key(
                &mut out,
                format!("{UI}/surfaces/toasts/{i}/message"),
                &x.message,
            );
        }
        for (i, x) in s.panes.iter().flatten().enumerate() {
            let at = format!("{UI}/surfaces/panes/{i}");
            key(&mut out, format!("{at}/title"), &x.title);
            for (j, e) in x.tree.iter().enumerate() {
                element(&mut out, &format!("{at}/tree/{j}"), e);
            }
            state(&mut out, &at, x.state.as_ref());
        }
    }
    for (i, x) in ui.inspectors.iter().flatten().enumerate() {
        let at = format!("{UI}/inspectors/{i}");
        if let Some(t) = &x.title {
            key(&mut out, format!("{at}/title"), t);
        }
        for (j, e) in x.entries.iter().enumerate() {
            if let Some(l) = &e.label {
                key(&mut out, format!("{at}/entries/{j}/label"), l);
            }
        }
    }
    for (i, x) in ui.rail_items.iter().flatten().enumerate() {
        key(&mut out, format!("{UI}/railItems/{i}/label"), &x.label);
    }
    for (i, t) in ui.themes.iter().flatten().enumerate() {
        if let Some(title) = &t.title {
            key(&mut out, format!("{UI}/themes/{i}/title"), title);
        }
    }
    for (i, l) in ui.layouts.iter().flatten().enumerate() {
        if let Some(title) = &l.title {
            key(&mut out, format!("{UI}/layouts/{i}/title"), title);
        }
    }
    for (i, x) in ui.keymaps.iter().flatten().enumerate() {
        key(&mut out, format!("{UI}/keymaps/{i}/title"), &x.title);
    }
    for (i, x) in ui.handles.iter().flatten().enumerate() {
        key(&mut out, format!("{UI}/handles/{i}/label"), &x.label);
    }
    for (i, x) in ui.tools.iter().flatten().enumerate() {
        key(&mut out, format!("{UI}/tools/{i}/title"), &x.title);
        key(&mut out, format!("{UI}/tools/{i}/label"), &x.label);
    }
    if let Some(o) = &ui.overlays {
        let lanes = [("timeline", &o.timeline), ("preview", &o.preview)];
        for (k, list) in lanes {
            for (i, x) in list.iter().flatten().enumerate() {
                if let Some(l) = &x.label {
                    key(&mut out, format!("{UI}/overlays/{k}/{i}/label"), l);
                }
            }
        }
        for (i, x) in o.clip.iter().flatten().enumerate() {
            if let Some(l) = &x.label {
                key(&mut out, format!("{UI}/overlays/clip/{i}/label"), l);
            }
        }
    }
    for (i, x) in ui.panels.iter().flatten().enumerate() {
        key(&mut out, format!("{UI}/panels/{i}/title"), &x.title);
    }
    for (i, x) in ui.editors.iter().flatten().enumerate() {
        key(&mut out, format!("{UI}/editors/{i}/title"), &x.title);
    }
    for (i, x) in ui
        .surfaces
        .iter()
        .flat_map(|s| s.cards.iter().flatten())
        .enumerate()
    {
        for (j, e) in x.tree.iter().enumerate() {
            element(&mut out, &format!("{UI}/surfaces/cards/{i}/tree/{j}"), e);
        }
        state(
            &mut out,
            &format!("{UI}/surfaces/cards/{i}"),
            Some(&x.state),
        );
    }
    out
}
