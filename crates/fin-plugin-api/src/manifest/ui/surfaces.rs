//! The members of `ui.surfaces` (status items, badges, toasts, panes), `ui.inspectors` and
//! `ui.railItems` (first-class spec §5.3, §5.4; plan 8K Task 2). Labels, titles and messages are
//! message keys in the plugin's catalogue; icons are names from the host's set. A status item or
//! pane may declare `state`, the schema of its state document (the argument schema subset, at
//! most [`super::state::MAX_STATE_BYTES`] a document), and `dependsOn`, the host-context paths
//! whose change reruns `ui.render`: never a live source (fc §5.13).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::expr::Expr;
use super::vocab::{CommandCall, Element, FieldInput, Text};
use super::zones::{DensitySize, DockZone};
use crate::schema_subset::SchemaSubset;

/// A status-bar entry: an icon, text and progress, and a command its click runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatusItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Text>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<super::vocab::Bind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<CommandCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
    #[serde(
        default,
        deserialize_with = "crate::schema_subset::present_schema",
        skip_serializing_if = "Option::is_none"
    )]
    pub state: Option<SchemaSubset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depends_on: Option<Vec<String>>,
}

/// What a badge marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BadgeTarget {
    Item,
    Asset,
    Track,
    Rail,
}

/// A mark on an item, asset, track or rail entry, shown while `when` holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Badge {
    pub id: String,
    pub on: BadgeTarget,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
}

/// A toast's level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ToastLevel {
    Info,
    Success,
    Warning,
    Error,
}

/// A transient notice, raised by the `ui.notify` host call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Toast {
    pub id: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ToastLevel>,
}

/// A state-driven side pane: a tree of the vocabulary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pane {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub tree: Vec<Element>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
    #[serde(
        default,
        deserialize_with = "crate::schema_subset::present_schema",
        skip_serializing_if = "Option::is_none"
    )]
    pub state: Option<SchemaSubset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depends_on: Option<Vec<String>>,
    /// Dock zones this pane supports (fc §5.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zones: Option<Vec<DockZone>>,
    /// Default dock zone for this pane (requires `zones` and must be in `zones`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_zone: Option<DockZone>,
    /// Minimum size in the host's density units (fc §5.16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size: Option<DensitySize>,
    /// Preferred size in the host's density units (fc §5.16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_size: Option<DensitySize>,
    /// Whether an agent or command may ask clients to show this pane via `ui.reveal` (fc §5.15).
    /// Absent defaults to `false`. Host feature `field:ui.surfaces[].revealable`.
    #[serde(
        default,
        deserialize_with = "super::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "bool")]
    pub revealable: Option<bool>,
}

impl Pane {
    /// Whether this pane may be targeted by `ui.reveal` (`false` when `revealable` is absent).
    pub fn is_revealable(&self) -> bool {
        self.revealable.unwrap_or(false)
    }
}

/// One entry of an inspector section: a param (kernel or the plugin's own effect's) or a slot
/// path, exactly one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InspectorEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    /// `@<publisher>/<name>:<slot><pointer>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// Only for the plugin's own params and slots; a kernel param keeps the host's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<FieldInput>,
}

/// A section of the inspector for a kind of selection: `item:<kind>`, `effect:<kind>` (a kernel
/// kind or a pack's qualified one) or `asset`. It groups, orders and labels params and slots;
/// the client writes them with ordinary ops as the person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Inspector {
    pub id: String,
    #[serde(rename = "for")]
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub entries: Vec<InspectorEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
}

/// The host browsers a rail item may open on the plugin's content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RailBrowser {
    Styles,
    Templates,
    Effects,
    Presets,
}

/// What a rail item opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RailTarget {
    /// One of the plugin's panes, by id.
    Pane(String),
    /// One of the plugin's panels, by id.
    Panel(String),
    /// A host-drawn browser of the plugin's content.
    Browser(RailBrowser),
}

/// A left-rail entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RailItem {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub opens: RailTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
}
