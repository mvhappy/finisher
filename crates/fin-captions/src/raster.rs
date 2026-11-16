//! The raster pass (plan 6D Decision 18): every glyph's outline through swash's scaler
//! (unhinted, at its shaped size × the output scale, at the glyph's own variation location,
//! [`location`]), placed
//! unrounded at `(origin + glyph) × scale` in absolute output px, and turned into zeno 8-bit
//! masks: the fill, and the stroke under it. With the background boxes (`boxes`), the masks'
//! union is the block's bitmap; each layer is one coverage plane composited once (`paint`).

use std::sync::Arc;

use fin_core::CoreError;
use fin_core::eval::CaptionPlan;
use fin_text::Glyph;
use serde_json::json;
use swash::FontRef;
use swash::scale::{ScaleContext, Scaler};
use zeno::{Fill, PathData, Scratch, Style, Transform};

use crate::paint::{Accum, Plane, length, premultiply, word_colour};
use crate::{
    CaptionRaster, FontBytes, MAX_RASTER_PIXELS, MAX_RASTER_SIDE, MAX_SCALE, ShapedText, Size,
    boxes, stroke,
};

/// An 8-bit coverage mask at an absolute output-px position.
pub(crate) struct Mask {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) data: Vec<u8>,
}

impl Mask {
    /// `path` (absolute output px, y down) rasterised in `style`.
    pub(crate) fn render(path: impl PathData, style: Style, scratch: &mut Scratch) -> Mask {
        let (data, p) = zeno::Mask::with_scratch(path, scratch)
            .style(style)
            .render();
        Mask {
            left: p.left,
            top: p.top,
            width: p.width,
            height: p.height,
            data,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub(crate) fn right(&self) -> i32 {
        self.left + self.width as i32
    }

    pub(crate) fn bottom(&self) -> i32 {
        self.top + self.height as i32
    }

    #[cfg(test)]
    pub(crate) fn test(left: i32, top: i32, width: u32, height: u32, data: Vec<u8>) -> Mask {
        Mask {
            left,
            top,
            width,
            height,
            data,
        }
    }
}

/// `MEDIA_LIMIT {limit: captionRaster}`.
pub(crate) fn too_large(what: &str, width: f64, height: f64) -> CoreError {
    CoreError::new(
        "MEDIA_LIMIT",
        format!("a caption's {what} is too large to draw ({width:.0} × {height:.0} px)"),
    )
    .with_details(json!({
        "limit": "captionRaster",
        "what": what,
        "width": width,
        "height": height,
        "maxSide": MAX_RASTER_SIDE,
        "maxPixels": MAX_RASTER_PIXELS,
    }))
    .with_fix("lower the caption's size, stroke, padding or the output scale")
}

/// Refuses a `width × height` px extent past [`MAX_RASTER_SIDE`] (non-finite included).
pub(crate) fn check_side(what: &str, width: f64, height: f64) -> Result<(), CoreError> {
    let side = f64::from(MAX_RASTER_SIDE);
    if width.is_finite() && height.is_finite() && width <= side && height <= side {
        Ok(())
    } else {
        Err(too_large(what, width, height))
    }
}

fn invalid(path: &str, message: &str) -> CoreError {
    CoreError::new("INVALID_RANGE", message.to_string()).with_details(json!({ "path": path }))
}

/// `CAPTIONS_UNMEASURED {reason: fontMissing, keys}`: the plan was measured with font files
/// this worker cannot provide now, so the caption cannot be drawn (as an unmeasured one).
fn font_missing(keys: Vec<String>) -> CoreError {
    CoreError::new(
        "CAPTIONS_UNMEASURED",
        "the caption's font files are not all available",
    )
    .with_details(json!({ "reason": "fontMissing", "keys": keys }))
    .with_fix("fetch the project's fonts (fin fonts fetch)")
}

/// `PLAN_MISMATCH {reason: glyphs, font}`: bytes with the planned SHA-256 that swash cannot
/// read as the planned face (the shaper could, so the two disagree on the font).
fn unreadable(sha: &str, face: u32) -> CoreError {
    CoreError::new(
        "PLAN_MISMATCH",
        "a caption's font file does not read as its face",
    )
    .with_details(json!({ "reason": "glyphs", "font": sha, "face": face }))
}

/// A font file the glyphs use: its SHA-256 and its bytes.
type FontFile = (String, Arc<[u8]>);

/// Each `(sha256, bytes)` the glyphs use, in first-use order.
fn font_bytes(shaped: &ShapedText, fonts: &dyn FontBytes) -> Result<Vec<FontFile>, CoreError> {
    let mut out: Vec<FontFile> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for g in shaped.words.iter().flat_map(|w| &w.glyphs) {
        if out.iter().any(|(s, _)| *s == g.font) || missing.contains(&g.font) {
            continue;
        }
        match fonts.get(&g.font) {
            Some(b) => out.push((g.font.clone(), b)),
            None => missing.push(g.font.clone()),
        }
    }
    if missing.is_empty() {
        Ok(out)
    } else {
        Err(font_missing(missing))
    }
}

/// The variation location glyph `g` is drawn at: the one the shaper measured it at, so a
/// variable face (one file serving Regular and Bold) draws the weight its box was measured
/// with. **Gap (Task 18 review):** `fin_text::Glyph` does not carry its weight yet, so this is
/// the face's default instance until it does (`bold_variable_face_t0` is ignored until then);
/// static faces, every face the 6D tests hash, are unaffected.
fn location(_g: &Glyph) -> Vec<(swash::Tag, f32)> {
    Vec::new()
}

/// The masks of one word: its fills and its strokes.
#[derive(Default)]
struct WordMasks {
    fill: Vec<Mask>,
    stroke: Vec<Mask>,
}

/// What every glyph is drawn with.
struct Pen {
    origin: [f64; 2],
    scale: f64,
    /// The stroke's full width in output px (twice the outline's reach), 0 for none.
    stroke: f32,
}

/// One glyph's masks, appended to `out`.
fn glyph(
    scaler: &mut Scaler<'_>,
    g: &Glyph,
    pen: &Pen,
    fill: bool,
    scratch: &mut Scratch,
    out: &mut WordMasks,
) -> Result<(), CoreError> {
    if !(g.x.is_finite() && g.y.is_finite()) {
        return Err(
            CoreError::new("PLAN_MISMATCH", "a shaped glyph has no position")
                .with_details(json!({ "reason": "glyphs" })),
        );
    }
    // Colour emoji (bitmap glyphs, no outline) arrive with Task 21.
    let Some(mut outline) = scaler.scale_outline(g.id) else {
        return Ok(());
    };
    if outline.points().is_empty() {
        return Ok(());
    }
    let x = (pen.origin[0] + f64::from(g.x)) * pen.scale;
    let y = (pen.origin[1] + f64::from(g.y)) * pen.scale;
    // Font units are y up: flip about the baseline, then move to the pen.
    outline.transform(&Transform::new(1.0, 0.0, 0.0, -1.0, x as f32, y as f32));
    let b = outline.bounds();
    let reach = f64::from(pen.stroke);
    check_side(
        "glyph",
        f64::from(b.width()) + reach,
        f64::from(b.height()) + reach,
    )?;
    if pen.stroke > 0.0 {
        let style = Style::Stroke(stroke::style(pen.stroke));
        out.stroke
            .push(Mask::render(outline.path(), style, scratch));
    }
    if fill {
        let style = Style::Fill(Fill::NonZero);
        out.fill.push(Mask::render(outline.path(), style, scratch));
    }
    Ok(())
}

/// The masks of every word, in word order (glyphs left to right).
fn glyph_masks(
    shaped: &ShapedText,
    plan: &CaptionPlan,
    fonts: &[FontFile],
    pen: &Pen,
    scratch: &mut Scratch,
) -> Result<Vec<WordMasks>, CoreError> {
    // One `FontRef` per (file, face), so swash's caches see one font each.
    let mut refs: Vec<((usize, u32), FontRef<'_>)> = Vec::new();
    let mut ctx = ScaleContext::new();
    let mut words = Vec::with_capacity(shaped.words.len());
    for (i, word) in shaped.words.iter().enumerate() {
        let colour = premultiply(word_colour(&plan.paint, &plan.words[i]));
        let fill = colour[3] > 0.0;
        let mut masks = WordMasks::default();
        if !fill && pen.stroke <= 0.0 {
            words.push(masks);
            continue;
        }
        // Runs of glyphs sharing a face, a size and a variation location share a scaler.
        let mut at = 0;
        while at < word.glyphs.len() {
            let first = &word.glyphs[at];
            let coords = location(first);
            let end = word.glyphs[at..]
                .iter()
                .position(|g| {
                    g.font != first.font
                        || g.face != first.face
                        || g.size != first.size
                        || location(g) != coords
                })
                .map_or(word.glyphs.len(), |n| at + n);
            let file = fonts
                .iter()
                .position(|(s, _)| *s == first.font)
                .unwrap_or(0);
            let key = (file, first.face);
            let font = match refs.iter().find(|(k, _)| *k == key) {
                Some((_, f)) => *f,
                None => {
                    let f = FontRef::from_index(&fonts[file].1, first.face as usize)
                        .ok_or_else(|| unreadable(&first.font, first.face))?;
                    refs.push((key, f));
                    f
                }
            };
            let ppem = (f64::from(first.size) * pen.scale) as f32;
            let mut scaler = ctx
                .builder(font)
                .size(ppem)
                .hint(false)
                .variations(coords.iter().map(|&(tag, v)| (tag, v)))
                .build();
            for g in &word.glyphs[at..end] {
                glyph(&mut scaler, g, pen, fill, scratch, &mut masks)?;
            }
            at = end;
        }
        words.push(masks);
    }
    Ok(words)
}

/// The pixel rectangle `[left, top, right, bottom]` all `masks` cover, if any.
fn bounds<'a>(masks: impl IntoIterator<Item = &'a Mask>) -> Option<[i32; 4]> {
    let mut out: Option<[i32; 4]> = None;
    for m in masks.into_iter().filter(|m| !m.is_empty()) {
        let r = out.get_or_insert([m.left, m.top, m.right(), m.bottom()]);
        r[0] = r[0].min(m.left);
        r[1] = r[1].min(m.top);
        r[2] = r[2].max(m.right());
        r[3] = r[3].max(m.bottom());
    }
    out
}

/// Composites `colour` through the union of `masks`: one mask directly, several through a
/// coverage plane (so where they overlap the colour is laid once).
fn layer<'a>(acc: &mut Accum, masks: impl IntoIterator<Item = &'a Mask>, colour: [f32; 4]) {
    let masks: Vec<&Mask> = masks.into_iter().filter(|m| !m.is_empty()).collect();
    match masks.as_slice() {
        [] => {}
        [one] => acc.composite_mask(one, colour),
        many => {
            if let Some(plane) = Plane::union(many.iter().copied()) {
                acc.composite(&plane, colour);
            }
        }
    }
}

pub(crate) fn draw(
    plan: &CaptionPlan,
    shaped: &ShapedText,
    fonts: &dyn FontBytes,
    scale: f64,
) -> Result<CaptionRaster, CoreError> {
    if !(scale.is_finite() && scale > 0.0 && scale <= MAX_SCALE) {
        return Err(invalid(
            "scale",
            &format!("a caption's output scale must be in (0, {MAX_SCALE}]"),
        ));
    }
    let origin = plan.paint.origin;
    if !(origin[0].is_finite() && origin[1].is_finite()) {
        return Err(invalid("paint.origin", "a caption's origin must be finite"));
    }
    let Some(layout) = plan.layout.as_ref() else {
        let (reason, keys) = plan
            .unmeasured
            .as_ref()
            .map_or((json!(null), json!([])), |u| {
                (json!(u.reason), json!(u.keys))
            });
        return Err(
            CoreError::new("CAPTIONS_UNMEASURED", "the caption was not measured")
                .with_details(json!({ "reason": reason, "keys": keys }))
                .with_fix("fetch the project's fonts (fin fonts fetch)"),
        );
    };
    crate::check_plan(plan, shaped)?;
    let bytes = font_bytes(shaped, fonts)?;
    let stroke = plan
        .paint
        .stroke
        .as_ref()
        .filter(|s| premultiply(s.color)[3] > 0.0)
        .map_or(0.0, |s| length(s.width));
    let pen = Pen {
        origin,
        scale,
        stroke: (2.0 * stroke * scale) as f32,
    };
    let mut scratch = Scratch::new();
    let backs = boxes::line_masks(layout, &plan.paint, scale, &mut scratch)?;
    let words = glyph_masks(shaped, plan, &bytes, &pen, &mut scratch)?;
    let all = backs
        .iter()
        .chain(words.iter().flat_map(|w| w.fill.iter().chain(&w.stroke)));
    let Some([left, top, right, bottom]) = bounds(all) else {
        return Ok(CaptionRaster {
            size: Size {
                width: 0,
                height: 0,
            },
            origin,
            rgba8: Vec::new(),
        });
    };
    let (width, height) = (
        i64::from(right) - i64::from(left),
        i64::from(bottom) - i64::from(top),
    );
    check_side("raster", width as f64, height as f64)?;
    if (width * height) as u64 > MAX_RASTER_PIXELS {
        return Err(too_large("raster", width as f64, height as f64));
    }
    let mut acc = Accum::new(left, top, width as usize, height as usize);
    if let Some(b) = &plan.paint.background {
        layer(&mut acc, &backs, premultiply(b.color));
    }
    if let Some(s) = &plan.paint.stroke {
        let strokes: Vec<&Mask> = words.iter().flat_map(|w| &w.stroke).collect();
        layer(&mut acc, strokes, premultiply(s.color));
    }
    for (i, w) in words.iter().enumerate() {
        let colour = premultiply(word_colour(&plan.paint, &plan.words[i]));
        layer(&mut acc, &w.fill, colour);
    }
    Ok(CaptionRaster {
        size: Size {
            width: width as u32,
            height: height as u32,
        },
        origin: [f64::from(left) / scale, f64::from(top) / scale],
        rgba8: acc.quantise(),
    })
}
