//! A frame's memory plan (6D Task 23 review, B1): everything a Lottie frame holds at once is
//! reserved against one [`Budget`] **before it is kept**, and what a step allocates on its way
//! is checked against what is left **before the step runs**, so the frame never holds more than
//! the limit however many slots a template has (each slot within its own limits, their sum
//! past the frame's). Past the limit: `MEDIA_LIMIT {limit: lottieBytes, value, max}`, `value`
//! the bytes the frame would have held.
//!
//! What is counted (`px` = width × height):
//!
//! - the raster and thorvg's canvas: [`canvas_cost`], `8 B × px`;
//! - the template's JSON: Finisher's copy and thorvg's;
//! - each injected image (an image slot's picture, a text slot's raster): [`image_cost`], its
//!   pixels, the PNG of them ([`png_bound`]), the PNG's base64, and thorvg's decoded copy;
//! - the instantiated template (the JSON with its text images): Finisher's and thorvg's copy;
//! - an image slot's file while it is read and decoded, and the slot document of the frame's
//!   image slots ([`slot_doc_cost`]: the document and the C string the shim takes);
//! - while `fin-captions` draws a text, its working set ([`text_peak`]: 24 B per pixel of the
//!   layout's box grown by an em and the stroke on each side, at the raster's scale; never more
//!   than `fin-captions`' own bound), checked, not kept;
//! - while an image slot decodes, the decoder's working set: it decodes with
//!   [`ImageLimits::max_bytes`] set to what is left, so it refuses before allocating.
//!
//! **What stays.** A loaded template keeps thorvg's copy of its JSON and its decoded text
//! images ([`kept_cost`]), and an applied slot document keeps thorvg's decoded images and its
//! copy of the document; the worker reserves both again in every later frame drawn with them.
//! A budget only grows: what a step frees is not given back within its frame.
//!
//! Not counted: thorvg's own model and scene (C++, grows with the template's shapes; bounded
//! by the template's size and the shim's limits), and small bookkeeping.

use fin_core::CoreError;
use fin_core::layout::TextLayout;
use fin_media::Size;
use serde_json::json;

use super::prepare::TextSlot;
use super::slots::{SlotImage, TextImage};
use super::text::TextDoc;
use crate::image::{ImageLimits, decode};

/// The working set of a `fin-captions` raster per pixel: its masks (1 B), accumulation (16 B)
/// and output or one coverage plane (4 B), rounded up.
const TEXT_BYTES_PER_PX: u64 = 24;
/// `fin-captions`' own bound on a raster's working set (`20 × MAX_RASTER_PIXELS +
/// MAX_MASK_PIXELS`).
const TEXT_PEAK_MAX: u64 =
    20 * fin_captions_bounds::MAX_RASTER_PIXELS + fin_captions_bounds::MAX_MASK_PIXELS;

/// `fin-captions`' limits, restated (fin-graphics does not link the caption raster): a test
/// checks them against the crate's own.
pub mod fin_captions_bounds {
    pub const MAX_RASTER_PIXELS: u64 = 8 * 1024 * 1024;
    pub const MAX_MASK_PIXELS: u64 = 4 * MAX_RASTER_PIXELS;
}

/// The bytes one frame may hold, and what it holds so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    limit: u64,
    used: u64,
}

fn over(value: u64, max: u64, what: &str) -> CoreError {
    CoreError::new(
        "MEDIA_LIMIT",
        format!("a Lottie frame would hold {value} bytes ({what}), more than {max}"),
    )
    .with_details(json!({ "limit": "lottieBytes", "value": value, "max": max, "what": what }))
}

impl Budget {
    pub fn new(limit: u64) -> Budget {
        Budget { limit, used: 0 }
    }

    pub fn limit(&self) -> u64 {
        self.limit
    }

    pub fn used(&self) -> u64 {
        self.used
    }

    pub fn remaining(&self) -> u64 {
        self.limit.saturating_sub(self.used)
    }

    /// `bytes` more fit, without keeping them (a step's working set).
    pub fn check(&self, bytes: u64, what: &str) -> Result<(), CoreError> {
        let value = self.used.saturating_add(bytes);
        if value > self.limit {
            return Err(over(value, self.limit, what));
        }
        Ok(())
    }

    /// Keeps `bytes`, or refuses them and keeps nothing.
    pub fn reserve(&mut self, bytes: u64, what: &str) -> Result<(), CoreError> {
        self.check(bytes, what)?;
        self.used += bytes;
        Ok(())
    }
}

fn px(s: Size) -> u64 {
    u64::from(s.width) * u64::from(s.height)
}

/// The raster and thorvg's canvas.
pub fn canvas_cost(size: Size) -> u64 {
    px(size).saturating_mul(8)
}

/// The most bytes `png`'s encoder writes for an RGBA8 picture: the filtered rows (a filter
/// byte each) as stored deflate blocks (5 B each per 16 KiB at worst), the zlib and chunk
/// framing and the headers.
pub fn png_bound(size: Size) -> u64 {
    let raw = u64::from(size.height).saturating_mul(1 + 4 * u64::from(size.width));
    raw.saturating_add(raw / 16_384 * 5 + 5)
        .saturating_add(raw / 8_192 * 12)
        .saturating_add(1024)
}

/// The length of `n` bytes in padded base64.
pub fn base64_len(n: u64) -> u64 {
    n.div_ceil(3).saturating_mul(4)
}

/// What an injected image holds while its frame lives: its pixels, their PNG and its base64
/// (with the data URL's prefix), and thorvg's decoded copy.
pub fn image_cost(size: Size) -> u64 {
    let png = png_bound(size);
    px(size)
        .saturating_mul(8)
        .saturating_add(png)
        .saturating_add(base64_len(png) + 64)
}

/// The length of an image's PNG data URL at most, with its slot or asset fields around it.
fn url_cost(size: Size) -> u64 {
    base64_len(png_bound(size)).saturating_add(256)
}

/// What thorvg keeps of a loaded template of `json` bytes with `images` decoded in it: its copy
/// of the JSON and the images' pixels.
pub fn kept_cost(json: usize, images: &[Size]) -> u64 {
    images.iter().fold(json as u64, |n, s| {
        n.saturating_add(px(*s).saturating_mul(4))
    })
}

/// What the slot document of `images` costs while it is applied: the document and the shim's C
/// string of it.
pub fn slot_doc_cost(images: &[Size]) -> u64 {
    images
        .iter()
        .fold(0u64, |n, s| n.saturating_add(url_cost(*s)))
        .saturating_mul(2)
}

/// What thorvg keeps of an applied slot document of `images`: their pixels and its copy of the
/// document.
pub fn kept_slots_cost(images: &[Size]) -> u64 {
    images.iter().fold(0u64, |n, s| {
        n.saturating_add(px(*s).saturating_mul(4))
            .saturating_add(url_cost(*s))
    })
}

/// The working set of drawing a text whose layout is `layout` at `scale` raster px per unit.
pub fn text_peak(doc: &TextDoc, layout: &TextLayout, scale: f64) -> u64 {
    let grow = doc.size.max(0.0) + doc.stroke.map_or(0.0, |(_, w)| w.max(0.0));
    let side = |v: i32| {
        let s = ((f64::from(v.max(0)) / 64.0 + 2.0 * grow) * scale.max(0.0)).ceil();
        if s.is_finite() {
            s.min(1e9) as u64
        } else {
            u64::MAX
        }
    };
    side(layout.width)
        .saturating_mul(side(layout.height))
        .saturating_mul(TEXT_BYTES_PER_PX)
        .min(TEXT_PEAK_MAX)
}

/// Decodes an image slot's file within what `budget` has left, and keeps its
/// [`image_cost`]. A decode the budget cannot hold is refused by the decoder before it
/// allocates the picture, and reported as the frame's limit.
pub fn decode_image(budget: &mut Budget, bytes: &[u8]) -> Result<SlotImage, CoreError> {
    let limits = ImageLimits::default();
    let left = budget.remaining();
    let tight = left < limits.max_bytes;
    let limits = ImageLimits {
        max_bytes: limits.max_bytes.min(left),
        ..limits
    };
    let d = decode(bytes, &limits).map_err(|e| {
        if tight && e.code == "MEDIA_LIMIT" {
            let value = budget.used().saturating_add(left).saturating_add(1);
            over(value, budget.limit(), "image slot")
        } else {
            e
        }
    })?;
    let size = Size::new(d.width, d.height);
    budget.reserve(image_cost(size), "image slot")?;
    Ok(SlotImage {
        size,
        rgba8: d.rgba8_premultiplied,
    })
}

/// Reads and decodes each image slot (`items`: slot and image asset) within `budget`: `read`
/// answers the asset's file, at most `max` bytes (one more says it is longer), `max` being what
/// the budget has left (or the decoder's own limit); the file's bytes are kept, then the image
/// is decoded by [`decode_image`]. `lift` makes the frame's errors the caller's.
pub fn decode_images<'k, E>(
    budget: &mut Budget,
    items: &[(&'k str, &str)],
    mut read: impl FnMut(&str, u64) -> Result<Vec<u8>, E>,
    lift: impl Fn(CoreError) -> E,
) -> Result<Vec<(&'k str, SlotImage)>, E> {
    let mut out = Vec::with_capacity(items.len());
    for (id, asset) in items {
        let max = ImageLimits::default().max_bytes.min(budget.remaining());
        let bytes = read(asset, max)?;
        budget
            .reserve(bytes.len() as u64, "image slot file")
            .map_err(&lift)?;
        out.push((*id, decode_image(budget, &bytes).map_err(&lift)?));
    }
    Ok(out)
}

/// Draws each text slot's text (`texts`: slot and text) within `budget`: `layout` lays a text
/// out (`None`: nothing to draw), `draw` rasterises it (`fin-captions`) at `scale`. Each
/// draw's working set is checked first ([`text_peak`]) and each raster's [`image_cost`] kept
/// before the next is drawn; a raster the budget cannot keep is dropped and the frame refused.
pub fn draw_texts<'t>(
    budget: &mut Budget,
    texts: &[(&'t TextSlot, &str)],
    scale: f64,
    mut layout: impl FnMut(&TextSlot, &str) -> Result<Option<TextLayout>, CoreError>,
    mut draw: impl FnMut(&TextSlot, &str, &TextLayout) -> Result<Option<TextImage>, CoreError>,
) -> Result<Vec<(&'t str, TextImage)>, CoreError> {
    let mut out = Vec::with_capacity(texts.len());
    for (slot, text) in texts {
        let Some(l) = layout(slot, text)? else {
            continue;
        };
        budget.check(text_peak(&slot.doc, &l, scale), "text slot raster")?;
        let Some(img) = draw(slot, text, &l)? else {
            continue;
        };
        budget.reserve(image_cost(img.image.size), "text slot")?;
        out.push((slot.id.as_str(), img));
    }
    Ok(out)
}

/// What [`super::Prepared::instantiate`] makes of a template of `json` bytes with `images`
/// injected, at most: the JSON with each image's data URL (and its place), for Finisher's copy
/// and thorvg's.
pub fn instantiated_cost(json: usize, images: &[Size]) -> u64 {
    images
        .iter()
        .fold(json as u64, |n, s| n.saturating_add(url_cost(*s)))
        .saturating_mul(2)
}
