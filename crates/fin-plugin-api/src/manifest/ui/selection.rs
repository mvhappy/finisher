//! The theme and layout a client shows (plan 8K Task 4; first-class spec §4.3, §5.6, §5.7): the
//! consumer of 8I's class-V kernel keys `ui.theme` and `ui.layout`. Which layer's value wins is
//! the value resolver's (finisherd `src/customise/resolve.ts`); [`select_ui`] resolves the winning
//! values against the `ui.themes` and `ui.layouts` of the content packs offered there, each entry
//! named `<pack id>:<name>`, through [`resolve_ui_theme`] and [`resolve_ui_layout`].

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::themes::{InstalledTheme, ResolvedTheme, ThemeBase, resolve_ui_theme};
use super::zones::{InstalledLayout, ResolvedLayout, resolve_ui_layout};
use crate::Manifest;

/// What finisherd asks fin-node's `Registry.uiSelection`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiSelectionRequest {
    /// The winning value of `ui.theme` (`null` or absent: unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
    /// The winning value of `ui.layout` (`null` or absent: unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Value>,
    /// The client's palette, which the base theme follows.
    pub base: ThemeBase,
    /// Store folders (relative to the plugins directory) of the content packs offered here.
    #[serde(default)]
    pub packs: Vec<String>,
    /// The surfaces the client can show; a layout's other surfaces are skipped. Absent: all kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surfaces: Option<Vec<String>>,
}

/// fin-node's answer: each half names the contribution it selected, or why it fell back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiSelection {
    pub theme: ResolvedTheme,
    pub layout: ResolvedLayout,
}

/// Resolves `req`'s `ui.theme` and `ui.layout` values against the themes and layouts of `packs`
/// (the offered content packs' manifests); a pack not passed contributes nothing.
pub fn select_ui(req: &UiSelectionRequest, packs: &[&Manifest]) -> UiSelection {
    let mut themes: Vec<InstalledTheme<'_>> = Vec::new();
    let mut layouts: Vec<InstalledLayout<'_>> = Vec::new();
    for m in packs {
        let Some(ui) = m.contributes.ui.as_ref() else {
            continue;
        };
        for theme in ui.themes.iter().flatten() {
            let id = format!("{}:{}", m.id, theme.name);
            themes.push(InstalledTheme { id, theme });
        }
        for layout in ui.layouts.iter().flatten() {
            let id = format!("{}:{}", m.id, layout.name);
            layouts.push(InstalledLayout { id, layout });
        }
    }
    let surfaces: Option<BTreeSet<String>> =
        req.surfaces.as_ref().map(|s| s.iter().cloned().collect());
    UiSelection {
        theme: resolve_ui_theme(req.theme.as_ref(), &themes, req.base),
        layout: resolve_ui_layout(req.layout.as_ref(), &layouts, surfaces.as_ref()),
    }
}
