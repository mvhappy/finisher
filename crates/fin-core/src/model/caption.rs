//! Caption blocks and caption styles (plan 4C Task 18, Decision 28).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::layout::TextStyle;
use crate::model::item::ParamValue;
use crate::time::Rational;

/// A caption item's body: its words, its style (`preset:<name>` or a project style `st<n>`),
/// per-item style overrides by style path (`text.size`, `color`, ...), and the transcript it
/// came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptionBlock {
    pub words: Vec<Word>,
    pub style: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, ParamValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "CaptionSource")]
    pub source: Option<CaptionSource>,
}

/// One word; `start` and `end` are relative to the item's start (plan 4C Decision 13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub text: String,
    pub start: Rational,
    pub end: Rational,
}

/// The transcript artifact a caption came from, and its word range (`[first, end)`).
///
/// `artifact` is a plain `String` (pl §3.9: the serialised model does not change) holding an
/// [`crate::analysis::ArtifactRef`]'s text, `ar:<kind>:<hex16>` (`ar:transcript:` and 16
/// lower-case hex digits of the recipe's BLAKE3). It is not parsed on read: values written
/// before 8C (free strings) load unchanged; code that resolves it parses it with
/// `ArtifactRef::parse`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptionSource {
    pub artifact: String,
    pub word_range: [u32; 2],
}

/// A caption style: a built-in preset (`preset:<name>`, its frozen v1 values in
/// `fin_core::captions::frozen_v1`) or a project style (`st<n>`, made by `style.add`). Lengths
/// are px at the timeline resolution.
///
/// - `text` names the face (**family, weight, italic**: it resolves to a font pin, Decision
///   29) and how lines are set;
/// - `stroke`, `background` and `highlight` (the spoken word's colour) are optional;
/// - `position` places the block inside its safe zone: `safeArea` when the style has one (a
///   copied zone, arch D48, #316), else the v1 zone `safeZone` names (read from
///   `fin_core::captions::frozen_v1::zones`);
/// - `maxChars` (per line), `maxLines`, `gap` (a pause at least this long starts a new block;
///   0 never does) and `maxDuration` are the block-splitting rule (`captions::blocks`);
/// - `animation` (schema 7) is the words' animation preset; absent is `none`;
/// - `origin` (schema 10) is provenance only: the built-in (`preset:<name>`) or pack style
///   (`@publisher/pack:<name>`) the style was copied from. Eval, replay and validation never
///   read it, and an edit keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptionStyle {
    pub id: String,
    pub name: String,
    pub text: TextStyle,
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Stroke")]
    pub stroke: Option<Stroke>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "CaptionBox")]
    pub background: Option<CaptionBox>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub highlight: Option<String>,
    pub position: CaptionPosition,
    pub safe_zone: String,
    pub max_chars: u32,
    pub max_lines: u32,
    pub gap: Rational,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Rational")]
    pub max_duration: Option<Rational>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "CaptionAnimation")]
    pub animation: Option<CaptionAnimation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "SafeArea")]
    pub safe_area: Option<SafeArea>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub origin: Option<String>,
}

/// The largest reference size and inset of a [`SafeArea`], px.
pub const MAX_SAFE_AREA_PX: u32 = 16_384;
/// The longest [`SafeArea::zone`], bytes.
pub const MAX_SAFE_AREA_ZONE_BYTES: usize = 64;
/// The longest [`CaptionStyle::origin`], bytes: the longest pack reference
/// `@<publisher>/<pack>:<name>`, `@` + a publisher of at most 39 + `/` + a pack of at most 64 +
/// `:` + a content name of at most 64 (`fin_plugin_api`'s `PluginId` and `ContentRef` grammar,
/// which pins the sum in a test), so every pack style can be copied; `preset:<name>` is shorter.
/// Structural and replayed: widening it is a schema step.
pub const MAX_STYLE_ORIGIN_BYTES: usize = 1 + 39 + 1 + 64 + 1 + 64;

/// A safe zone copied into a style (schema 10, arch D48, #316): insets from each edge in px at
/// the reference size `width × height`, scaled to the timeline by axis as a named zone is
/// (`captions::area_box`). `zone` is the catalogue name it was copied from, provenance only.
///
/// Structural bounds ([`SafeArea::check`], shared by `style.add`, `style.setSafeArea` and a
/// pack's style file): `width`, `height` 1 to [`MAX_SAFE_AREA_PX`], each inset at most that,
/// `left + right < width`, `top + bottom < height`, `zone` at most
/// [`MAX_SAFE_AREA_ZONE_BYTES`] bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SafeArea {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub zone: Option<String>,
    pub width: u32,
    pub height: u32,
    pub top: u32,
    pub bottom: u32,
    pub left: u32,
    pub right: u32,
}

/// Why a [`SafeArea`] or an origin breaks its bounds: the path (`safeArea.left`, `origin`)
/// and a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundsError {
    pub path: &'static str,
    pub message: String,
}

impl SafeArea {
    /// The structural bounds (type docs); the first broken one.
    pub fn check(&self) -> Result<(), BoundsError> {
        let err = |path: &'static str, message: String| Err(BoundsError { path, message });
        let max = MAX_SAFE_AREA_PX;
        for (path, v, min) in [
            ("safeArea.width", self.width, 1),
            ("safeArea.height", self.height, 1),
            ("safeArea.top", self.top, 0),
            ("safeArea.bottom", self.bottom, 0),
            ("safeArea.left", self.left, 0),
            ("safeArea.right", self.right, 0),
        ] {
            if v < min || v > max {
                return err(path, format!("{path} is {v}, outside {min} to {max} px"));
            }
        }
        // Each at most 16,384: the sums cannot overflow.
        if self.left + self.right >= self.width {
            return err(
                "safeArea.left",
                format!(
                    "the left and right insets ({} + {} px) leave nothing of the width {} px",
                    self.left, self.right, self.width
                ),
            );
        }
        if self.top + self.bottom >= self.height {
            return err(
                "safeArea.top",
                format!(
                    "the top and bottom insets ({} + {} px) leave nothing of the height {} px",
                    self.top, self.bottom, self.height
                ),
            );
        }
        if let Some(zone) = &self.zone
            && zone.len() > MAX_SAFE_AREA_ZONE_BYTES
        {
            return err(
                "safeArea.zone",
                format!(
                    "safeArea.zone is {} bytes, more than {MAX_SAFE_AREA_ZONE_BYTES}",
                    zone.len()
                ),
            );
        }
        Ok(())
    }
}

/// A style's `origin`: 1 to [`MAX_STYLE_ORIGIN_BYTES`] bytes (structural).
pub fn check_style_origin(origin: &str) -> Result<(), BoundsError> {
    if origin.is_empty() || origin.len() > MAX_STYLE_ORIGIN_BYTES {
        return Err(BoundsError {
            path: "origin",
            message: format!(
                "origin is {} bytes, outside 1 to {MAX_STYLE_ORIGIN_BYTES}",
                origin.len()
            ),
        });
    }
    Ok(())
}

impl Default for CaptionStyle {
    /// The base of a `style.add` without `from` and what a reset returns to: the frozen v1
    /// default style ([`crate::captions::frozen_v1::default_style`], arch D48), never the
    /// catalogue's.
    fn default() -> Self {
        crate::captions::frozen_v1::default_style()
    }
}

/// How a caption's words animate (schema 7, plan 6D Decision 19): `none`, `pop` (the spoken
/// word bumps in scale), `karaoke` (spoken words take the highlight), `fade` (each word fades
/// in as it is spoken) or `slideUp` (the block rises in). A style stores `none` as absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CaptionAnimation {
    None,
    Pop,
    Karaoke,
    Fade,
    SlideUp,
}

impl Default for CaptionAnimation {
    /// The frozen v1 fallback ([`crate::captions::frozen_v1::animation_default`], arch D48).
    fn default() -> Self {
        crate::captions::frozen_v1::animation_default()
    }
}

/// An outline around the glyphs. A stroke equal to the default (width 0) is no stroke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Stroke {
    pub color: String,
    pub width: f64,
}

impl Default for Stroke {
    /// The frozen v1 stroke ([`crate::captions::frozen_v1::stroke_default`], arch D48).
    fn default() -> Self {
        crate::captions::frozen_v1::stroke_default()
    }
}

/// A box behind the block. One equal to the default (transparent, no padding) is no box.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptionBox {
    pub color: String,
    pub padding: f64,
    pub radius: f64,
}

impl Default for CaptionBox {
    /// The frozen v1 box ([`crate::captions::frozen_v1::box_default`], arch D48).
    fn default() -> Self {
        crate::captions::frozen_v1::box_default()
    }
}

/// Where the block sits in its safe zone: against the zone's top, middle or bottom, moved
/// towards the middle by `offset` (a fraction of the zone's height, 0 to 1).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptionPosition {
    pub anchor: Anchor,
    pub offset: f64,
}

/// The safe-zone edge a caption block is placed against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    Top,
    Middle,
    #[default]
    Bottom,
}
