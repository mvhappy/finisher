//! One budget per frame (6D Decision 16; 6F Task 17 review B2): the steps a frame of a loaded
//! template takes, in one order on one [`Budget`], for the look's worker (`fin-workers`
//! `media/lotties.rs`) and the browser's Lottie worker (`fin-wasm::core::lottie_frame`) alike:
//!
//! 1. [`begin`]: the raster and the renderer's canvas, then Finisher's copy of the template's JSON;
//! 2. [`texts`]: when the texts' key is the loaded template's, what the loaded template and its
//!    applied document keep ([`Held`]); else the texts drawn (each checked and kept within the
//!    budget, `budget::draw_texts`), the instantiated template reserved and returned to load;
//! 3. [`slots`]: when the slot key is the applied document's, nothing; else the slot images read
//!    and decoded within what is left, and the document reserved and returned to apply (the one
//!    applied before stays until it is replaced, so it was reserved in step 2).
//!
//! Past the budget at any step the frame is `MEDIA_LIMIT {limit: lottieBytes, value, max}`. Pure;
//! drawing a text and reading an image are the caller's (`fin-captions`, its files).

use std::borrow::Cow;

use fin_core::CoreError;
use fin_core::eval::GraphicPlan;
use fin_core::layout::TextLayout;
use fin_media::Size;

use super::budget::{self, Budget};
use super::prepare::{Prepared, TextSlot};
use super::slots::{SlotValue, TextImage, slots_json};

/// What a loaded template holds across frames: the key of the texts it was loaded with, the key
/// of the slot document applied, and what the renderer keeps of each (`budget::kept_cost`,
/// `budget::kept_slots_cost`), reserved again in every frame drawn with them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    texts: Option<String>,
    applied: Option<String>,
    kept: u64,
    kept_slots: u64,
}

impl Held {
    /// The texts' key the loaded template has (`None`: none is loaded).
    pub fn texts(&self) -> Option<&str> {
        self.texts.as_deref()
    }

    /// The slot key of the document applied (`None`: none, or not known to be).
    pub fn applied(&self) -> Option<&str> {
        self.applied.as_deref()
    }

    /// The loaded template is gone (its load failed, or the renderer dropped it).
    pub fn forget(&mut self) {
        *self = Held::default();
    }

    /// The document of slot key `key` is applied now, keeping `kept` bytes.
    pub fn set_applied(&mut self, key: &str, kept: u64) {
        self.applied = Some(key.to_string());
        self.kept_slots = kept;
    }

    /// About to apply another document: until it is, none is known to be applied.
    pub fn unapply(&mut self) {
        self.applied = None;
    }
}

/// Step 1: a frame's budget of `limit` with the raster of `raster` and the canvas, then the
/// template's JSON (`json_len` bytes), reserved.
pub fn begin(limit: u64, raster: Size, json_len: usize) -> Result<Budget, CoreError> {
    let mut b = Budget::new(limit);
    b.reserve(budget::canvas_cost(raster), "raster")?;
    b.reserve(json_len as u64, "template")?;
    Ok(b)
}

/// Step 2: the texts. `key` names the texts, their drawing scale `k` and the pins. When the
/// loaded template has it, what it keeps is reserved and `None` returned (nothing to load);
/// else `held` is reset (the template loaded before and its document are freed first), the texts
/// of `list` laid out by `layout` and drawn by `draw` within `b`, the instantiated template
/// reserved, and returned to load: `held` records it as loaded (the caller calls
/// [`Held::forget`] if its load fails).
#[allow(clippy::too_many_arguments)]
pub fn texts<'a>(
    held: &mut Held,
    b: &mut Budget,
    key: &str,
    p: &'a Prepared,
    original: &'a [u8],
    list: &[(&TextSlot, &str)],
    k: f64,
    layout: impl FnMut(&TextSlot, &str) -> Result<Option<TextLayout>, CoreError>,
    draw: impl FnMut(&TextSlot, &str, &TextLayout) -> Result<Option<TextImage>, CoreError>,
) -> Result<Option<Cow<'a, [u8]>>, CoreError> {
    if held.texts.as_deref() == Some(key) {
        b.reserve(held.kept.saturating_add(held.kept_slots), "template")?;
        return Ok(None);
    }
    held.forget();
    let json_len = p.json.as_ref().map_or(original.len(), Vec::len);
    let images = budget::draw_texts(b, list, k, layout, draw)?;
    let sizes: Vec<Size> = images.iter().map(|(_, i)| i.image.size).collect();
    b.reserve(budget::instantiated_cost(json_len, &sizes), "template")?;
    let refs: Vec<(&str, &TextImage)> = images.iter().map(|(id, i)| (*id, i)).collect();
    // Borrowed when the template has no text slots: loading it copies nothing here.
    let body = p.instantiate(original, &refs)?;
    held.kept = budget::kept_cost(body.len(), &sizes);
    held.texts = Some(key.to_string());
    Ok(Some(body))
}

/// A slot document to apply: `doc` (`None`: back to the template's own values) and what the
/// renderer keeps of it once applied.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotDoc {
    pub doc: Option<String>,
    pub kept: u64,
}

/// Step 3: the slot document of `g` for slot key `key`: `None` when it is the one applied; else
/// the bound slots' values (`plan::plan_values`) and the image slots' files read by `read` (at
/// most the bytes `max` it is given) and decoded within `b`, the document reserved and built.
/// The caller applies it, then calls [`Held::set_applied`].
pub fn slots<E>(
    held: &Held,
    b: &mut Budget,
    key: &str,
    p: &Prepared,
    g: &GraphicPlan,
    read: impl FnMut(&str, u64) -> Result<Vec<u8>, E>,
    lift: impl Fn(CoreError) -> E,
) -> Result<Option<SlotDoc>, E> {
    if held.applied.as_deref() == Some(key) {
        return Ok(None);
    }
    let (mut values, assets) = super::plan::plan_values(p, g);
    let items: Vec<(&str, &str)> = assets
        .iter()
        .map(|(id, a)| (id.as_str(), a.as_str()))
        .collect();
    let decoded = budget::decode_images(b, &items, read, &lift)?;
    let sizes: Vec<Size> = decoded.iter().map(|(_, i)| i.size).collect();
    for (id, img) in decoded {
        values.insert(id.to_string(), SlotValue::Image(img));
    }
    b.reserve(budget::slot_doc_cost(&sizes), "slot document")
        .map_err(&lift)?;
    let doc = slots_json(&values, &p.slots).map_err(&lift)?;
    Ok(Some(SlotDoc {
        doc,
        kept: budget::kept_slots_cost(&sizes),
    }))
}
