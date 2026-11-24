//! Graphic layers' Lottie frames for `media.look` (6D Decisions 15–16, Task 23). The layer's
//! `lottieTemplate` asset is the manifest's dotLottie file, opened by the no-follow opener
//! (checked against its recorded size and mtime), read whole and **loaded only with a passing
//! `media.templateCheck` of the same bytes** (landing review of b8cbee63, S1, as SVGs: the host
//! lists the passing checks of the manifest's template assets in `in/template-checks.json`,
//! `fin_media::jobs::TemplateChecks`; an asset whose fingerprint is not listed, or whose bytes'
//! BLAKE3 is not the listed one, is skipped `TEMPLATE_UNCHECKED {reason: noVerdict|otherBytes}`
//! and never reaches thorvg; nor is a raster above the size classes its kept verdicts cover,
//! `size_gate`, #238); then those bytes are read by `fin-probe`'s bounded
//! reader ([`fin_probe::lottie::read_animation`]: members bounded by their own limits and by their
//! compressed size); `fin_graphics::lottie::prepare` reads what it declares and takes its text
//! slots out of thorvg's hands; [`State`] keeps [`TEMPLATES_KEPT`] loaded templates by the checked
//! BLAKE3, so two files sharing a sampled fingerprint never share an entry.
//!
//! **Each frame:** every font family the template names must be pinned by the project
//! (`FONT_UNPINNED {families}`, the layer not drawn); text slots (the plan's text, else the
//! template's) are laid out by `fin-text` with the pinned faces and drawn by `fin-captions` at
//! twice the template's raster scale (its own limits are checked before it draws), and
//! written into the template (`Prepared::instantiate`; a new text is a new load); the other
//! slots some property or asset of the template binds (`Prepared::bound`; a declared slot
//! nothing binds draws nothing and is left out, as `media.templateCheck` leaves it) become one
//! thorvg slot document (colours, numbers, vec2s, and image slots decoded by
//! `fin-graphics::image` and handed over as PNGs Finisher encodes), set in one call, whose
//! refusal is the layer's `TEMPLATE_INVALID {reason: slots}`; the frame is
//! `round_half_even(time × fr)` clamped to the template's frames; the raster size is the
//! ladder size (`fin_media::raster::ladder_size`) of the composition's size at the layer's
//! effective scale (`fit` base box × transform scale × `out / timeline`), at most
//! [`MAX_RASTER_SIDE`] a side.
//!
//! **One budget per drawn frame** ([`fin_graphics::lottie::budget`], [`PLAN_LIMIT`]): the raster
//! and thorvg's canvas and the template's JSON are reserved before anything is drawn; each text
//! slot's working set is checked before `fin-captions` draws it and its raster's cost reserved
//! before it is kept; the instantiated template, Finisher's copy and thorvg's, before it is made
//! and loaded; each image slot's file is read and decoded within what is left (the decoder
//! refuses before allocating), then reserved, as is the slot document; and what a loaded
//! template and an applied document keep in thorvg is reserved again in every later frame drawn
//! with them. Past the budget the layer is `MEDIA_LIMIT {limit: lottieBytes, value, max}`. The
//! loops are `fin-graphics`' (`draw_texts`, `decode_images`), so its counted-allocator tests run
//! the same code. Frames are cached by (checked BLAKE3, slot key, frame,
//! size) with an LRU bound of [`CACHE_BYTES`]; the slot document is rebuilt only when the slot
//! key (the plan's values of the bound and text slots, the image slots' fingerprints, the size,
//! the pins) changes.
//!
//! thorvg's raster is native C++ and **T1 only** (Decision 25): both compositors get the same
//! bytes, so the GPU composite is compared with the reference over this raster. A template
//! that crashes thorvg takes this worker with it; `media.templateCheck` (Task 24) runs it in a
//! throwaway worker first.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::Path;

use fin_compositor::{LayerIssue, Picture, RgbaColour, RgbaPicture, base_box};
use fin_core::eval::{GraphicPlan, Layer, PlanValue};
use fin_core::layout::TextLayout;
use fin_core::layout::{Measured, TextMeasurer};
use fin_core::{AssetKind, CoreError, Rational};
use fin_graphics::lottie::budget::{self, Budget};
use fin_graphics::lottie::{
    self, PlanSlot, Prepared, SlotImage, SlotValue, Template, TemplateInfo, TextImage, TextSlot,
};
use fin_media::Size;
use fin_media::jobs::{
    ManifestAsset, RenderManifest, SizeCover, TemplateChecked, template_size_class,
};
use serde::Serialize;
use serde_json::json;

use super::open_cache::{missing, open_original_in};
use super::pictures::Ctx;

/// The most frame bytes kept (least recently used out first; the newest always stays).
pub const CACHE_BYTES: usize = 256 << 20;
/// Loaded templates kept, by the checked bytes' BLAKE3.
pub const TEMPLATES_KEPT: usize = 4;
/// The largest raster side drawn.
pub const MAX_RASTER_SIDE: u32 = 8192;
/// The most one frame may hold (its [`Budget`]).
pub const PLAN_LIMIT: u64 = 768 << 20;
/// The largest dotLottie file read (as the probe's whole-file limit).
const READ_LIMIT: u64 = 256 << 20;
/// A text slot is drawn at this many times the template's raster scale (spec §11.1).
const TEXT_OVERSAMPLE: f64 = 2.0;

struct Loaded {
    /// The checked bytes' BLAKE3 (`in/template-checks.json`): what this template was read from.
    blake3: String,
    /// The template's own JSON when `prepare` left it as it is (else empty).
    original: Vec<u8>,
    prepared: Prepared,
    rate: Rational,
    /// The template with the texts of `texts`, and the slot key of the document applied.
    template: Option<(Template, TemplateInfo)>,
    texts: Option<String>,
    applied: Option<String>,
    /// What thorvg keeps of the loaded template and of the applied document
    /// (`budget::kept_cost`, `budget::kept_slots_cost`), reserved in every frame drawn.
    kept: u64,
    kept_slots: u64,
}

impl Loaded {
    /// Finisher's copy of the template's JSON.
    fn json_len(&self) -> usize {
        self.prepared
            .json
            .as_ref()
            .map_or(self.original.len(), Vec::len)
    }
}

struct Frame {
    /// The checked bytes' BLAKE3 of the template drawn.
    blake3: String,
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

/// `TEMPLATE_UNCHECKED {reason, retryable}`: no passing `media.templateCheck` of these bytes.
/// `noVerdict` (none listed for the fingerprint) is retryable: the host starts a check for a look
/// that met one. `otherBytes` (the file is not the bytes a listed pass checked) is not: the host
/// lists that pass until the asset's fingerprint changes (re-added or reprobed; plan 6D
/// Decision 29), so a retry meets the same skip.
fn unchecked(asset: &ManifestAsset, reason: &str) -> LayerIssue {
    let retryable = reason == "noVerdict";
    LayerIssue {
        code: "TEMPLATE_UNCHECKED".into(),
        details: json!({ "reason": reason, "asset": asset.asset, "fingerprint": asset.fingerprint, "retryable": retryable }),
    }
}

/// #238: a raster above the classes `check`'s kept verdicts cover is not drawn, before thorvg
/// sees the template: past a kept refusal `TEMPLATE_INVALID {reason, side}`; else
/// `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side: <class>}`, retryable (the host checks that
/// class when the look ends).
fn size_gate(
    asset: &ManifestAsset,
    check: &TemplateChecked,
    raster: Size,
) -> Result<(), LayerIssue> {
    let class = template_size_class(raster);
    let (a, fp) = (&asset.asset, &asset.fingerprint);
    let (code, details) = match check.covers(class) {
        SizeCover::Checked => return Ok(()),
        SizeCover::Refused(r) => (
            "TEMPLATE_INVALID",
            json!({ "reason": r.reason, "side": r.side, "asset": a, "fingerprint": fp }),
        ),
        SizeCover::Unchecked => (
            "TEMPLATE_UNCHECKED",
            json!({ "reason": "sizeUnchecked", "side": class, "asset": a, "fingerprint": fp, "retryable": true }),
        ),
    };
    Err(LayerIssue {
        code: code.into(),
        details,
    })
}

/// The template's JSON, read from the asset's dotLottie file, whose whole bytes must be the
/// checked ones (`check.blake3`): the file is read once into memory, hashed, and parsed from
/// that copy, so the bytes parsed are the bytes hashed.
fn read(
    asset: &ManifestAsset,
    check: &TemplateChecked,
    ctx: &Ctx<'_>,
) -> Result<Vec<u8>, LayerIssue> {
    let o = asset
        .original
        .as_ref()
        .ok_or_else(|| missing(&asset.asset, "missing", None))?;
    if o.size > READ_LIMIT {
        return Err(limit(o.size));
    }
    let f = open_original_in(o, ctx.confine)
        .map_err(|r| missing(&asset.asset, r.reason, Some(&r.message)))?;
    let mut bytes = Vec::new();
    f.take(READ_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| missing(&asset.asset, "io", Some(&e.to_string())))?;
    if blake3::hash(&bytes).to_hex().as_str() != check.blake3 {
        return Err(unchecked(asset, "otherBytes"));
    }
    let size = bytes.len() as u64;
    fin_probe::lottie::read_animation(&mut Cursor::new(bytes), size, Path::new(&o.path))
        .map_err(issue)
}

/// The template `asset`, prepared from the bytes its listed check passed (now the most recently
/// used).
fn loaded<'s>(
    templates: &'s mut Vec<Loaded>,
    asset: &ManifestAsset,
    ctx: &Ctx<'_>,
) -> Result<&'s mut Loaded, LayerIssue> {
    let check = ctx
        .template_checks
        .of(&asset.fingerprint)
        .ok_or_else(|| unchecked(asset, "noVerdict"))?;
    if let Some(i) = templates.iter().position(|t| t.blake3 == check.blake3) {
        let t = templates.remove(i);
        templates.insert(0, t);
        return Ok(&mut templates[0]);
    }
    let json = read(asset, check, ctx)?;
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
            blake3: check.blake3.clone(),
            original,
            prepared,
            rate,
            template: None,
            texts: None,
            applied: None,
            kept: 0,
            kept_slots: 0,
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

/// The image asset `id`'s file, at most `max` bytes (one more: it is longer).
fn image_file(id: &str, max: u64, ctx: &Ctx<'_>) -> Result<Vec<u8>, LayerIssue> {
    let a = ctx
        .manifest
        .asset(id)
        .filter(|a| a.kind == AssetKind::Image)
        .ok_or_else(|| missing(id, "notInManifest", None))?;
    let o = a
        .original
        .as_ref()
        .ok_or_else(|| missing(id, "missing", None))?;
    let f =
        open_original_in(o, ctx.confine).map_err(|r| missing(id, r.reason, Some(&r.message)))?;
    let mut bytes = Vec::new();
    f.take(max.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| missing(id, "io", Some(&e.to_string())))?;
    Ok(bytes)
}

/// A text slot's request (`None`: no words, nothing to draw).
fn text_req(
    slot: &TextSlot,
    text: &str,
    prepared: &Prepared,
    ctx: &Ctx<'_>,
) -> Result<Option<(Vec<String>, fin_core::layout::TextRequest)>, CoreError> {
    let words = lottie::TextDoc::words(text);
    if words.is_empty() {
        return Ok(None);
    }
    let req = lottie::text_request(
        &slot.doc,
        words.clone(),
        &prepared.fonts,
        &ctx.project.fonts,
    )?;
    Ok(Some((words, req)))
}

/// A text slot's layout by `fin-text` (`None`: nothing to draw).
fn text_layout(
    slot: &TextSlot,
    text: &str,
    prepared: &Prepared,
    ctx: &Ctx<'_>,
) -> Result<Option<TextLayout>, CoreError> {
    let Some((_, req)) = text_req(slot, text, prepared, ctx)? else {
        return Ok(None);
    };
    let m = ctx.fonts.measurer();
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

/// A text slot's text, laid out as `layout`, drawn by `fin-captions` at `scale` raster px per
/// template unit (`None`: it draws nothing).
fn text_image(
    slot: &TextSlot,
    text: &str,
    layout: &TextLayout,
    scale: f64,
    prepared: &Prepared,
    ctx: &Ctx<'_>,
) -> Result<Option<TextImage>, CoreError> {
    let Some((words, req)) = text_req(slot, text, prepared, ctx)? else {
        return Ok(None);
    };
    let shaped = fin_captions::shaped_text(ctx.fonts.measurer().shape(&req)?)?;
    let plan = lottie::caption_plan(&slot.doc, &words, layout.clone());
    let r = fin_captions::raster(&plan, &shaped, ctx.fonts.bytes(), scale)?;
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

/// The template with the layer's texts drawn at `scale` within `b`, loaded again when they
/// changed.
fn with_texts(
    t: &mut Loaded,
    g: &GraphicPlan,
    scale: f64,
    b: &mut Budget,
    ctx: &Ctx<'_>,
) -> Result<(), LayerIssue> {
    let k = (scale * TEXT_OVERSAMPLE).clamp(1.0 / 64.0, fin_captions::MAX_SCALE);
    let list = texts(&t.prepared, g);
    let key = hash(&json!({
        "texts": list.iter().map(|(s, text)| (&s.id, *text)).collect::<Vec<_>>(),
        "scale": k,
        "pins": &ctx.project.fonts,
    }));
    if t.template.is_some() && t.texts.as_deref() == Some(key.as_str()) {
        return b.reserve(t.kept + t.kept_slots, "template").map_err(issue);
    }
    // The template loaded before (and its applied document) is freed first.
    t.template = None;
    (t.kept, t.kept_slots, t.applied) = (0, 0, None);
    let p = &t.prepared;
    let images = budget::draw_texts(
        b,
        &list,
        k,
        |slot, text| text_layout(slot, text, p, ctx),
        |slot, text, layout| text_image(slot, text, layout, k, p, ctx),
    )
    .map_err(issue)?;
    let sizes: Vec<Size> = images.iter().map(|(_, i)| i.image.size).collect();
    b.reserve(budget::instantiated_cost(t.json_len(), &sizes), "template")
        .map_err(issue)?;
    let refs: Vec<(&str, &TextImage)> = images.iter().map(|(id, i)| (*id, i)).collect();
    let body = t.prepared.instantiate(&t.original, &refs).map_err(issue)?;
    drop(refs);
    drop(images);
    let template = Template::load(&body).map_err(issue)?;
    let info = template.info();
    t.kept = budget::kept_cost(body.len(), &sizes);
    t.template = Some((template, info));
    t.texts = Some(key);
    Ok(())
}

/// The layer's other slots as one document (`None`: the template's own values), within `b`,
/// and what thorvg keeps of it once applied. Only the slots the template binds are set
/// (`lottie::bound_values`): an unbound image slot is not even decoded.
fn slot_document(
    t: &Loaded,
    g: &GraphicPlan,
    b: &mut Budget,
    ctx: &Ctx<'_>,
) -> Result<(Option<String>, u64), LayerIssue> {
    let mut values = BTreeMap::new();
    let mut assets = Vec::new();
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
            PlanSlot::Asset(a) if image => assets.push((id.as_str(), a)),
            _ => {}
        }
    }
    let mut values = lottie::bound_values(values, &t.prepared.bound);
    assets.retain(|(id, _)| t.prepared.bound.contains(*id));
    let items: Vec<(&str, &str)> = assets.iter().map(|(id, a)| (*id, a.as_str())).collect();
    let decoded = budget::decode_images(b, &items, |a, max| image_file(a, max, ctx), issue)?;
    let sizes: Vec<Size> = decoded.iter().map(|(_, i)| i.size).collect();
    for (id, img) in decoded {
        values.insert(id.to_string(), SlotValue::Image(img));
    }
    b.reserve(budget::slot_doc_cost(&sizes), "slot document")
        .map_err(issue)?;
    let doc = lottie::slots_json(&values, &t.prepared.slots).map_err(issue)?;
    Ok((doc, budget::kept_slots_cost(&sizes)))
}

/// The plan's slot values a frame of `p` depends on: those of the slots it binds and of its
/// text slots. A declared slot nothing binds, animated or not, changes nothing drawn.
fn keyed_slots<'a>(p: &Prepared, g: &'a GraphicPlan) -> BTreeMap<&'a String, &'a PlanValue> {
    let drawn = |id: &String| p.bound.contains(id) || p.texts.iter().any(|t| &t.id == id);
    g.slots.iter().filter(|(id, _)| drawn(id)).collect()
}

/// The slot key: what the frame depends on besides the template and its time: the values of
/// [`keyed_slots`], the image slots' fingerprints (from `manifest`), the size and the `pins`.
fn slot_key(
    p: &Prepared,
    g: &GraphicPlan,
    raster: Size,
    manifest: &RenderManifest,
    pins: &impl Serialize,
) -> String {
    let slots = keyed_slots(p, g);
    let images: Vec<Option<&str>> = slots
        .values()
        .map(|v| match v {
            PlanValue::Asset { asset } => manifest.asset(asset).map(|a| a.fingerprint.as_str()),
            _ => None,
        })
        .collect();
    hash(&json!({
        "slots": slots, "images": images, "size": [raster.width, raster.height], "pins": pins,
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
    lottie::check_fonts(&t.prepared.fonts, &ctx.project.fonts).map_err(issue)?;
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
    if let Some(check) = ctx.template_checks.of(&asset.fingerprint) {
        size_gate(asset, check, size)?;
    }
    let raster_scale = f64::from(size.width) / f64::from(intrinsic.width);
    let mut b = Budget::new(PLAN_LIMIT);
    b.reserve(budget::canvas_cost(size), "raster")
        .and_then(|()| b.reserve(t.json_len() as u64, "template"))
        .map_err(issue)?;
    with_texts(t, g, raster_scale, &mut b, ctx)?;
    let info = t.template.as_ref().expect("loaded above").1;
    let frame = lottie::frame_index(g.time, t.rate, 0, i64::from(info.count())) as u32;
    let key = slot_key(&t.prepared, g, size, ctx.manifest, &ctx.project.fonts);
    let blake3 = t.blake3.clone();
    let cached = s
        .frames
        .iter()
        .position(|f| f.blake3 == blake3 && f.key == key && f.frame == frame && f.size == size);
    let entry = match cached {
        Some(i) => s.frames.remove(i),
        None => {
            if t.applied.as_deref() != Some(key.as_str()) {
                // The document applied stays until this one replaces it (reserved in
                // `with_texts`).
                let (doc, kept) = slot_document(t, g, &mut b, ctx)?;
                let (template, _) = t.template.as_mut().expect("loaded above");
                t.applied = None;
                match doc {
                    Some(doc) => template.set_slots(&doc).map_err(issue)?,
                    None => template.clear_slots().map_err(issue)?,
                }
                t.applied = Some(key.clone());
                t.kept_slots = kept;
            }
            let (template, _) = t.template.as_mut().expect("loaded above");
            let rgba = template.render(frame, size).map_err(issue)?;
            Frame {
                blake3,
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
#[path = "lotties_size_tests.rs"]
mod size_tests;
#[cfg(test)]
#[path = "lotties_tests.rs"]
mod tests;
