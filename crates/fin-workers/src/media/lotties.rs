//! Graphic layers' Lottie frames for `media.look` (6D Decisions 15–16, Task 23). The layer's
//! `lottieTemplate` asset is the manifest's dotLottie file, opened by the no-follow opener
//! (checked against its recorded size and mtime) and read by `fin-probe`'s bounded reader
//! ([`fin_probe::lottie::read_animation`]: members bounded by their own limits and by their
//! compressed size); `fin_graphics::lottie::prepare` reads what it declares and takes its text
//! slots out of thorvg's hands; [`State`] keeps [`TEMPLATES_KEPT`] loaded templates.
//!
//! **Each frame:** every font family the template names must be pinned by the project
//! (`FONT_UNPINNED {families}`, the layer not drawn); text slots (the plan's text, else the
//! template's) are laid out by `fin-text` with the pinned faces and drawn by `fin-captions` at
//! twice the template's raster scale (its own limits are checked before it draws), and
//! written into the template (`Prepared::instantiate`; a new text is a new load); the other
//! slots become one thorvg slot document (colours, numbers, vec2s, and image slots decoded by
//! `fin-graphics::image` and handed over as PNGs Finisher encodes); the frame is
//! `round_half_even(time × fr)` clamped to the template's frames; the raster size is the
//! ladder size (`fin_media::raster::ladder_size`) of the composition's size at the layer's
//! effective scale (`fit` base box × transform scale × `out / timeline`), at most
//! [`MAX_RASTER_SIDE`] a side.
//!
//! **The allocation is planned before thorvg draws** ([`plan_bytes`]): the raster and thorvg's
//! canvas (`8 B × px`), each slot image three times (its pixels, the PNG, the base64), and the
//! template's JSON twice (Finisher's copy and thorvg's); past [`PLAN_LIMIT`] the layer is
//! `MEDIA_LIMIT {limit: lottieBytes}`. Frames are cached by (fingerprint, slot key, frame,
//! size) with an LRU bound of [`CACHE_BYTES`]; the slot document is rebuilt only when the slot
//! key (the plan's slot values, the image slots' fingerprints, the size, the pins) changes.
//!
//! thorvg's raster is native C++ and **T1 only** (Decision 25): both compositors get the same
//! bytes, so the GPU composite is compared with the reference over this raster. A template
//! that crashes thorvg takes this worker with it; `media.templateCheck` (Task 24) runs it in a
//! throwaway worker first.
//!
//! **Not yet reached:** the compositor's layer walk (`fin-compositor/src/source.rs`) still asks
//! the provider only for clip and image layers; graphic layers are drawn once it asks for them.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use fin_compositor::{LayerIssue, Picture, RgbaColour, RgbaPicture, base_box};
use fin_core::eval::{GraphicPlan, Layer, PlanValue};
use fin_core::layout::{Measured, TextMeasurer};
use fin_core::{AssetKind, CoreError, Rational};
use fin_graphics::image::{ImageLimits, decode};
use fin_graphics::lottie::{
    self, PlanSlot, Prepared, SlotImage, SlotValue, Template, TemplateInfo, TextImage, TextSlot,
};
use fin_media::Size;
use fin_media::jobs::ManifestAsset;
use serde_json::json;

use super::open_cache::{missing, open_original_in};
use super::pictures::Ctx;

/// The most frame bytes kept (least recently used out first; the newest always stays).
pub const CACHE_BYTES: usize = 256 << 20;
/// Loaded templates kept, by fingerprint.
pub const TEMPLATES_KEPT: usize = 4;
/// The largest raster side drawn.
pub const MAX_RASTER_SIDE: u32 = 8192;
/// The most one frame may plan to hold ([`plan_bytes`]).
pub const PLAN_LIMIT: u64 = 768 << 20;
/// The largest dotLottie file read (as the probe's whole-file limit).
const READ_LIMIT: u64 = 256 << 20;
/// A text slot is drawn at this many times the template's raster scale (spec §11.1).
const TEXT_OVERSAMPLE: f64 = 2.0;

struct Loaded {
    fingerprint: String,
    /// The template's own JSON when `prepare` left it as it is (else empty).
    original: Vec<u8>,
    prepared: Prepared,
    rate: Rational,
    /// The template with the texts of `texts`, and the slot key of the document applied.
    template: Option<(Template, TemplateInfo)>,
    texts: Option<String>,
    applied: Option<String>,
}

struct Frame {
    fingerprint: String,
    key: String,
    frame: u32,
    size: Size,
    rgba: Vec<u8>,
}

/// What this source keeps between frames and jobs: loaded templates and frames, each most
/// recently used first.
#[derive(Default)]
pub(crate) struct State {
    templates: Vec<Loaded>,
    frames: Vec<Frame>,
}

fn issue(e: CoreError) -> LayerIssue {
    LayerIssue {
        code: e.code.to_string(),
        details: e.details,
    }
}

fn limit(value: u64) -> LayerIssue {
    LayerIssue {
        code: "MEDIA_LIMIT".into(),
        details: json!({ "limit": "lottieBytes", "value": value, "max": PLAN_LIMIT }),
    }
}

fn hash(v: &serde_json::Value) -> String {
    blake3::hash(v.to_string().as_bytes()).to_hex().to_string()
}

/// What a frame holds at once, in bytes: the raster and thorvg's canvas, each slot image
/// three times (pixels, PNG, base64: a PNG is at most a little over its pixels), and the
/// template's JSON twice.
pub fn plan_bytes(raster: Size, images: &[Size], json: usize) -> u64 {
    let px = |s: &Size| u64::from(s.width) * u64::from(s.height);
    let images: u64 = images.iter().map(|s| px(s).saturating_mul(12)).sum();
    px(&raster)
        .saturating_mul(8)
        .saturating_add(images)
        .saturating_add((json as u64).saturating_mul(2))
}

/// The template's JSON, read from the asset's dotLottie file.
fn read(asset: &ManifestAsset, ctx: &Ctx<'_>) -> Result<Vec<u8>, LayerIssue> {
    let o = asset
        .original
        .as_ref()
        .ok_or_else(|| missing(&asset.asset, "missing", None))?;
    if o.size > READ_LIMIT {
        return Err(limit(o.size));
    }
    let mut f = open_original_in(o, ctx.confine)
        .map_err(|r| missing(&asset.asset, r.reason, Some(&r.message)))?;
    fin_probe::lottie::read_animation(&mut f, o.size, Path::new(&o.path)).map_err(issue)
}

/// The template `asset`, prepared (now the most recently used).
fn loaded<'s>(
    templates: &'s mut Vec<Loaded>,
    asset: &ManifestAsset,
    ctx: &Ctx<'_>,
) -> Result<&'s mut Loaded, LayerIssue> {
    if let Some(i) = templates
        .iter()
        .position(|t| t.fingerprint == asset.fingerprint)
    {
        let t = templates.remove(i);
        templates.insert(0, t);
        return Ok(&mut templates[0]);
    }
    let json = read(asset, ctx)?;
    let prepared = lottie::prepare(&json).map_err(issue)?;
    let rate = prepared
        .fr
        .and_then(fin_probe::lottie::rate)
        .ok_or_else(|| issue(lottie::invalid_template("its fr is not a frame rate")))?;
    let original = if prepared.json.is_none() {
        json
    } else {
        Vec::new()
    };
    templates.truncate(TEMPLATES_KEPT - 1);
    templates.insert(
        0,
        Loaded {
            fingerprint: asset.fingerprint.clone(),
            original,
            prepared,
            rate,
            template: None,
            texts: None,
            applied: None,
        },
    );
    Ok(&mut templates[0])
}

/// The scale a template of `intrinsic` size is drawn at in the output (as an SVG's).
fn effective_scale(intrinsic: Size, l: &Layer, ctx: &Ctx<'_>) -> f64 {
    let fit = base_box(intrinsic, ctx.frame, l.fit).width / f64::from(intrinsic.width.max(1));
    let [sx, sy] = l.transform.scale;
    let out = (f64::from(ctx.out.width) / f64::from(ctx.frame.width.max(1)))
        .max(f64::from(ctx.out.height) / f64::from(ctx.frame.height.max(1)));
    fit * sx.abs().max(sy.abs()) * out
}

/// An image slot's pixels: the image asset `id`, decoded.
fn image_slot(id: &str, ctx: &Ctx<'_>) -> Result<SlotImage, LayerIssue> {
    let a = ctx
        .manifest
        .asset(id)
        .filter(|a| a.kind == AssetKind::Image)
        .ok_or_else(|| missing(id, "notInManifest", None))?;
    let o = a
        .original
        .as_ref()
        .ok_or_else(|| missing(id, "missing", None))?;
    let limits = ImageLimits::default();
    let f =
        open_original_in(o, ctx.confine).map_err(|r| missing(id, r.reason, Some(&r.message)))?;
    let mut bytes = Vec::new();
    f.take(limits.max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| missing(id, "io", Some(&e.to_string())))?;
    let d = decode(&bytes, &limits).map_err(issue)?;
    Ok(SlotImage {
        size: Size::new(d.width, d.height),
        rgba8: d.rgba8_premultiplied,
    })
}

/// A text slot's text drawn by `fin-captions` at `scale` raster px per template unit (`None`:
/// it draws nothing).
fn text_image(
    slot: &TextSlot,
    text: &str,
    scale: f64,
    prepared: &Prepared,
    ctx: &Ctx<'_>,
) -> Result<Option<TextImage>, CoreError> {
    let words = lottie::TextDoc::words(text);
    if words.is_empty() {
        return Ok(None);
    }
    let req = lottie::text_request(&slot.doc, words.clone(), &prepared.fonts, ctx.pins)?;
    let m = ctx.fonts.measurer();
    let shaped = fin_captions::shaped_text(m.shape(&req)?)?;
    let Measured::Layout(layout) = m.measure(&req)? else {
        // `shape` answered glyphs, so the same request measures.
        return Err(CoreError::new(
            "INTERNAL",
            "a shaped text slot did not measure",
        ));
    };
    let plan = lottie::caption_plan(&slot.doc, &words, layout.clone());
    let r = fin_captions::raster(&plan, &shaped, ctx.fonts.bytes(), scale)?;
    if r.size.width == 0 || r.size.height == 0 {
        return Ok(None);
    }
    let o = lottie::layout_origin(&slot.doc, &layout);
    Ok(Some(TextImage {
        image: SlotImage {
            size: Size::new(r.size.width, r.size.height),
            rgba8: r.rgba8,
        },
        at: [o[0] + r.origin[0], o[1] + r.origin[1]],
        scale,
    }))
}

/// Each text slot's text: the plan's, else the template's own.
fn texts<'p>(p: &'p Prepared, g: &'p GraphicPlan) -> Vec<(&'p TextSlot, &'p str)> {
    p.texts
        .iter()
        .map(|s| match g.slots.get(&s.id) {
            Some(PlanValue::Text(t)) => (s, t.as_str()),
            _ => (s, s.doc.text.as_str()),
        })
        .collect()
}

/// The template with the layer's texts drawn at `scale`, loaded again when they changed.
fn with_texts(
    t: &mut Loaded,
    g: &GraphicPlan,
    scale: f64,
    ctx: &Ctx<'_>,
) -> Result<(), LayerIssue> {
    let k = (scale * TEXT_OVERSAMPLE).clamp(1.0 / 64.0, fin_captions::MAX_SCALE);
    let list = texts(&t.prepared, g);
    let key = hash(&json!({
        "texts": list.iter().map(|(s, text)| (&s.id, *text)).collect::<Vec<_>>(),
        "scale": k,
        "pins": ctx.pins,
    }));
    if t.template.is_some() && t.texts.as_deref() == Some(key.as_str()) {
        return Ok(());
    }
    let mut images = Vec::new();
    for (slot, text) in &list {
        if let Some(i) = text_image(slot, text, k, &t.prepared, ctx).map_err(issue)? {
            images.push((slot.id.as_str(), i));
        }
    }
    let refs: Vec<(&str, &TextImage)> = images.iter().map(|(id, i)| (*id, i)).collect();
    let body = t.prepared.instantiate(&t.original, &refs).map_err(issue)?;
    let planned = plan_bytes(Size::new(0, 0), &[], body.len());
    if planned > PLAN_LIMIT {
        return Err(limit(planned));
    }
    t.template = None;
    let template = Template::load(&body).map_err(issue)?;
    let info = template.info();
    t.template = Some((template, info));
    t.texts = Some(key);
    t.applied = None;
    Ok(())
}

/// The layer's other slots as one document (`None`: the template's own values), planned with
/// the raster before anything is set.
fn slot_document(
    t: &Loaded,
    g: &GraphicPlan,
    raster: Size,
    ctx: &Ctx<'_>,
) -> Result<Option<String>, LayerIssue> {
    let mut values = BTreeMap::new();
    for (id, v) in &g.slots {
        if !t.prepared.slots.contains(id) {
            continue;
        }
        // An image goes only to an image slot, and nothing else does: thorvg reads a slot's
        // value as its property's type.
        let image = t.prepared.image_slots.contains(id);
        match lottie::plan_slot(v) {
            PlanSlot::Value(v) if !image => {
                values.insert(id.clone(), v);
            }
            PlanSlot::Asset(a) if image => {
                values.insert(id.clone(), SlotValue::Image(image_slot(&a, ctx)?));
            }
            _ => {}
        }
    }
    let images: Vec<Size> = values
        .values()
        .filter_map(|v| match v {
            SlotValue::Image(i) => Some(i.size),
            _ => None,
        })
        .collect();
    let json = t.prepared.json.as_ref().map_or(t.original.len(), Vec::len);
    let planned = plan_bytes(raster, &images, json);
    if planned > PLAN_LIMIT {
        return Err(limit(planned));
    }
    lottie::slots_json(&values, &t.prepared.slots).map_err(issue)
}

/// The slot key: what the slot document depends on besides the template.
fn slot_key(g: &GraphicPlan, raster: Size, ctx: &Ctx<'_>) -> String {
    let images: Vec<Option<&str>> = g
        .slots
        .values()
        .map(|v| match v {
            PlanValue::Asset { asset } => ctx.manifest.asset(asset).map(|a| a.fingerprint.as_str()),
            _ => None,
        })
        .collect();
    hash(&json!({
        "slots": g.slots, "images": images, "size": [raster.width, raster.height], "pins": ctx.pins,
    }))
}

pub(super) fn picture<'a>(
    s: &'a mut State,
    ctx: &Ctx<'_>,
    l: &Layer,
) -> Result<Picture<'a>, LayerIssue> {
    let g = l
        .graphic
        .as_ref()
        .ok_or_else(|| missing(&l.item, "noSource", None))?;
    let asset = ctx
        .manifest
        .asset(&g.asset)
        .ok_or_else(|| missing(&g.asset, "notInManifest", None))?;
    let t = loaded(&mut s.templates, asset, ctx)?;
    lottie::check_fonts(&t.prepared.fonts, ctx.pins).map_err(issue)?;
    // The composition's size (thorvg refuses a load outside 0 < side <= 100,000 px).
    let side = |v: f64| (v.round().clamp(1.0, f64::from(u32::MAX)) as u32).max(1);
    let [w, h] = t
        .prepared
        .size
        .ok_or_else(|| issue(lottie::invalid_template("it has no size")))?;
    let intrinsic = Size::new(side(w), side(h));
    let size = fin_media::raster::ladder_size(
        intrinsic,
        effective_scale(intrinsic, l, ctx),
        MAX_RASTER_SIDE,
    );
    let raster_scale = f64::from(size.width) / f64::from(intrinsic.width);
    with_texts(t, g, raster_scale, ctx)?;
    let info = t.template.as_ref().expect("loaded above").1;
    let frame = lottie::frame_index(g.time, t.rate, 0, i64::from(info.count())) as u32;
    let key = slot_key(g, size, ctx);
    let fingerprint = t.fingerprint.clone();
    let cached = s.frames.iter().position(|f| {
        f.fingerprint == fingerprint && f.key == key && f.frame == frame && f.size == size
    });
    let entry = match cached {
        Some(i) => s.frames.remove(i),
        None => {
            if t.applied.as_deref() != Some(key.as_str()) {
                let doc = slot_document(t, g, size, ctx)?;
                let (template, _) = t.template.as_mut().expect("loaded above");
                match doc {
                    Some(doc) => template.set_slots(&doc).map_err(issue)?,
                    None => template.clear_slots().map_err(issue)?,
                }
                t.applied = Some(key.clone());
            }
            let (template, _) = t.template.as_mut().expect("loaded above");
            let rgba = template.render(frame, size).map_err(issue)?;
            Frame {
                fingerprint,
                key,
                frame,
                size,
                rgba,
            }
        }
    };
    s.frames.insert(0, entry);
    let mut kept = 0;
    s.frames.retain(|f| {
        let first = kept == 0;
        kept += f.rgba.len();
        first || kept <= CACHE_BYTES
    });
    let f = &s.frames[0];
    Ok(Picture::Rgba(RgbaPicture {
        size: f.size,
        data: &f.rgba,
        colour: RgbaColour::Rec709Encoded,
        display: intrinsic,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plan_counts_canvas_images_and_json() {
        let raster = Size::new(1920, 1080);
        assert_eq!(plan_bytes(raster, &[], 0), 1920 * 1080 * 8);
        assert_eq!(
            plan_bytes(raster, &[Size::new(100, 10)], 1000),
            1920 * 1080 * 8 + 100 * 10 * 12 + 2000
        );
        // The largest raster fits the plan; a slot image of 81 Mpx does not.
        let side = Size::new(MAX_RASTER_SIDE, MAX_RASTER_SIDE);
        assert!(plan_bytes(side, &[], 0) <= PLAN_LIMIT);
        assert!(plan_bytes(raster, &[Size::new(9000, 9000)], 0) > PLAN_LIMIT);
        assert_eq!(plan_bytes(side, &[side; 4], usize::MAX), u64::MAX);
    }
}
