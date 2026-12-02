//! `ui.panels` (first-class spec §5.8, §5.9; plan 8K Task 6): a sandboxed web document of the
//! package in a dock zone or behind an editor, typed here and checked at validation, still
//! unconsumed (`PLUGIN_CONTRIBUTION_UNSUPPORTED {kind: ui.panels}` until plan 8K Task 17 serves
//! it). A panel's placement is a dock zone, **never a layer over the preview** (fc §5.8): `zones`
//! are read as names so a non-zone is refused as `panelPlacement {zone}` rather than a bare
//! schema error. `uses` lists the bridge methods it calls, from [`BRIDGE_METHODS`] (fc §5.9's
//! table); [`RESERVED_BRIDGE_METHODS`] are reserved (fc §5.17). `commands` are the plugin's own
//! commands the panel may run through `command.run` (U7 reaches each, `validate::ui::parity`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::zones::{DensitySize, DockZone};

/// The bridge's methods a panel may list in `uses` (fc §5.9), in the table's order.
pub const BRIDGE_METHODS: &[&str] = &[
    "context.get",
    "context.subscribe",
    "command.run",
    "project.view",
    "project.snapshot",
    "media.thumb",
    "settings.get",
    "storage.get",
    "storage.set",
    "storage.remove",
    "backend.call",
    "ui.setTitle",
    "ui.setBadge",
    "ui.notify",
    "ui.close",
    "drag.offer",
    "drop.accept",
    "doc.get",
    "doc.subscribe",
    "doc.edit",
    "project.subscribe",
    "focus.release",
];

/// Bridge methods reserved and refused (fc §5.17): a write needs a gesture check.
pub const RESERVED_BRIDGE_METHODS: &[&str] = &["clipboard.writeText"];

/// The bridge methods that read or edit an editor's bound document (fc §5.14).
pub const DOC_METHODS: &[&str] = &["doc.get", "doc.subscribe", "doc.edit"];

/// One panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "UiPanel")]
pub struct Panel {
    /// A surface id, unique among the plugin's surfaces.
    pub id: String,
    /// A message key.
    pub title: String,
    /// The panel document: a relative path to an `.html` file of the package.
    pub entry: String,
    /// The dock zones it may occupy, at least one ([`DockZone`] names; anything else, a layer
    /// over the preview among them, is refused).
    #[schemars(with = "Vec<DockZone>")]
    pub zones: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size: Option<DensitySize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_size: Option<DensitySize>,
    /// The bridge methods it calls ([`BRIDGE_METHODS`]); the server refuses any other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<String>,
    /// The plugin's own commands it may run (`command.run`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
    /// Whether the instance outlives its hidden view (default `false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_alive: Option<bool>,
    /// Whether `ui.reveal` may ask clients to show it (fc §5.15; default `false`). Host feature
    /// `field:ui.surfaces[].revealable`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revealable: Option<bool>,
}

impl Panel {
    /// Whether `ui.reveal` may target it (`false` when `revealable` is absent).
    pub fn is_revealable(&self) -> bool {
        self.revealable.unwrap_or(false)
    }
}
