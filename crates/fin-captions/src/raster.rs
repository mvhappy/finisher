//! The raster pass (plan 6D Decision 18), in two phases:
//!
//! 1. **Plan.** Every glyph's outline through swash's scaler (unhinted, at its shaped size ×
//!    the output scale, at its own `wght`, [`location`]), placed unrounded at
//!    `(origin + glyph) × scale` in absolute output px, and every line's background box; each
//!    mask they will make is planned as a pixel box and checked (`limits`) before any is drawn.
//! 2. **Draw.** zeno 8-bit masks: the boxes, the stroke of each glyph under the fills, each
//!    glyph's fill; each layer is composited once through the union of its masks (`paint`).

use std::sync::Arc;

use fin_core::CoreError;
use fin_core::eval::CaptionPlan;
use fin_text::Glyph;
use serde_json::json;
use swash::FontRef;
use swash::scale::outline::Outline;
use swash::scale::{ScaleContext, Scaler};
use zeno::{Fill, PathData, Scratch, Style, Transform};

use crate::emoji::{self, Found, Strikes};
use crate::limits::Plan;
use crate::paint::{Accum, Plane, length, premultiply, word_colour};
use crate::{CaptionRaster, FontBytes, MAX_SCALE, ShapedText, Size, boxes, stroke};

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

fn invalid(path: &str, message: &str) -> CoreError {
    CoreError::new("INVALID_RANGE", message.to_string()).with_details(json!({ "path": path }))
}

/// `CAPTIONS_UNMEASURED {reason: fontMissing, keys}`: the plan was measured with font files
/// this worker cannot provide now, so the caption cannot be drawn (as an unmeasured one).
pub(crate) fn font_missing(keys: Vec<String>) -> CoreError {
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

fn unmeasured(plan: &CaptionPlan) -> CoreError {
    let (reason, keys) = plan
        .unmeasured
        .as_ref()
        .map_or((json!(null), json!([])), |u| {
            (json!(u.reason), json!(u.keys))
        });
    CoreError::new("CAPTIONS_UNMEASURED", "the caption was not measured")
        .with_details(json!({ "reason": reason, "keys": keys }))
        .with_fix("fetch the project's fonts (fin fonts fetch)")
}

/// A font file the glyphs use: its SHA-256 and its bytes.
type FontFile = (String, Arc<[u8]>);

/// Each font file the glyphs use, in first-use order.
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

/// The variation location glyphs of `weight` are drawn at: the `wght` the shaper measured
/// them at (the only axis a request drives), so a variable face (one file serving Regular and
/// Bold) draws the weight its box was measured with. A face without a `wght` axis ignores it.
fn location(weight: u16) -> [(swash::Tag, f32); 1] {
    [(swash::tag_from_bytes(b"wght"), f32::from(weight))]
}

/// A scaler for `font` at `ppem`, unhinted, at `weight`'s variation location. The context's
/// coordinates are cleared first: swash's `variations` sets only the axes it is given and
/// keeps the rest from the context's previous font, so a face drawn after another variable
/// face would inherit its coordinates (Inter's `opsz` taking `TestVar`'s `wght`).
fn scaler<'a>(ctx: &'a mut ScaleContext, font: FontRef<'a>, ppem: f32, weight: u16) -> Scaler<'a> {
    ctx.builder(font)
        .size(ppem)
        .hint(false)
        .normalized_coords(std::iter::empty::<i16>())
        .variations(location(weight))
        .build()
}

/// What every glyph is drawn with.
struct Pen {
    origin: [f64; 2],
    scale: f64,
    /// The stroke's full width in output px (twice the outline's reach), 0 for none.
    stroke: f32,
}

/// One word's outlines and emoji (absolute output px, y down) and whether its fill is drawn.
struct WordOutlines<'a> {
    fill: bool,
    outlines: Vec<Outline>,
    emoji: Vec<emoji::Planned<'a>>,
}

/// Glyph `g`'s pen position (baseline) in absolute output px.
fn pen_at(g: &Glyph, pen: &Pen) -> Result<(f64, f64), CoreError> {
    if !(g.x.is_finite() && g.y.is_finite()) {
        return Err(
            CoreError::new("PLAN_MISMATCH", "a shaped glyph has no position")
                .with_details(json!({ "reason": "glyphs" })),
        );
    }
    Ok((
        (pen.origin[0] + f64::from(g.x)) * pen.scale,
        (pen.origin[1] + f64::from(g.y)) * pen.scale,
    ))
}

/// Glyph `g`'s outline placed for `pen`, planned in `plan`; `None` when it draws nothing.
fn place(
    scaler: &mut Scaler<'_>,
    g: &Glyph,
    pen: &Pen,
    fill: bool,
    plan: &mut Plan,
) -> Result<Option<Outline>, CoreError> {
    let (x, y) = pen_at(g, pen)?;
    let Some(mut outline) = scaler.scale_outline(g.id) else {
        return Ok(None);
    };
    if outline.points().is_empty() {
        return Ok(None);
    }
    // Font units are y up: flip about the baseline, then move to the pen.
    outline.transform(&Transform::new(1.0, 0.0, 0.0, -1.0, x as f32, y as f32));
    // The points' bounds hold the curves; a stroke reaches half its width out (round joins),
    // and a pixel more for its antialiasing.
    let b = outline.bounds();
    let (x0, y0) = (f64::from(b.min.x), f64::from(b.min.y));
    let (x1, y1) = (f64::from(b.max.x), f64::from(b.max.y));
    if pen.stroke > 0.0 {
        let r = f64::from(pen.stroke) / 2.0 + 1.0;
        plan.add("glyph stroke", x0 - r, y0 - r, x1 + r, y1 + r)?;
    }
    if fill {
        plan.add("glyph", x0, y0, x1, y1)?;
    }
    Ok(Some(outline))
}

/// Every word's placed outlines, in word order (glyphs left to right).
fn outlines<'a>(
    shaped: &ShapedText,
    caption: &CaptionPlan,
    fonts: &'a [FontFile],
    pen: &Pen,
    plan: &mut Plan,
) -> Result<Vec<WordOutlines<'a>>, CoreError> {
    // One `FontRef` per (file, face), so swash's caches see one font each, and its `CBDT`
    // strikes (a font without any has `None`).
    let mut refs: Vec<((usize, u32), FontRef<'_>, Option<Strikes<'a>>)> = Vec::new();
    let mut ctx = ScaleContext::new();
    let mut words = Vec::with_capacity(shaped.words.len());
    for (i, word) in shaped.words.iter().enumerate() {
        let fill = premultiply(word_colour(&caption.paint, &caption.words[i]))[3] > 0.0;
        let mut out = WordOutlines {
            fill,
            outlines: Vec::new(),
            emoji: Vec::new(),
        };
        if !fill && pen.stroke <= 0.0 {
            words.push(out);
            continue;
        }
        // Runs of glyphs sharing a face, a size and a weight share a scaler.
        let mut at = 0;
        while at < word.glyphs.len() {
            let first = &word.glyphs[at];
            let end = word.glyphs[at..]
                .iter()
                .position(|g| {
                    g.font != first.font
                        || g.face != first.face
                        || g.size != first.size
                        || g.weight != first.weight
                })
                .map_or(word.glyphs.len(), |n| at + n);
            let file = fonts
                .iter()
                .position(|(s, _)| *s == first.font)
                .expect("font_bytes holds every glyph's file");
            let key = (file, first.face);
            let slot = match refs.iter().position(|(k, ..)| *k == key) {
                Some(i) => i,
                None => {
                    let data: &'a [u8] = &fonts[file].1;
                    let f = FontRef::from_index(data, first.face as usize)
                        .ok_or_else(|| unreadable(&first.font, first.face))?;
                    refs.push((key, f, Strikes::new(data, first.face)));
                    refs.len() - 1
                }
            };
            let (_, font, strikes) = &refs[slot];
            let ppem = (f64::from(first.size) * pen.scale) as f32;
            let mut scaler = scaler(&mut ctx, *font, ppem, first.weight);
            for g in &word.glyphs[at..end] {
                // A glyph with a bitmap is that bitmap (and no stroke), never its outline.
                match strikes.as_ref().and_then(|s| s.find(g.id, ppem)) {
                    Some(Found::Image(strike)) => {
                        if fill {
                            let (x, y) = pen_at(g, pen)?;
                            out.emoji
                                .push(emoji::place(&strike, x, y, f64::from(ppem), plan)?);
                        }
                    }
                    Some(Found::Unusable) => {}
                    None => {
                        if let Some(o) = place(&mut scaler, g, pen, fill, plan)? {
                            out.outlines.push(o);
                        }
                    }
                }
            }
            at = end;
        }
        words.push(out);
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
    caption: &CaptionPlan,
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
    let origin = caption.paint.origin;
    if !(origin[0].is_finite() && origin[1].is_finite()) {
        return Err(invalid("paint.origin", "a caption's origin must be finite"));
    }
    let Some(layout) = caption.layout.as_ref() else {
        return Err(unmeasured(caption));
    };
    crate::check_plan(caption, shaped)?;
    let bytes = font_bytes(shaped, fonts)?;
    let stroke = caption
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
    // Phase 1: everything planned and checked; nothing drawn yet.
    let mut plan = Plan::default();
    let rects = boxes::line_boxes(layout, &caption.paint, scale, &mut plan)?;
    let words = outlines(shaped, caption, &bytes, &pen, &mut plan)?;
    // Phase 2: the masks, then the bitmap.
    let mut scratch = Scratch::new();
    let backs: Vec<Mask> = rects
        .iter()
        .map(|r| boxes::render(r, &mut scratch))
        .collect();
    let style = Style::Stroke(stroke::style(pen.stroke));
    let mut strokes = Vec::new();
    let mut fills: Vec<Vec<Mask>> = Vec::with_capacity(words.len());
    for w in &words {
        let mut fill = Vec::new();
        for o in &w.outlines {
            if pen.stroke > 0.0 {
                strokes.push(Mask::render(o.path(), style, &mut scratch));
            }
            if w.fill {
                fill.push(Mask::render(
                    o.path(),
                    Style::Fill(Fill::NonZero),
                    &mut scratch,
                ));
            }
        }
        fills.push(fill);
    }
    // The emoji, decoded and scaled: one that does not decode draws nothing.
    let images: Vec<Vec<emoji::Image>> = words
        .iter()
        .map(|w| w.emoji.iter().filter_map(emoji::Planned::render).collect())
        .collect();
    let all = backs.iter().chain(&strokes).chain(fills.iter().flatten());
    let covered = images
        .iter()
        .flatten()
        .map(emoji::Image::rect)
        .fold(bounds(all), |b, r| {
            Some(b.map_or(r, |b| {
                [
                    b[0].min(r[0]),
                    b[1].min(r[1]),
                    b[2].max(r[2]),
                    b[3].max(r[3]),
                ]
            }))
        });
    let Some([left, top, right, bottom]) = covered else {
        return Ok(CaptionRaster {
            size: Size {
                width: 0,
                height: 0,
            },
            origin,
            rgba8: Vec::new(),
        });
    };
    // Inside the planned union, which `limits` bounded.
    let (width, height) = ((right - left) as usize, (bottom - top) as usize);
    let mut acc = Accum::new(left, top, width, height);
    if let Some(b) = &caption.paint.background {
        layer(&mut acc, &backs, premultiply(b.color));
    }
    if let Some(s) = &caption.paint.stroke {
        layer(&mut acc, &strokes, premultiply(s.color));
    }
    for (i, w) in fills.iter().enumerate() {
        let colour = premultiply(word_colour(&caption.paint, &caption.words[i]));
        layer(&mut acc, w, colour);
        for img in &images[i] {
            let size = (img.width as usize, img.height as usize);
            acc.composite_image((img.left, img.top), size, &img.rgba8);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The outline points of `ch` in `font` from `scaler`.
    fn points(scaler: &mut Scaler<'_>, font: FontRef<'_>, ch: char) -> Vec<(f32, f32)> {
        let gid = font.charmap().map(ch);
        let outline = scaler.scale_outline(gid).expect("an outline");
        outline.points().iter().map(|p| (p.x, p.y)).collect()
    }

    /// One `ScaleContext` serves every face of a block: a face scaled after another must not
    /// inherit its variation coordinates. `TestVar` has `wght` only; Inter has `opsz` then
    /// `wght`, so a stale first coordinate would move Inter's optical size.
    #[test]
    fn faces_do_not_inherit_variation_coords() {
        let Some(dir) = std::env::var_os("FIN_FONT_CACHE") else {
            assert!(
                std::env::var("FIN_REQUIRE_FONTS").as_deref() != Ok("1"),
                "no font cache"
            );
            eprintln!("skipped: FIN_FONT_CACHE is not set");
            return;
        };
        let inter = std::fs::read(
            std::path::Path::new(&dir)
                .join("4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf"),
        )
        .expect("Inter Variable is in the cache");
        let var = fin_testfonts::test_variable();
        let inter_ref = FontRef::from_index(&inter, 0).unwrap();
        let var_ref = FontRef::from_index(&var, 0).unwrap();
        let mut fresh = ScaleContext::new();
        let want = points(
            &mut scaler(&mut fresh, inter_ref, 64.0, 400),
            inter_ref,
            'H',
        );
        let mut shared = ScaleContext::new();
        let _ = points(&mut scaler(&mut shared, var_ref, 64.0, 900), var_ref, 'H');
        let got = points(
            &mut scaler(&mut shared, inter_ref, 64.0, 400),
            inter_ref,
            'H',
        );
        assert_eq!(got, want, "Inter after TestVar at wght 900");
    }
}
