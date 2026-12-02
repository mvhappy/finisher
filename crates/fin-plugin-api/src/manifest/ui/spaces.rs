//! Coordinate spaces, gestures and gesture options (first-class spec §5.12; plan 8K Task 3):
//! closed tables owned here. Every handle, tool and overlay mapping names a space; a new space
//! is a new feature id (fc §5.12). A manifest's `space` is read as a string so that a name
//! outside the table is `UI_SPACE_UNKNOWN {space}` at validation rather than a schema error;
//! gestures and options are closed enums, so an unknown one (a key or button name included) is
//! a schema error.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a handle, tool or overlay is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum On {
    Preview,
    Timeline,
}

/// A coordinate space (fc §5.12's table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Space {
    /// 0–1 of the output frame, before the viewer's zoom.
    Canvas,
    /// 0–1 of the item's box before its transform.
    Item,
    /// 0–1 of the source media's picture.
    Source,
    /// Timeline time (a rational).
    Time,
    /// Time within the item.
    ItemTime,
    /// A track index.
    Track,
}

/// The spaces, in the spec's order.
pub const SPACES: &[&str] = &["canvas", "item", "source", "time", "itemTime", "track"];

impl Space {
    pub const ALL: [Space; 6] = [
        Space::Canvas,
        Space::Item,
        Space::Source,
        Space::Time,
        Space::ItemTime,
        Space::Track,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Space::Canvas => "canvas",
            Space::Item => "item",
            Space::Source => "source",
            Space::Time => "time",
            Space::ItemTime => "itemTime",
            Space::Track => "track",
        }
    }

    /// The space named `s`, exactly.
    pub fn parse(s: &str) -> Option<Space> {
        Space::ALL.into_iter().find(|x| x.as_str() == s)
    }

    /// Where the space is drawn: the picture's spaces on the preview, time and tracks on the
    /// timeline.
    pub fn on(self) -> On {
        match self {
            Space::Canvas | Space::Item | Space::Source => On::Preview,
            Space::Time | Space::ItemTime | Space::Track => On::Timeline,
        }
    }
}

/// A tool's gesture: what the host turns the pointer into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Gesture {
    Point,
    Drag,
    Rect,
    Path,
    Range,
    Pick,
}

/// The gestures, in the spec's order.
pub const GESTURES: &[&str] = &["point", "drag", "rect", "path", "range", "pick"];

impl Gesture {
    pub const ALL: [Gesture; 6] = [
        Gesture::Point,
        Gesture::Drag,
        Gesture::Rect,
        Gesture::Path,
        Gesture::Range,
        Gesture::Pick,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Gesture::Point => "point",
            Gesture::Drag => "drag",
            Gesture::Rect => "rect",
            Gesture::Path => "path",
            Gesture::Range => "range",
            Gesture::Pick => "pick",
        }
    }

    /// The command argument the geometry binds to on release (fc §5.12: by name, `point`,
    /// `rect`, `path`, `range`, `pick`), or `None` where the gesture is not drawn on `on`. A
    /// drag is a path over the picture and a range over time; `rect` and `path` are the
    /// picture's, `range` the timeline's.
    pub fn geometry(self, on: On) -> Option<&'static str> {
        match (self, on) {
            (Gesture::Point, _) => Some("point"),
            (Gesture::Pick, _) => Some("pick"),
            (Gesture::Drag | Gesture::Path, On::Preview) => Some("path"),
            (Gesture::Rect, On::Preview) => Some("rect"),
            (Gesture::Drag | Gesture::Range, On::Timeline) => Some("range"),
            (Gesture::Rect | Gesture::Path, On::Timeline) | (Gesture::Range, On::Preview) => None,
        }
    }
}

/// A gesture's modifiers, by meaning: the client maps each to its own keys and buttons, so no
/// key or button name is accepted (fc §5.12, U9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum GestureOption {
    /// Keep the geometry to an axis, a ratio or a step.
    Constrain,
    /// The tool's alternate behaviour.
    Alternate,
    /// A smaller step (also the arrow keys' fine nudge of a handle).
    Fine,
}

/// The gesture options, in the spec's order.
pub const GESTURE_OPTIONS: &[&str] = &["constrain", "alternate", "fine"];
