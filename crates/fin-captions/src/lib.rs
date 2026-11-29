//! The caption raster (sub-project 6D, plan Decision 18, spec §11.4): a caption block's
//! shaped glyphs drawn into one premultiplied RGBA8 bitmap, with its background boxes, stroke
//! and per-word fill colours. Pure: no I/O, no clocks; the transcendentals on the hashed path
//! are `libm::` (`scripts/check-eval-floats.mjs`), and `zeno` never takes `std`
//! (`scripts/check-media-features.mjs`), so a raster is byte-identical on every architecture
//! and on wasm32 (T0, plan Decision 25). It links `fin-core` and `fin-text` only.
//!
//! **Input.** The plan's [`CaptionPlan`] (words, active flags, layout, resolved paint) and the
//! [`ShapedText`] of the same request from `fin-text::Measurer::shape`, whose word boxes must
//! equal the plan's layout ([`check_plan`]: `PLAN_MISMATCH {reason: glyphs}` otherwise), and
//! the font bytes by SHA-256.
//!
//! **Space.** Layout lengths are frame px (the timeline's resolution); the bitmap is drawn at
//! `scale` output px per frame px. Its pixel `(0, 0)`'s top-left corner is at
//! [`CaptionRaster::origin`] in frame px, and its bounds are the union of everything it draws,
//! snapped out to whole output px. Glyphs are placed unrounded and unhinted.
//!
//! **Order** (one pass per layer, each a coverage plane composited once, so overlaps never
//! double): the background box of every line (the union of the rounded rectangles), then the
//! stroke of every glyph (the union of their outlines' strokes), then each word's fill in word
//! order. Coverage is zeno's 8-bit, accumulated in `f32` in that fixed order.
//!
//! **Colour emoji** (Task 21, `emoji`): a glyph the font carries as a `CBDT` PNG strike is drawn
//! as that image, scaled to the glyph's size, over its word's fill (the catalog's Noto Color
//! Emoji bitmap build). A `COLR` glyph (version 1 or 0, #203, `colr`) is painted into an image
//! placed and composited the same way. `sbix` strikes are not drawn (such a glyph keeps its
//! outline), and a strike that does not decode or a paint that fails draws nothing.
//!
//! **Animation** (Task 20, `animate`): each word's `offset` and `opacity` are drawn into the
//! block (its stroke and its line's box with it); a word whose `scale` is not 1 is drawn as
//! its own [`WordQuad`] at [`QUAD_OVERSAMPLE`] × the scale for the compositor to scale
//! ([`Scaled::Quads`]), or scaled into the block ([`Scaled::Inline`]). A quad is composited
//! over the finished block, so it keeps the order above only where it stays clear of the
//! other words: when any quad, at its word's scale and padded by one output px, would draw
//! its stroke over another word's fill box, its fill under a later word's, or a translucent
//! stroke over one of its own opacity, the block is drawn [`Scaled::Inline`] instead, bit for bit that raster (so a popped word's stroke
//! never covers its neighbour's fill).

#![forbid(unsafe_code)]

mod animate;
mod boxes;
mod cache;
mod colr;
mod compose;
mod emoji;
mod limits;
mod paint;
mod place;
mod raster;
mod stroke;

use fin_core::CoreError;
use fin_core::eval::CaptionPlan;

pub use animate::WordQuad;
pub use boxes::check_plan;
pub use cache::{CACHE_BYTES, RasterCache};
pub use fin_text::{FontBytes, Shaped, ShapedText};
pub use place::raster_scale;

/// The largest output scale a raster is drawn at (output px per frame px).
pub const MAX_SCALE: f64 = 16.0;
/// The largest side of a raster, and of any one glyph or box drawn into it, in output px.
pub const MAX_RASTER_SIDE: u32 = 16_384;
/// The largest raster, and any one mask in it, in pixels: 8 Mi px (7680 × 1092; a two-line
/// block on an 8K frame needs about 3 Mpx). Checked before anything is drawn; an accepted
/// raster peaks at `20 B × MAX_RASTER_PIXELS + MAX_MASK_PIXELS` = 192 MiB (`limits`).
pub const MAX_RASTER_PIXELS: u64 = 8 * 1024 * 1024;
/// The largest sum of the pixels of every mask a raster draws (overlapping glyphs count each
/// time): 32 Mi px, 1 B each.
pub const MAX_MASK_PIXELS: u64 = 4 * MAX_RASTER_PIXELS;

/// A raster's size in output px.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// A caption block's bitmap: `size` output px, premultiplied RGBA8 (row-major, tight), its
/// top-left at `origin` in frame px. A block that draws nothing is `0 × 0` at the paint's
/// origin.
#[derive(Debug, Clone, PartialEq)]
pub struct CaptionRaster {
    pub size: Size,
    /// Frame px of the bitmap's top-left corner.
    pub origin: [f64; 2],
    /// `size.width × size.height × 4` bytes, premultiplied (every colour byte ≤ its alpha).
    pub rgba8: Vec<u8>,
    /// The words drawn as their own quads ([`Scaled::Quads`]: those whose `scale ≠ 1`), in
    /// word order; the block leaves them out.
    pub quads: Vec<WordQuad>,
}

/// How a word whose `scale ≠ 1` is drawn (spec §11.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Scaled {
    /// As its own quad ([`WordQuad`]), rasterised at [`QUAD_OVERSAMPLE`] × the output scale,
    /// for the compositor to scale about its box's centre; while every quad stays clear of the
    /// other words' fills (and translucent strokes), else as [`Scaled::Inline`].
    #[default]
    Quads,
    /// Into the block, its outlines scaled about its box's centre.
    Inline,
}

/// A word quad's bitmap is drawn at this many times the block's output scale.
pub const QUAD_OVERSAMPLE: f64 = 2.0;

impl CaptionRaster {
    /// The bitmaps' bytes (the block's and its quads') plus their bookkeeping, for cache
    /// budgets.
    pub fn bytes(&self) -> usize {
        let quads: usize = self
            .quads
            .iter()
            .map(|q| q.rgba8.capacity() + std::mem::size_of::<WordQuad>())
            .sum();
        self.rgba8.capacity() + quads + std::mem::size_of::<CaptionRaster>()
    }
}

/// Draws `plan` from `shaped` (the glyphs of the plan's own request) at `scale` output px per
/// frame px, words whose scale is not 1 as quads ([`Scaled::Quads`]; the inline raster when a
/// quad would reach another word's fill).
///
/// Errors: `CAPTIONS_UNMEASURED {keys, reason}` for a plan without a layout, or whose font
/// files `fonts` lacks (`reason: fontMissing`, `keys` their SHA-256s): it is not drawn;
/// `PLAN_MISMATCH {reason: glyphs, word? | font?}` when the shaped word boxes are not the
/// plan's ([`check_plan`]) or a font file does not read as its face (the caller adds `at`);
/// `INVALID_RANGE` for a scale outside `(0, MAX_SCALE]`, a non-finite origin, or a block
/// placed past ±2¹⁹ output px; `MEDIA_LIMIT {limit: captionRaster, value}` (`value` the
/// pixels asked for) for a raster, glyph or box past [`MAX_RASTER_SIDE`] or
/// [`MAX_RASTER_PIXELS`], the block and its quads together past [`MAX_RASTER_PIXELS`], or
/// masks past [`MAX_MASK_PIXELS`], refused before anything is drawn.
pub fn raster(
    plan: &CaptionPlan,
    shaped: &ShapedText,
    fonts: &dyn FontBytes,
    scale: f64,
) -> Result<CaptionRaster, CoreError> {
    raster_with(plan, shaped, fonts, scale, Scaled::Quads)
}

/// [`raster`], with scaled words drawn as `scaled` says.
pub fn raster_with(
    plan: &CaptionPlan,
    shaped: &ShapedText,
    fonts: &dyn FontBytes,
    scale: f64,
    scaled: Scaled,
) -> Result<CaptionRaster, CoreError> {
    raster_within(plan, shaped, fonts, (scale, scaled), MAX_RASTER_PIXELS)
}

/// [`raster_with`] under a lower pixel limit: the block and its quads together past
/// `max_pixels` (at most [`MAX_RASTER_PIXELS`]), or masks past 4 × that many bytes, are
/// `MEDIA_LIMIT {limit: captionRaster, maxPixels}`, refused before anything is drawn. Below the
/// limit the raster is [`raster_with`]'s, bit for bit. For a heap that never shrinks (the
/// browser's wasm32 memory): an accepted raster peaks at `20 B × max_pixels + 4 × max_pixels`
/// plus the glyph scratch (`limits`).
pub fn raster_within(
    plan: &CaptionPlan,
    shaped: &ShapedText,
    fonts: &dyn FontBytes,
    (scale, scaled): (f64, Scaled),
    max_pixels: u64,
) -> Result<CaptionRaster, CoreError> {
    compose::draw(plan, shaped, fonts, (scale, scaled), max_pixels)
}

/// The glyphs of `fin-text::Measurer::shape`'s answer: `Unavailable` (font files the measurer
/// lacks) is `CAPTIONS_UNMEASURED {reason: fontMissing, keys}` with its SHA-256s, the caption
/// is not drawn (as one the plan left unmeasured).
pub fn shaped_text(shaped: Shaped) -> Result<ShapedText, CoreError> {
    match shaped {
        Shaped::Text(t) => Ok(t),
        Shaped::Unavailable { missing } => Err(raster::font_missing(missing)),
    }
}
