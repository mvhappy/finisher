//! A caption's paint (plan 6D Decision 19, sub-project 6 spec §4.3): its colours resolved from
//! the style and the block's overrides to sRGB 0…1 (plan 4C Decision 12), and the layout's
//! origin in frame pixels.
//!
//! **The layout box** is written down here once, and both the measurer's request
//! ([`captions::caption_request`](crate::captions::caption_request): the wrap width) and the
//! paint's origin use it. On a frame of the timeline's resolution, with `zone` the style's
//! safe zone (its copied area when it has one, [`area_box`], arch D48; else [`safe_box`] of the
//! frozen v1 zone its name means, [`frozen_v1::zone`]) and `p` the background's padding (0
//! without a background):
//!
//! - the box is `[zone.x + p, zone.y + p, max(zone.width − 2p, 0), max(zone.height − 2p, 0)]`;
//!   lines are wrapped at its width and aligned inside it, so the layout's left edge is the
//!   box's;
//! - the layout's top (`h` its height in px) is, by `position.anchor`: `top`: `box.y +
//!   offset·zone.height`; `bottom`: `box.y + box.height − h − offset·zone.height`; `middle`:
//!   `box.y + (box.height − h) / 2` (the offset moves a block towards the middle, where a
//!   middle block already is);
//! - an unknown zone wraps on unbounded lines and places the block in the whole frame (a
//!   centred block then sits at the left edge; only a hand-edited project reaches this).
//!
//! A caption without a layout has the origin of an empty one (`h` = 0); it is not drawn.
//! Arithmetic only (Global Constraints, Determinism).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::captions::{area_box, frozen_v1, safe_box};
use crate::eval::parse_colour;
use crate::model::{Anchor, CaptionStyle, Resolution};

/// What a caption is painted with: the text colour, the optional stroke, background box and
/// highlight (the spoken word's colour), and the layout's top-left in frame px.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptionPaint {
    /// sRGB `[r, g, b, a]` in 0…1.
    pub color: [f64; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "PaintStroke")]
    pub stroke: Option<PaintStroke>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "PaintBox")]
    pub background: Option<PaintBox>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "[f64; 4]")]
    pub highlight: Option<[f64; 4]>,
    /// The layout's top-left, px from the frame's top-left.
    pub origin: [f64; 2],
}

/// The glyphs' outline: its colour and width in px (drawn under the fill).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PaintStroke {
    pub color: [f64; 4],
    pub width: f64,
}

/// The box behind each line: its colour, its padding around the line's ink box and its corner
/// radius, in px.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PaintBox {
    pub color: [f64; 4],
    pub padding: f64,
    pub radius: f64,
}

/// A stored colour as sRGB 0…1; one that does not parse (the style ops refuse those) paints
/// nothing: error handling, not a frozen default (`frozen_v1`, the boundary).
fn colour(s: &str) -> [f64; 4] {
    parse_colour(s).unwrap_or([0.0; 4])
}

/// The box's padding; without a box, the frozen v1 one (arch D48).
fn padding(style: &CaptionStyle) -> f64 {
    style
        .background
        .as_ref()
        .map_or(frozen_v1::NO_BOX_PADDING, |b| b.padding)
}

/// The style's safe zone `[x, y, width, height]` on `resolution`: its copied area when it has
/// one (#316), else the zone its name means in the frozen v1 table (arch D48), never the
/// catalogue; `None` for an unknown name without an area.
fn zone(style: &CaptionStyle, resolution: Resolution) -> Option<[f64; 4]> {
    match &style.safe_area {
        Some(area) => Some(area_box(area, resolution)),
        None => frozen_v1::zone(&style.safe_zone).map(|z| safe_box(z, resolution)),
    }
}

/// The layout box (module docs) and the zone height the offset is a fraction of. The whole
/// frame for an unknown zone is no table value: validation refuses unknown names (the registry
/// lists the frozen zones), so only a hand-edited project reaches it.
fn layout_box(style: &CaptionStyle, resolution: Resolution) -> ([f64; 4], f64) {
    let [x, y, w, h] = zone(style, resolution).unwrap_or([
        0.0,
        0.0,
        f64::from(resolution.width),
        f64::from(resolution.height),
    ]);
    let p = padding(style);
    (
        [x + p, y + p, (w - 2.0 * p).max(0.0), (h - 2.0 * p).max(0.0)],
        h,
    )
}

/// The width lines of `style` wrap at on a frame of `resolution`, px: the layout box's
/// (module docs); `None` for an unknown zone (unbounded lines). The stroke is not counted (a
/// stroked glyph may reach past the box by the stroke's width).
pub fn layout_width(style: &CaptionStyle, resolution: Resolution) -> Option<f64> {
    zone(style, resolution).map(|_| layout_box(style, resolution).0[2])
}

/// The top-left of a layout `height` px tall of `style` on a frame of `resolution` (module
/// docs).
pub fn caption_origin(style: &CaptionStyle, resolution: Resolution, height: f64) -> [f64; 2] {
    let ([x, y, _, h], zone_height) = layout_box(style, resolution);
    let shift = style.position.offset * zone_height;
    let top = match style.position.anchor {
        Anchor::Top => y + shift,
        Anchor::Bottom => y + h - height - shift,
        Anchor::Middle => y + (h - height) / 2.0,
    };
    [x, top]
}

/// The paint of a caption with the effective style `style` (its overrides applied) and a
/// layout `height` px tall, on a frame of `resolution`. A stroke of width 0 or less is no
/// stroke (the meaning of the width, not a default: the frozen stroke's width is that 0).
pub fn caption_paint(style: &CaptionStyle, resolution: Resolution, height: f64) -> CaptionPaint {
    CaptionPaint {
        color: colour(&style.color),
        stroke: style
            .stroke
            .as_ref()
            .filter(|s| s.width > 0.0)
            .map(|s| PaintStroke {
                color: colour(&s.color),
                width: s.width,
            }),
        background: style.background.as_ref().map(|b| PaintBox {
            color: colour(&b.color),
            padding: b.padding,
            radius: b.radius,
        }),
        highlight: style.highlight.as_deref().map(colour),
        origin: caption_origin(style, resolution, height),
    }
}
