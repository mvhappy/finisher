//! The frozen v1 caption tables (arch D48, #316): what a stored name means, forever.
//!
//! **Never edit this module.** A record that names `preset:<name>`, a style whose `safeZone`
//! names a zone, a `style.add` without `from` and a reset of a style path (`style.set` without
//! a value, the stroke's and box's subfields included) all read these values, on render and on
//! replay, so a committed project means the same on every release (D5). A change of a built-in is a **catalogue** change
//! ([`super::presets`], what builders and `fin style ls` offer, free to change), and a record
//! reaches a changed built-in only by copying its values into the project (plan
//! `2026-11-23-arch-vocabularies.md` Task 4).
//!
//! The gate: `tests/captions_frozen.rs` `frozen_tables_hash` pins the BLAKE3 of these tables'
//! canonical JSON. A failing hash means this module was edited; revert it.
//!
//! The values are the catalogue's as of 2026-11-23, written out literally (sources of the zones:
//! [`super::presets`]). Animation presets are kinds, not tables: their meaning is code
//! (`eval/caption_animate.rs`), frozen the same way and pinned by a golden.
//!
//! **The boundary.** `frozen_v1` holds the named tables and default values a style draws from.
//! The set of enum values and the structural bounds an op accepts are the model's contract,
//! changed only by a schema step (D39). Fallbacks for invalid stored values are error handling,
//! pinned by their tests and `RENDER_VERSION`.

use std::sync::LazyLock;

use crate::captions::SafeZone;
use crate::layout::{Align, TextStyle};
use crate::model::{Anchor, CaptionAnimation, CaptionBox, CaptionPosition, CaptionStyle, Stroke};
use crate::time::Rational;

const ZONES: &[SafeZone] = &[
    SafeZone {
        name: "tiktok",
        width: 720,
        height: 1280,
        top: 160,
        bottom: 440,
        left: 80,
        right: 80,
        source: "TikTok Ads Manager In-Feed/TopView safe-zone template",
        checked: "2026-11-07",
    },
    SafeZone {
        name: "reels",
        width: 1080,
        height: 1920,
        top: 269,
        bottom: 672,
        left: 65,
        right: 65,
        source: "Meta Business Help Center, Reels ads safe zones (14% top, 35% bottom, 6% sides)",
        checked: "2026-11-07",
    },
    SafeZone {
        name: "shorts",
        width: 1080,
        height: 1920,
        top: 200,
        bottom: 400,
        left: 100,
        right: 100,
        source: "YouTube Shorts video-ad guidance (Google Ads), as cited by creator guides",
        checked: "2026-11-07",
    },
    SafeZone {
        name: "generic-9x16",
        width: 1080,
        height: 1920,
        top: 96,
        bottom: 96,
        left: 54,
        right: 54,
        source: "EBU R 95 graphics-safe area (5% each side), on a vertical frame",
        checked: "2026-11-07",
    },
    SafeZone {
        name: "generic-16x9",
        width: 1920,
        height: 1080,
        top: 54,
        bottom: 54,
        left: 96,
        right: 96,
        source: "EBU R 95 graphics-safe area (5% each side)",
        checked: "2026-11-07",
    },
];

fn text(family: &str, weight: u16, size: f64) -> TextStyle {
    TextStyle {
        family: family.into(),
        weight,
        italic: false,
        size,
        line_height: 1.2,
        letter_spacing: 0.0,
        align: Align::Center,
    }
}

fn ratio(num: i64, den: i64) -> Rational {
    Rational::new(num, den).unwrap_or_default()
}

fn stroke(width: f64) -> Option<Stroke> {
    Some(Stroke {
        color: "#000000".into(),
        width,
    })
}

const BOTTOM: CaptionPosition = CaptionPosition {
    anchor: Anchor::Bottom,
    offset: 0.0,
};

/// The v1 default style's values, in the form the `style` registry advertises them: its
/// defaults (`params::style`) read these, and [`default_style`] is built from them, so the two
/// cannot drift. What a default style stores as absent (stroke, box, highlight, maximum
/// duration) has no entry; `animation` is what an absent one means.
pub(crate) struct Defaults {
    pub family: &'static str,
    pub weight: u16,
    pub italic: bool,
    pub size: f64,
    pub line_height: f64,
    pub letter_spacing: f64,
    pub align: Align,
    pub color: &'static str,
    pub anchor: Anchor,
    pub offset: f64,
    pub safe_zone: &'static str,
    pub max_chars: u32,
    pub max_lines: u32,
    /// A time, as the registry writes it.
    pub gap: &'static str,
    pub animation: CaptionAnimation,
}

/// Inter Bold 64 px, centred, white, at the bottom of the generic 9:16 safe zone, two lines of
/// up to 32 characters, a new block after a pause of 1/2 s, no animation.
pub(crate) const DEFAULTS: Defaults = Defaults {
    family: "Inter",
    weight: 700,
    italic: false,
    size: 64.0,
    line_height: 1.2,
    letter_spacing: 0.0,
    align: Align::Center,
    color: "#ffffff",
    anchor: Anchor::Bottom,
    offset: 0.0,
    safe_zone: "generic-9x16",
    max_chars: 32,
    max_lines: 2,
    gap: "1/2",
    animation: CaptionAnimation::None,
};

/// The v1 default style ([`DEFAULTS`]): the base of a `style.add` without `from`, what a reset
/// returns to, and the registry's defaults (`params::style`).
pub fn default_style() -> CaptionStyle {
    let d = &DEFAULTS;
    CaptionStyle {
        id: String::new(),
        name: String::new(),
        text: TextStyle {
            family: d.family.into(),
            weight: d.weight,
            italic: d.italic,
            size: d.size,
            line_height: d.line_height,
            letter_spacing: d.letter_spacing,
            align: d.align,
        },
        color: d.color.into(),
        stroke: None,
        background: None,
        highlight: None,
        position: CaptionPosition {
            anchor: d.anchor,
            offset: d.offset,
        },
        safe_zone: d.safe_zone.into(),
        max_chars: d.max_chars,
        max_lines: d.max_lines,
        gap: d.gap.parse().unwrap_or_default(),
        max_duration: None,
        animation: None,
        safe_area: None,
        origin: None,
    }
}

/// The v1 stroke: what a reset of a `stroke.*` subfield returns that subfield to, and the base
/// of a stroke set on a style without one. Black, width 0 (equal to it is no stroke).
pub fn stroke_default() -> Stroke {
    Stroke {
        color: "#000000".into(),
        width: 0.0,
    }
}

/// The v1 padding of a style without a box, px: what the layout box, overflow validation and
/// render placement read (`eval::caption_paint`, `captions::check`). The v1 box's own padding.
pub const NO_BOX_PADDING: f64 = 0.0;

/// The v1 box: what a reset of a `background.*` subfield returns that subfield to, and the
/// base of a box set on a style without one. Transparent, no padding, square corners (equal
/// to it is no box).
pub fn box_default() -> CaptionBox {
    CaptionBox {
        color: "#00000000".into(),
        padding: NO_BOX_PADDING,
        radius: 0.0,
    }
}

/// The v1 animation of a style that stores none (`none` is stored as absent): what a render
/// plays and what a `style.set animation` records as the old value.
pub fn animation_default() -> CaptionAnimation {
    DEFAULTS.animation
}

static PRESETS: LazyLock<Vec<CaptionStyle>> = LazyLock::new(|| {
    vec![
        CaptionStyle {
            id: "preset:bold".into(),
            name: "Bold".into(),
            text: text("Inter", 700, 72.0),
            color: "#ffffff".into(),
            stroke: stroke(6.0),
            background: None,
            highlight: Some("#ffd400".into()),
            position: BOTTOM,
            safe_zone: "tiktok".into(),
            max_chars: 24,
            max_lines: 2,
            gap: ratio(1, 2),
            max_duration: Some(ratio(3, 1)),
            animation: None,
            safe_area: None,
            origin: None,
        },
        CaptionStyle {
            id: "preset:clean".into(),
            name: "Clean".into(),
            text: text("Inter", 400, 56.0),
            color: "#ffffff".into(),
            stroke: None,
            background: Some(CaptionBox {
                color: "#000000b3".into(),
                padding: 16.0,
                radius: 12.0,
            }),
            highlight: None,
            position: BOTTOM,
            safe_zone: "reels".into(),
            max_chars: 32,
            max_lines: 2,
            gap: ratio(1, 2),
            max_duration: None,
            animation: None,
            safe_area: None,
            origin: None,
        },
        CaptionStyle {
            id: "preset:punch".into(),
            name: "Punch".into(),
            text: text("Inter", 700, 96.0),
            color: "#ffffff".into(),
            stroke: stroke(8.0),
            background: None,
            highlight: None,
            position: CaptionPosition {
                anchor: Anchor::Middle,
                offset: 0.0,
            },
            safe_zone: "shorts".into(),
            max_chars: 12,
            max_lines: 1,
            gap: ratio(1, 4),
            max_duration: Some(ratio(3, 2)),
            animation: None,
            safe_area: None,
            origin: None,
        },
        CaptionStyle {
            id: "preset:subtitle".into(),
            name: "Subtitle".into(),
            text: text("Noto Sans", 400, 48.0),
            color: "#ffffff".into(),
            stroke: stroke(3.0),
            background: None,
            highlight: None,
            position: BOTTOM,
            safe_zone: "generic-16x9".into(),
            max_chars: 42,
            max_lines: 2,
            gap: ratio(1, 1),
            max_duration: Some(ratio(6, 1)),
            animation: None,
            safe_area: None,
            origin: None,
        },
    ]
});

/// The v1 presets, `preset:<name>`, in a fixed order.
pub fn presets() -> &'static [CaptionStyle] {
    &PRESETS
}

/// The v1 preset `id` (`preset:bold`): what a stored reference to it means.
pub fn preset(id: &str) -> Option<&'static CaptionStyle> {
    PRESETS.iter().find(|s| s.id == id)
}

/// The v1 safe zones, in a fixed order (the registry's `safeZone` values).
pub fn zones() -> &'static [SafeZone] {
    ZONES
}

/// The v1 zones' names, in [`zones`]' order: the registry's `safeZone` values (the one list
/// validation and rendering read).
pub(crate) const ZONE_NAMES: [&str; ZONES.len()] = {
    let mut names = [""; ZONES.len()];
    let mut i = 0;
    while i < ZONES.len() {
        names[i] = ZONES[i].name;
        i += 1;
    }
    names
};

/// The v1 zone `name`: what a style's `safeZone` means.
pub fn zone(name: &str) -> Option<&'static SafeZone> {
    ZONES.iter().find(|z| z.name == name)
}
