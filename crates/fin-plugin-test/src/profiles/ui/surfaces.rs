//! Classification, surface collection and empty-kind checks for the `ui` conformance profile.

use fin_plugin_api::Manifest;
use fin_plugin_api::contribution::ContributionKind;
use fin_plugin_api::manifest::ui::UiContributions;
use fin_plugin_api::validate::Invalid;
use fin_plugin_api::validate::ui::labels;
use serde_json::{Value, json};

use super::render::StatefulSurface;
use crate::profiles::judge::finding;
use crate::report::{Finding, UiReport, UiSurfaceReport};

/// Returns every declared `ui.*` kind in `ui` whose contribution list is empty (e.g.
/// `ui: {"themes": []}` or `ui: {"surfaces": {"panes": []}}`).
pub(super) fn empty_ui_kinds(ui: &UiContributions) -> Vec<&'static str> {
    use ContributionKind as K;
    let mut empty = Vec::new();
    let mut check_vec = |present_empty: bool, kind: K| {
        if present_empty {
            empty.push(kind.key());
        }
    };
    if let Some(s) = &ui.surfaces {
        let declared_surfaces = s.status_items.is_some()
            || s.badges.is_some()
            || s.toasts.is_some()
            || s.panes.is_some();
        let any_surface = s.status_items.as_ref().is_some_and(|v| !v.is_empty())
            || s.badges.as_ref().is_some_and(|v| !v.is_empty())
            || s.toasts.as_ref().is_some_and(|v| !v.is_empty())
            || s.panes.as_ref().is_some_and(|v| !v.is_empty());
        check_vec(declared_surfaces && !any_surface, K::UiSurfaces);
        check_vec(
            s.cards.as_ref().is_some_and(Vec::is_empty),
            K::UiSurfacesCards,
        );
    }
    check_vec(
        ui.inspectors.as_ref().is_some_and(Vec::is_empty),
        K::UiInspectors,
    );
    if let Some(o) = &ui.overlays {
        let declared_overlays = o.timeline.is_some() || o.preview.is_some();
        let any_overlay = o.timeline.as_ref().is_some_and(|v| !v.is_empty())
            || o.preview.as_ref().is_some_and(|v| !v.is_empty());
        check_vec(declared_overlays && !any_overlay, K::UiOverlays);
        check_vec(
            o.clip.as_ref().is_some_and(Vec::is_empty),
            K::UiOverlaysClip,
        );
    }
    check_vec(
        ui.rail_items.as_ref().is_some_and(Vec::is_empty),
        K::UiRailItems,
    );
    check_vec(ui.menus.as_ref().is_some_and(Vec::is_empty), K::UiMenus);
    check_vec(
        ui.keybindings.as_ref().is_some_and(Vec::is_empty),
        K::UiKeybindings,
    );
    check_vec(ui.keymaps.as_ref().is_some_and(Vec::is_empty), K::UiKeymaps);
    check_vec(ui.themes.as_ref().is_some_and(Vec::is_empty), K::UiThemes);
    check_vec(ui.layouts.as_ref().is_some_and(Vec::is_empty), K::UiLayouts);
    check_vec(ui.panels.as_ref().is_some_and(Vec::is_empty), K::UiPanels);
    check_vec(ui.handles.as_ref().is_some_and(Vec::is_empty), K::UiHandles);
    check_vec(ui.tools.as_ref().is_some_and(Vec::is_empty), K::UiTools);
    check_vec(ui.editors.as_ref().is_some_and(Vec::is_empty), K::UiEditors);
    empty
}

/// Whether `m` declares at least one non-empty `ui.*` contribution.
pub(super) fn has_ui_contributions(m: &Manifest) -> bool {
    let Some(ui) = &m.contributes.ui else {
        return false;
    };
    let declared = ui.kinds();
    !declared.is_empty() && empty_ui_kinds(ui).len() < declared.len()
}

/// Whether `id` names one of `m`'s renderable surfaces (`statusItems` or `panes`, matching
/// `apps/finisherd/src/plugins/ui/render.ts`'s `surfaceOf`).
pub(super) fn has_renderable_surface(m: &Manifest, id: &str) -> bool {
    let Some(s) = m.contributes.ui.as_ref().and_then(|u| u.surfaces.as_ref()) else {
        return false;
    };
    s.status_items.iter().flatten().any(|item| item.id == id)
        || s.panes.iter().flatten().any(|pane| pane.id == id)
}

/// Maps a `fin_plugin_api::validate` refusal into one of the `ui` profile's check buckets.
pub(super) fn classify_invalid(inv: &Invalid) -> &'static str {
    if inv.code == "UI_AGENT_PARITY" {
        return "parity";
    }
    if inv.code == "UI_LABEL_MISSING" {
        return "labels";
    }
    let path = inv
        .details
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("");
    let reason = inv
        .details
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("");
    if path.starts_with("/contributes/ui/themes")
        || matches!(
            reason,
            "themeName"
                | "duplicateTheme"
                | "tokenLocked"
                | "tokenUnknown"
                | "tokenCssOrUrl"
                | "tokenValue"
                | "fontFamilyUnknown"
        )
    {
        return "theme";
    }
    if matches!(
        reason,
        "commandUnknown"
            | "foreignCommand"
            | "agentOnlyCommand"
            | "commandRef"
            | "argUnknown"
            | "argPointer"
            | "buttonTarget"
            | "menuTarget"
            | "menuArgIdsOnly"
            | "menuArgType"
            | "menuActionArgs"
            | "panelCommands"
            | "toolGeometry"
            | "uiOnlyCommand"
    ) {
        return "commands";
    }
    if path.starts_with("/contributes/ui/keybindings")
        || path.starts_with("/contributes/ui/keymaps")
        || matches!(
            reason,
            "chord"
                | "reservedChord"
                | "duplicateKeybinding"
                | "bindingTarget"
                | "trustActionUnbindable"
                | "keymapCount"
                | "keymapName"
                | "duplicateKeymap"
                | "keymapExtends"
                | "keymapExtendsCycle"
                | "keymapExtendsDepth"
        )
    {
        return "keybindings";
    }
    if path.contains("/dependsOn")
        || path.contains("/state")
        || matches!(
            reason,
            "stateSchema"
                | "stateUndeclared"
                | "statePointer"
                | "contextPath"
                | "liveSource"
                | "liveSourceUnknown"
        )
    {
        return "state";
    }
    if path.starts_with("/messages")
        || path.starts_with("/locales")
        || matches!(
            reason,
            "messageKey"
                | "messageKeyMissing"
                | "messagesMissing"
                | "localeEnMissing"
                | "messagesCatalogue"
                | "locale"
        )
    {
        return "messages";
    }
    if inv.code == "UI_SPACE_UNKNOWN"
        || path.starts_with("/contributes/ui")
        || inv.message.contains("contributes.ui")
    {
        return "surfaces";
    }
    "manifest"
}

pub(super) fn push_invalid_findings(problems: Vec<Invalid>, out: &mut Vec<Finding>) {
    for p in problems {
        let check = classify_invalid(&p);
        let subject = p
            .details
            .get("surface")
            .and_then(Value::as_str)
            .or_else(|| p.details.get("command").and_then(Value::as_str))
            .or_else(|| p.details.get("path").and_then(Value::as_str))
            .map(str::to_owned);
        out.push(finding(
            check,
            &p.code,
            subject.as_deref(),
            None,
            p.message,
            Value::Object(p.details),
        ));
    }
}

pub(super) fn collect_ui_report(m: &Manifest) -> (UiReport, Vec<StatefulSurface<'_>>) {
    let Some(ui) = &m.contributes.ui else {
        return (
            UiReport {
                kinds: Vec::new(),
                surfaces: Vec::new(),
                themes: Vec::new(),
                keymaps: Vec::new(),
                layouts: Vec::new(),
                warnings: Vec::new(),
            },
            Vec::new(),
        );
    };
    let kinds = ui.kinds().into_iter().map(|k| k.key()).collect();
    let mut surfaces = Vec::new();
    let mut stateful = Vec::new();
    collect_surfaces(ui, &mut surfaces, &mut stateful);
    let themes = ui.themes.iter().flatten().map(|t| t.name.clone()).collect();
    let keymaps = ui
        .keymaps
        .iter()
        .flatten()
        .map(|k| k.name.clone())
        .collect();
    let layouts = ui
        .layouts
        .iter()
        .flatten()
        .map(|l| l.name.clone())
        .collect();
    let warnings = labels::warnings(m)
        .into_iter()
        .map(|w| json!({ "code": w.code, "details": w.details }))
        .collect();
    (
        UiReport {
            kinds,
            surfaces,
            themes,
            keymaps,
            layouts,
            warnings,
        },
        stateful,
    )
}

fn collect_surfaces<'a>(
    ui: &'a UiContributions,
    surfaces: &mut Vec<UiSurfaceReport>,
    stateful: &mut Vec<StatefulSurface<'a>>,
) {
    let mut push = |kind: &'static str, id: String, is_stateful: bool| -> usize {
        let idx = surfaces.len();
        surfaces.push(UiSurfaceReport {
            kind,
            id,
            stateful: is_stateful,
            context: None,
            state: None,
            document_json: None,
            render: None,
        });
        idx
    };
    if let Some(s) = &ui.surfaces {
        for item in s.status_items.iter().flatten() {
            let idx = push("statusItem", item.id.clone(), item.state.is_some());
            if let Some(schema) = &item.state {
                stateful.push(StatefulSurface {
                    report_index: idx,
                    id: &item.id,
                    schema,
                    depends_on: item.depends_on.as_deref().unwrap_or_default(),
                });
            }
        }
        for b in s.badges.iter().flatten() {
            push("badge", b.id.clone(), false);
        }
        for t in s.toasts.iter().flatten() {
            push("toast", t.id.clone(), false);
        }
        for pane in s.panes.iter().flatten() {
            let idx = push("pane", pane.id.clone(), pane.state.is_some());
            if let Some(schema) = &pane.state {
                stateful.push(StatefulSurface {
                    report_index: idx,
                    id: &pane.id,
                    schema,
                    depends_on: pane.depends_on.as_deref().unwrap_or_default(),
                });
            }
        }
        for card in s.cards.iter().flatten() {
            push("card", card.command.clone(), false);
        }
    }
    for x in ui.inspectors.iter().flatten() {
        push("inspector", x.id.clone(), false);
    }
    for x in ui.rail_items.iter().flatten() {
        push("railItem", x.id.clone(), false);
    }
    for x in ui.handles.iter().flatten() {
        push("handle", x.id.clone(), false);
    }
    for x in ui.tools.iter().flatten() {
        push("tool", x.id.clone(), false);
    }
    if let Some(o) = &ui.overlays {
        for x in o
            .timeline
            .iter()
            .flatten()
            .chain(o.preview.iter().flatten())
        {
            push("overlay", x.id.clone(), false);
        }
        for x in o.clip.iter().flatten() {
            push("clipOverlay", x.id.clone(), false);
        }
    }
    for x in ui.editors.iter().flatten() {
        push("editor", x.id.clone(), false);
    }
    for x in ui.panels.iter().flatten() {
        push("panel", x.id.clone(), false);
    }
}
