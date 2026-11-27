//! The browser's Lottie layers (6F Task 17, Decision 19): what dotlottie-web draws, computed
//! here by the code the look's worker runs, so the client never re-derives a rule.
//!
//! - **The frame** ([`frame`]): `round_half_even(time × fr)` clamped to the template's frames
//!   (6D Decision 16), `fin_media::graphic_time` (one definition with `fin-graphics::lottie` and
//!   `fin-probe`), over the count thorvg reports (dotlottie-web's `totalFrames`, as the native
//!   worker reads thorvg's own).
//! - **The template and its slots** ([`LottieTemplate`]): read from the dotLottie archive, then
//!   prepared, instantiated with its text slots and given its slot document by `fin-graphics`'
//!   pure `lottie-plan`, as `fin-workers`' `media/lotties.rs` does.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use fin_container::dotlottie;
use fin_core::eval::{GraphicPlan, PlanValue};
use fin_core::layout::{Measured, TextLayout, TextMeasurer, TextRequest};
use fin_core::{CoreError, Fonts, Rational};
use fin_graphics::lottie::frame::{self, Held};
use fin_graphics::lottie::{self, Prepared, SlotImage, TextImage, TextSlot, plan};
use fin_media::jobs::{SizeCover, TemplateChecked, template_size_class};
use fin_media::{Size, graphic_time};
use serde_json::json;

use crate::core::fonts::FetchedFonts;

/// The frame dotlottie-web draws at template time `time` of a template of rate `rate` and
/// `total` frames (thorvg's `op − ip`): frames count from the template's first, `0..`.
pub fn frame(time: Rational, rate: Rational, total: f32) -> u32 {
    let count = i64::from(plan::frame_count(total));
    graphic_time::frame_index(time, rate, 0, count) as u32
}

/// A template's `fr` as the exact rate the frame rule takes (`None` outside `0 < fr ≤ 1000`).
pub fn rate(fr: f64) -> Option<Rational> {
    graphic_time::template_rate(fr)
}

/// A Lottie template prepared for dotlottie-web, as the look's worker prepares one for thorvg
/// (`fin-workers` `media/lotties.rs` `loaded`): its declarations read, its text slots taken out
/// of thorvg's hands, its rate exact.
pub struct LottieTemplate {
    prepared: Prepared,
    /// The template's own JSON when `prepare` left it as it is (else empty).
    original: Vec<u8>,
    rate: Rational,
    intrinsic: Size,
    /// The frame budget's limit ([`plan::PLAN_LIMIT`]; tests lower it).
    limit: u64,
    /// What the template dotlottie-web holds was loaded with, and its applied document.
    held: Held,
}

/// What dotlottie-web does for one frame, as [`LottieTemplate::prepare_frame`] decided it within
/// the frame's one budget.
#[derive(Debug)]
pub struct FrameWork<'a> {
    /// The template to load first (its texts changed), else the loaded one stays.
    pub load: Option<Cow<'a, [u8]>>,
    /// Then the slot document: `Ok(None)` keeps the applied one, `Ok(Some(None))` clears back to
    /// the template's own values, `Ok(Some(Some(doc)))` applies `doc`; `Err`: the frame is
    /// refused (after `load`, which the look's worker also keeps).
    pub slots: Result<Option<Option<String>>, CoreError>,
    /// What the frame's budget held at its end (the look's per-frame sum; diagnostics and tests).
    pub used: u64,
}

impl LottieTemplate {
    /// The template of the dotLottie file `bytes` (the asset's file, through `media.url`): its
    /// first animation read by the probe's and the look's reader (`fin_container::dotlottie`,
    /// the same members and limits), then [`LottieTemplate::from_json`]. A file that is not one is
    /// `UNSUPPORTED_CONTAINER {reason}` (no path: the client has none); past [`plan::READ_LIMIT`],
    /// `MEDIA_LIMIT {limit: lottieBytes}` as the look's.
    pub fn open(bytes: &[u8]) -> Result<LottieTemplate, CoreError> {
        let size = bytes.len() as u64;
        plan::check_read(size)?;
        let (_, json) = dotlottie::first_animation_json(&mut std::io::Cursor::new(bytes), size)
            .map_err(|reason| {
                CoreError::new(
                    "UNSUPPORTED_CONTAINER",
                    format!("cannot read the file: {reason}"),
                )
                .with_details(json!({ "reason": reason }))
            })?;
        LottieTemplate::from_json(json)
    }

    /// The template of the animation JSON `json` (the dotLottie archive's first animation):
    /// `TEMPLATE_INVALID` when `prepare` refuses it, its `fr` is no frame rate or it has no size.
    pub fn from_json(json: Vec<u8>) -> Result<LottieTemplate, CoreError> {
        let prepared = lottie::prepare(&json)?;
        let rate = prepared
            .fr
            .and_then(graphic_time::template_rate)
            .ok_or_else(|| lottie::invalid_template("its fr is not a frame rate"))?;
        let intrinsic = plan::intrinsic(&prepared)?;
        let original = if prepared.json.is_none() {
            json
        } else {
            Vec::new()
        };
        Ok(LottieTemplate {
            prepared,
            original,
            rate,
            intrinsic,
            limit: plan::PLAN_LIMIT,
            held: Held::default(),
        })
    }

    /// The same template under a frame budget of `limit` bytes (tests; the look's is
    /// [`plan::PLAN_LIMIT`]).
    #[doc(hidden)]
    pub fn with_limit(mut self, limit: u64) -> LottieTemplate {
        self.limit = limit;
        self
    }

    fn json_len(&self) -> usize {
        self.prepared
            .json
            .as_ref()
            .map_or(self.original.len(), Vec::len)
    }

    /// The composition's size: the picture's display size.
    pub fn intrinsic(&self) -> Size {
        self.intrinsic
    }

    /// The raster size of the layer's effective `scale`: the ladder size, never a canvas's.
    pub fn raster_size(&self, scale: f64) -> Size {
        plan::raster_size(self.intrinsic, scale)
    }

    /// The frame of `g` in a template of `total` frames (thorvg's count, dotlottie-web's
    /// `totalFrames`).
    pub fn frame(&self, g: &GraphicPlan, total: f32) -> u32 {
        frame(g.time, self.rate, total)
    }

    /// The image slots `g` sets, `(slot, asset)`: the assets whose bytes [`Self::slot_document`]
    /// decodes.
    pub fn image_assets(&self, g: &GraphicPlan) -> Vec<(String, String)> {
        plan::plan_values(&self.prepared, g).1
    }

    /// What the template loaded for `g` at `raster` depends on: its texts, their drawing scale
    /// and the pins (the native worker's key, as JSON).
    pub fn texts_key(&self, g: &GraphicPlan, raster: Size, pins: &Fonts) -> String {
        let k = self.text_scale(raster);
        let list = plan::plan_texts(&self.prepared, g);
        json!({
            "texts": list.iter().map(|(s, text)| (&s.id, *text)).collect::<Vec<_>>(),
            "scale": k,
            "pins": pins,
        })
        .to_string()
    }

    /// What the slot document of `g` at `raster` depends on: the values of the slots the
    /// template binds and of its texts (`plan::keyed_slots`), the image slots' bytes (BLAKE3:
    /// the browser has no fingerprints), the size and the pins (the look's `slot_key`).
    pub fn slot_key(
        &self,
        g: &GraphicPlan,
        raster: Size,
        pins: &Fonts,
        images: &BTreeMap<String, Vec<u8>>,
    ) -> String {
        let slots = plan::keyed_slots(&self.prepared, g);
        let bytes: Vec<Option<String>> = slots
            .values()
            .map(|v| match v {
                PlanValue::Asset { asset } => images
                    .get(asset)
                    .map(|b| blake3::hash(b).to_hex().to_string()),
                _ => None,
            })
            .collect();
        json!({ "slots": slots, "images": bytes, "size": [raster.width, raster.height], "pins": pins }).to_string()
    }

    fn text_scale(&self, raster: Size) -> f64 {
        let raster_scale = f64::from(raster.width) / f64::from(self.intrinsic.width);
        plan::text_scale(raster_scale, fin_captions::MAX_SCALE)
    }

    /// One frame of `g` at `raster` within one budget, in the look's order
    /// (`fin_graphics::lottie::frame`): the raster and canvas, the template's JSON, its texts (drawn
    /// by `fin-captions` over `fonts` and written in when they changed: [`FrameWork::load`]; else
    /// what the loaded template and its document keep), then its slot document when the slot key
    /// changed, the image slots decoded from `images` (bytes by asset id). A family the template
    /// names that the project does not pin is `FONT_UNPINNED`; past the budget, `MEDIA_LIMIT
    /// {limit: lottieBytes}`; an image slot whose asset is not in `images`, `ORIGINALS_MISSING
    /// {asset, reason: missing}`. The caller loads and applies what it is told, and calls
    /// [`LottieTemplate::forget`] if a load fails.
    pub fn prepare_frame(
        &mut self,
        g: &GraphicPlan,
        raster: Size,
        pins: &Fonts,
        fonts: &FetchedFonts,
        images: &BTreeMap<String, Vec<u8>>,
    ) -> Result<FrameWork<'_>, CoreError> {
        lottie::check_fonts(&self.prepared.fonts, pins)?;
        let mut b = frame::begin(self.limit, raster, self.json_len())?;
        let k = self.text_scale(raster);
        let list = plan::plan_texts(&self.prepared, g);
        let key = self.texts_key(g, raster, pins);
        let m = fin_text::Measurer::new(Arc::new(fonts.clone()));
        let p = &self.prepared;
        let load = frame::texts(
            &mut self.held,
            &mut b,
            &key,
            p,
            &self.original,
            &list,
            k,
            |slot, text| text_layout(slot, text, p, pins, &m),
            |slot, text, layout| text_image(slot, text, layout, k, p, pins, &m, fonts),
        )?;
        let skey = self.slot_key(g, raster, pins, images);
        let read = |a: &str, max: u64| -> Result<Vec<u8>, CoreError> {
            let bytes = images.get(a).ok_or_else(|| missing(a))?;
            Ok(bytes[..bytes.len().min(max.saturating_add(1) as usize)].to_vec())
        };
        let slots = frame::slots(&self.held, &mut b, &skey, p, g, read, |e| e).map(|d| {
            d.map(|d| {
                // dotlottie-web's `setSlots` reports no refusal: applied once handed over.
                self.held.set_applied(&skey, d.kept);
                d.doc
            })
        });
        Ok(FrameWork {
            load,
            slots,
            used: b.used(),
        })
    }

    /// The template dotlottie-web holds is gone (its load failed, or the player was dropped):
    /// the next frame loads it again.
    pub fn forget(&mut self) {
        self.held.forget();
    }
}

/// `ORIGINALS_MISSING {asset, reason: missing}`, as the look's worker answers an image slot whose
/// file it cannot read: here, an asset the caller did not fetch.
fn missing(asset: &str) -> CoreError {
    CoreError::new(
        "ORIGINALS_MISSING",
        format!("the image slot's asset {asset} was not given"),
    )
    .with_details(json!({ "asset": asset, "reason": "missing" }))
}

// The text slots, as the look's worker draws them (`fin-workers` `media/lotties.rs`
// `text_req`, `text_layout`, `text_image`; fin-wasm cannot link fin-workers, so this is that
// call, tied to `fin-captions`' raster by `tests/lottie_frame.rs`
// `text_slot_image_from_fin_captions`).

/// A text slot's request (`None`: no words, nothing to draw).
fn text_req(
    slot: &TextSlot,
    text: &str,
    p: &Prepared,
    pins: &Fonts,
) -> Result<Option<(Vec<String>, TextRequest)>, CoreError> {
    let words = lottie::TextDoc::words(text);
    if words.is_empty() {
        return Ok(None);
    }
    let req = lottie::text_request(&slot.doc, words.clone(), &p.fonts, pins)?;
    Ok(Some((words, req)))
}

fn text_layout(
    slot: &TextSlot,
    text: &str,
    p: &Prepared,
    pins: &Fonts,
    m: &fin_text::Measurer,
) -> Result<Option<TextLayout>, CoreError> {
    let Some((_, req)) = text_req(slot, text, p, pins)? else {
        return Ok(None);
    };
    match m.measure(&req)? {
        Measured::Layout(l) => Ok(Some(l)),
        Measured::Unavailable { .. } => {
            // The faces' bytes are missing: shaping says which, as captions do.
            fin_captions::shaped_text(m.shape(&req)?)?;
            Err(CoreError::new(
                "INTERNAL",
                "a shaped text slot did not measure",
            ))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn text_image(
    slot: &TextSlot,
    text: &str,
    layout: &TextLayout,
    scale: f64,
    p: &Prepared,
    pins: &Fonts,
    m: &fin_text::Measurer,
    fonts: &FetchedFonts,
) -> Result<Option<TextImage>, CoreError> {
    let Some((words, req)) = text_req(slot, text, p, pins)? else {
        return Ok(None);
    };
    let shaped = fin_captions::shaped_text(m.shape(&req)?)?;
    let plan = lottie::caption_plan(&slot.doc, &words, layout.clone());
    let r = fin_captions::raster(&plan, &shaped, fonts, scale)?;
    if r.size.width == 0 || r.size.height == 0 {
        return Ok(None);
    }
    let o = lottie::layout_origin(&slot.doc, layout);
    Ok(Some(TextImage {
        image: SlotImage {
            size: Size::new(r.size.width, r.size.height),
            rgba8: r.rgba8,
        },
        at: [o[0] + r.origin[0], o[1] + r.origin[1]],
        scale,
    }))
}

/// Whether the template's listed verdicts (`media.templateVerdict`'s pass: the largest class with
/// a kept pass, `side`, and the smallest with a kept refusal) cover a raster of `raster`, as the
/// look's `lottie_sizes.rs` `size_gate` decides it (#238): a covered class draws; a refused one is
/// `TEMPLATE_INVALID {reason, side}`; neither is `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side,
/// retryable: true}` (the client asks the verdict again with that `side`, which starts its check).
pub fn size_gate(raster: Size, checked: &TemplateChecked) -> Result<(), CoreError> {
    let class = template_size_class(raster);
    match checked.covers(class) {
        SizeCover::Checked => Ok(()),
        SizeCover::Refused(r) => Err(CoreError::new(
            "TEMPLATE_INVALID",
            format!(
                "the template's check refused rasters of {} px a side",
                r.side
            ),
        )
        .with_details(json!({ "reason": r.reason, "side": r.side }))),
        SizeCover::Unchecked => Err(CoreError::new(
            "TEMPLATE_UNCHECKED",
            format!("the template is not yet checked at {class} px a side"),
        )
        .with_details(json!({ "reason": "sizeUnchecked", "side": class, "retryable": true }))),
    }
}
