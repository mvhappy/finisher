//! `ui.handles` (first-class spec §5.12; plan 8K Task 3): a handle edits a param or a slot path
//! that already exists. The client draws and drags it and commits one transaction per gesture
//! with ordinary ops as the person (`param.set`, `keyframe.*`, a path-level `slot.set`); arrow
//! keys nudge the focused handle, so every handle has a keyboard path. No plugin code runs during
//! a gesture (U8).
//!
//! `for` is `item:<kind>`, `effect:<kind>` (a kernel kind or a pack's qualified one) or
//! `slot:@<publisher>/<name>:<slot>`; `binds` maps each part of the shape ([`ShapeParts`]) to a
//! param of the target (as an inspector entry names one) or, written with its leading `@`, a
//! slot path `@<publisher>/<name>:<slot><pointer>`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::expr::Expr;
use super::spaces::On;

/// A handle's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HandleShape {
    Point,
    Box,
    Path,
    Angle,
    Range,
}

/// The handle shapes, in the spec's order.
pub const HANDLE_SHAPES: &[&str] = &["point", "box", "path", "angle", "range"];

/// The part sets a shape's `binds` may have, each exactly.
pub type ShapeParts = &'static [&'static [&'static str]];

impl HandleShape {
    pub fn as_str(self) -> &'static str {
        match self {
            HandleShape::Point => "point",
            HandleShape::Box => "box",
            HandleShape::Path => "path",
            HandleShape::Angle => "angle",
            HandleShape::Range => "range",
        }
    }

    /// The parts `binds` names, exactly one of these sets: a point is `at` (one position) or
    /// `x` and `y`; a box `x y w h`; a path `points`; an angle `angle`; a range `start end`.
    pub fn parts(self) -> ShapeParts {
        match self {
            HandleShape::Point => &[&["at"], &["x", "y"]],
            HandleShape::Box => &[&["h", "w", "x", "y"]],
            HandleShape::Path => &[&["points"]],
            HandleShape::Angle => &[&["angle"]],
            HandleShape::Range => &[&["end", "start"]],
        }
    }

    /// Where the shape is drawn: a range over time, a box, path or angle over the picture, a
    /// point on both.
    pub fn drawn_on(self, on: On) -> bool {
        match self {
            HandleShape::Point => true,
            HandleShape::Range => on == On::Timeline,
            HandleShape::Box | HandleShape::Path | HandleShape::Angle => on == On::Preview,
        }
    }
}

/// A handle on the preview or the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
// `Handle` is the protocol's file-handle scheme in the shared schema.
#[schemars(rename = "UiHandle")]
pub struct Handle {
    pub id: String,
    pub on: On,
    #[serde(rename = "for")]
    pub target: String,
    pub shape: HandleShape,
    /// A coordinate space by name (`spaces::SPACES`); an unknown one is `UI_SPACE_UNKNOWN`.
    pub space: String,
    pub binds: BTreeMap<String, String>,
    /// A message key (§5.16's lint).
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
}
