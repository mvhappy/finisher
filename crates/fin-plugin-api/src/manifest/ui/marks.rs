//! Mark shapes and the overlay mark budgets (first-class spec §5.3, §5.13, §6.4; plan 8K
//! Task 3). Overlays never run plugin code on the draw path: a mapping is data, the client
//! queries marks for the visible window and the server decimates each target's marks to its own
//! budget through `fin_core::analysis::marks(.., max)`. A clip overlay's 200 marks per visible
//! clip are counted apart from a timeline lane's 2,000 per visible window: neither budget
//! reduces the other.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The marks a clip overlay shows on one visible clip.
pub const CLIP_MARKS_MAX: u32 = 200;

/// The marks a timeline or preview overlay shows per lane in the visible window.
pub const LANE_MARKS_MAX: u32 = 2_000;

/// A mark's shape, for timeline and preview overlays and a tool's draft (fc §5.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum MarkShape {
    Marker,
    Range,
    Heat,
    Box,
    Path,
    Polyline,
    Polygon,
    /// A message key or a value typed as content, shown as plain text.
    Label,
    /// An asset or artifact reference.
    Thumb,
}

/// The mark shapes, in the spec's order.
pub const MARK_SHAPES: &[&str] = &[
    "marker", "range", "heat", "box", "path", "polyline", "polygon", "label", "thumb",
];

impl MarkShape {
    pub fn as_str(self) -> &'static str {
        match self {
            MarkShape::Marker => "marker",
            MarkShape::Range => "range",
            MarkShape::Heat => "heat",
            MarkShape::Box => "box",
            MarkShape::Path => "path",
            MarkShape::Polyline => "polyline",
            MarkShape::Polygon => "polygon",
            MarkShape::Label => "label",
            MarkShape::Thumb => "thumb",
        }
    }

    /// Whether the shape is drawn on the timeline (over time) or on the preview (over the
    /// picture): a marker, label or thumbnail on both, a range or heat strip over time only,
    /// boxes, paths, polylines and polygons over the picture only.
    pub fn drawn_on(self, on: super::spaces::On) -> bool {
        use super::spaces::On;
        match self {
            MarkShape::Marker | MarkShape::Label | MarkShape::Thumb => true,
            MarkShape::Range | MarkShape::Heat => on == On::Timeline,
            MarkShape::Box | MarkShape::Path | MarkShape::Polyline | MarkShape::Polygon => {
                on == On::Preview
            }
        }
    }
}

/// How a clip overlay draws its marks on the clip body (fc §5.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ClipAs {
    Strip,
    Heat,
    Ticks,
    Keys,
    Label,
}

/// The clip overlay styles, in the spec's order.
pub const CLIP_AS: &[&str] = &["strip", "heat", "ticks", "keys", "label"];

/// Which overlay a budget is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayTarget {
    /// A timeline lane or the preview, per visible window.
    Lane,
    /// One visible clip's body.
    Clip,
}

/// The marks the server sends for one `target`, each counted on its own.
pub fn mark_budget(target: OverlayTarget) -> u32 {
    match target {
        OverlayTarget::Lane => LANE_MARKS_MAX,
        OverlayTarget::Clip => CLIP_MARKS_MAX,
    }
}
