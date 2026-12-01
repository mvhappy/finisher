//! Overlay mappings (first-class spec §5.3, §5.13; plan 8K Task 3): `ui.overlays.timeline`,
//! `ui.overlays.preview` and `ui.overlays.clip`. A mapping is data, never plugin code on the draw
//! path: marks of an analysis artifact (`{artifact: "transcript", marks: "words", as:
//! "range"}`) or a slot's data (`{slot: "@acme/look:cuts/marks"}`, the pointer selecting the
//! marks), drawn by the client in the declared space, decimated by the server to the target's
//! budget ([`super::marks::mark_budget`]).
//!
//! A clip overlay is drawn on the body of each clip `for` names (`item:<kind>` or
//! `effect:<kind>`), always in `itemTime`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::expr::Expr;
use super::marks::{ClipAs, MarkShape};

/// A timeline or preview overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Overlay {
    pub id: String,
    /// An artifact kind (a built-in name or `@<publisher>/<name>:<kind>`); with `marks`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
    /// A slot path `@<publisher>/<name>:<slot><pointer>`, instead of `artifact`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// The artifact's mark set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marks: Option<String>,
    #[serde(rename = "as")]
    pub shape: MarkShape,
    /// A coordinate space by name (`spaces::SPACES`); an unknown one is `UI_SPACE_UNKNOWN`.
    pub space: String,
    /// A message key naming the lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
}

/// A clip overlay: a strip, heat map, ticks, keyframe marks or a label on the clip body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClipOverlay {
    pub id: String,
    /// `item:<kind>` or `effect:<kind>`.
    #[serde(rename = "for")]
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marks: Option<String>,
    #[serde(rename = "as")]
    pub style: ClipAs,
    /// Always `itemTime`.
    pub space: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
}
