//! The glyphs of the raster pass (plan 6D Decision 18): every glyph's outline through swash's
//! scaler (unhinted, at its shaped size × the output scale, at its own `wght`, [`location`]),
//! placed unrounded at `(origin + glyph) × scale` in absolute output px (a word's own origin:
//! the paint's plus its offset; an inline-scaled word's outlines scaled about its box's centre,
//! 6D Task 20), each mask it will make planned as a pixel box and checked (`limits`) before
//! any is drawn; and the checks before any font is read. `compose` draws them.

use std::sync::Arc;

use fin_core::CoreError;
use fin_core::eval::CaptionPlan;
use fin_text::{Glyph, ShapedWord};
use serde_json::json;
use swash::FontRef;
use swash::scale::outline::Outline;
use swash::scale::{ScaleContext, Scaler};
use zeno::{Fill, PathData, Scratch, Style, Transform};

use crate::colr::{Colr, MAX_SCRATCH};
use crate::emoji::{self, Found, Strikes};
use crate::limits::Plan;
use crate::{FontBytes, MAX_SCALE, ShapedText, stroke};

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

pub(crate) fn unmeasured(plan: &CaptionPlan) -> CoreError {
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
pub(crate) type FontFile = (String, Arc<[u8]>);

/// Each font file the glyphs use, in first-use order.
pub(crate) fn font_bytes(
    shaped: &ShapedText,
    fonts: &dyn FontBytes,
) -> Result<Vec<FontFile>, CoreError> {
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

/// What one word's glyphs are drawn with.
pub(crate) struct Pen {
    /// Frame px of the layout's origin for this word (the paint's origin plus its offset).
    pub(crate) origin: [f64; 2],
    /// Output px per frame px.
    pub(crate) scale: f64,
    /// The stroke's full width in output px (twice the outline's reach), 0 for none.
    pub(crate) stroke: f32,
    /// The word's scale about `centre` (output px), drawn into its outlines (`Scaled::Inline`;
    /// 1 otherwise).
    pub(crate) grow: f64,
    pub(crate) centre: [f64; 2],
    /// The word's fill, straight sRGB 0…1: a `COLR` glyph's foreground colour (`colr`).
    pub(crate) foreground: [f32; 4],
}

/// One word's outlines and emoji (absolute output px, y down), whether its fill is drawn, and
/// the full width its outlines are stroked at (0: none).
pub(crate) struct WordOutlines<'a> {
    pub(crate) fill: bool,
    pub(crate) stroke: f32,
    pub(crate) outlines: Vec<Outline>,
    pub(crate) emoji: Vec<emoji::Planned<'a>>,
    /// The planned boxes of what it draws, output px (the quads' overlap check,
    /// `animate::Clearance`).
    pub(crate) ink: Ink,
}

/// A word's planned boxes, output px `[left, top, right, bottom]`: the union of its strokes,
/// and of its fill pass (fills and emoji); `None` for none.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Ink {
    pub(crate) stroke: Option<[f64; 4]>,
    pub(crate) fill: Option<[f64; 4]>,
}

impl WordOutlines<'_> {
    /// A word that draws nothing.
    pub(crate) fn none() -> Self {
        WordOutlines {
            fill: false,
            stroke: 0.0,
            outlines: Vec::new(),
            emoji: Vec::new(),
            ink: Ink::default(),
        }
    }
}

/// `ink` grown to hold `[left, top, right, bottom]`.
pub(crate) fn grow(ink: &mut Option<[f64; 4]>, [l, t, r, b]: [f64; 4]) {
    let u = ink.get_or_insert([l, t, r, b]);
    *u = [u[0].min(l), u[1].min(t), u[2].max(r), u[3].max(b)];
}

/// Glyph `g`'s pen position (baseline) in absolute output px.
fn pen_at(g: &Glyph, pen: &Pen) -> Result<(f64, f64), CoreError> {
    if !(g.x.is_finite() && g.y.is_finite()) {
        return Err(
            CoreError::new("PLAN_MISMATCH", "a shaped glyph has no position")
                .with_details(json!({ "reason": "glyphs" })),
        );
    }
    let (x, y) = (
        (pen.origin[0] + f64::from(g.x)) * pen.scale,
        (pen.origin[1] + f64::from(g.y)) * pen.scale,
    );
    if pen.grow == 1.0 {
        return Ok((x, y));
    }
    let [cx, cy] = pen.centre;
    Ok((cx + (x - cx) * pen.grow, cy + (y - cy) * pen.grow))
}

/// Glyph `g`'s outline placed for `pen`, planned in `plan` (its boxes grown into `ink`); `None`
/// when it draws nothing.
fn place(
    scaler: &mut Scaler<'_>,
    g: &Glyph,
    pen: &Pen,
    fill: bool,
    plan: &mut Plan,
    scratch: &mut Scratch,
    ink: &mut Ink,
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
    // The boxes zeno will give the masks: its own bounds of the styled path (the stroker runs,
    // nothing is rasterised), which `Mask::render` snaps out exactly as `Plan::add` does.
    let mut planned = |what: &str, style: Style, into: &mut Option<[f64; 4]>| {
        let b = scratch.bounds(outline.path(), style, None);
        let r = [b.min.x, b.min.y, b.max.x, b.max.y].map(f64::from);
        grow(into, r);
        plan.add(what, r[0], r[1], r[2], r[3])
    };
    if pen.stroke > 0.0 {
        let style = Style::Stroke(stroke::style(pen.stroke));
        planned("glyph stroke", style, &mut ink.stroke)?;
    }
    if fill {
        planned("glyph", Style::Fill(Fill::NonZero), &mut ink.fill)?;
    }
    Ok(Some(outline))
}

/// The faces a block's glyphs are drawn from: one `FontRef` per (file, face), so swash's caches
/// see one font each, with its `CBDT` strikes and its `COLR` glyphs (`None` for a font without
/// them), and one scale context for all of them.
pub(crate) struct Faces<'a> {
    fonts: &'a [FontFile],
    #[allow(clippy::type_complexity)]
    refs: Vec<(
        (usize, u32),
        FontRef<'a>,
        Option<Strikes<'a>>,
        Option<Colr<'a>>,
    )>,
    ctx: ScaleContext,
    /// The weighted work the caption's `COLR` glyphs have left, spent at rest by
    /// [`Faces::colr_at_rest`] (`colr`, "Limits").
    colr_work: f64,
    /// Each distinct `COLR` glyph's reckoned work (`None`: it paints nothing, or not in its
    /// every state), by face slot, id, size and weight.
    colr_reckoned: std::collections::HashMap<(usize, u16, u32, u16), Option<f64>>,
}

impl<'a> Faces<'a> {
    pub(crate) fn new(fonts: &'a [FontFile]) -> Faces<'a> {
        Faces {
            fonts,
            refs: Vec::new(),
            ctx: ScaleContext::new(),
            colr_work: crate::colr::MAX_WORK,
            colr_reckoned: std::collections::HashMap::new(),
        }
    }

    /// `word`'s outlines placed for `pen` (glyphs left to right), each planned in `plan`.
    /// The face `g` is drawn from: its index in `refs`, opened on first use.
    fn slot(&mut self, g: &Glyph) -> Result<usize, CoreError> {
        let file = self
            .fonts
            .iter()
            .position(|(s, _)| *s == g.font)
            .expect("font_bytes holds every glyph's file");
        let key = (file, g.face);
        if let Some(i) = self.refs.iter().position(|(k, ..)| *k == key) {
            return Ok(i);
        }
        let data: &'a [u8] = &self.fonts[file].1;
        let f = FontRef::from_index(data, g.face as usize)
            .ok_or_else(|| unreadable(&g.font, g.face))?;
        let strikes = Strikes::new(data, g.face);
        self.refs.push((key, f, strikes, Colr::new(data, g.face)));
        Ok(self.refs.len() - 1)
    }

    /// Which of `word`'s `COLR` glyphs may be painted (`colr`, "Limits"): decided at rest (the
    /// word at scale 1 at `pen`, the output scale, no quads), every word whatever its state
    /// (faded out or not yet shown too), in word then glyph order over the whole caption, each
    /// glyph's reckoned work taken from the caption's budget while it lasts; a glyph whose
    /// reckoned scratch as a quad (2×: four times the bytes) is past the painter's limit never
    /// draws (third review: else it showed at rest and vanished as a quad). Nothing here
    /// depends on the frame's motion or on the raster's mode, so a glyph drawn in one frame is
    /// drawn in every frame. An identical glyph (face, id, size, weight) is reckoned once.
    /// `true` for a glyph that is not a `COLR` one.
    pub(crate) fn colr_at_rest(
        &mut self,
        word: &ShapedWord,
        pen: &Pen,
    ) -> Result<Vec<bool>, CoreError> {
        let mut out = Vec::with_capacity(word.glyphs.len());
        for g in &word.glyphs {
            let slot = self.slot(g)?;
            let (_, _, strikes, colr) = &self.refs[slot];
            let ppem = (f64::from(g.size) * pen.scale) as f32;
            let Some(c) = colr.as_ref().filter(|c| c.has(g.id)) else {
                out.push(true);
                continue;
            };
            if strikes
                .as_ref()
                .is_some_and(|s| s.find(g.id, ppem).is_some())
            {
                out.push(true);
                continue;
            }
            let key = (slot, g.id, ppem.to_bits(), g.weight);
            let work = match self.colr_reckoned.get(&key) {
                Some(w) => *w,
                None => {
                    let glyph = c.glyph(g.id, ppem, pen_at(g, pen)?, g.weight, pen.foreground);
                    // Its largest state is the quad, at `QUAD_OVERSAMPLE` × the size: a glyph
                    // that could not be painted there is not drawn at all, so it never blinks.
                    let quad = crate::QUAD_OVERSAMPLE * crate::QUAD_OVERSAMPLE;
                    let w = glyph.reckoned().filter(|_| {
                        glyph
                            .scratch()
                            .is_some_and(|b| b * quad <= MAX_SCRATCH as f64)
                    });
                    self.colr_reckoned.insert(key, w);
                    w
                }
            };
            let left = self.colr_work;
            let fits = work.is_some_and(|w| w <= left);
            if let (true, Some(w)) = (fits, work) {
                self.colr_work = left - w;
            }
            out.push(fits);
        }
        Ok(out)
    }

    pub(crate) fn word(
        &mut self,
        word: &ShapedWord,
        pen: &Pen,
        fill: bool,
        allowed: &[bool],
        plan: &mut Plan,
        scratch: &mut Scratch,
    ) -> Result<WordOutlines<'a>, CoreError> {
        let mut out = WordOutlines {
            fill,
            stroke: pen.stroke,
            outlines: Vec::new(),
            emoji: Vec::new(),
            ink: Ink::default(),
        };
        if !fill && pen.stroke <= 0.0 {
            return Ok(out);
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
            let slot = self.slot(first)?;
            let (_, font, strikes, colr) = &self.refs[slot];
            let mut ppem = (f64::from(first.size) * pen.scale) as f32;
            if pen.grow != 1.0 {
                ppem = (f64::from(first.size) * pen.scale * pen.grow) as f32;
            }
            let mut scaler = scaler(&mut self.ctx, *font, ppem, first.weight);
            for (g, &ok) in word.glyphs[at..end].iter().zip(&allowed[at..end]) {
                // A glyph with a bitmap is that bitmap (and no stroke), never its outline.
                match strikes.as_ref().and_then(|s| s.find(g.id, ppem)) {
                    Some(Found::Image(strike)) => {
                        if fill {
                            let (x, y) = pen_at(g, pen)?;
                            let e = emoji::place(&strike, x, y, f64::from(ppem), plan)?;
                            grow(&mut out.ink.fill, e.rect().map(f64::from));
                            out.emoji.push(e);
                        }
                    }
                    Some(Found::Unusable) => {}
                    // A `COLR` glyph is painted (and not stroked), never its outline; its paint
                    // is walked only when its fill is drawn (review B1).
                    None if let Some(c) = colr.as_ref().filter(|c| c.has(g.id)) => {
                        if fill
                            && let Some(e) = emoji::place_colr(
                                c.glyph(g.id, ppem, pen_at(g, pen)?, first.weight, pen.foreground),
                                plan,
                                ok,
                            )?
                        {
                            grow(&mut out.ink.fill, e.rect().map(f64::from));
                            out.emoji.push(e);
                        }
                    }
                    None => {
                        let ink = &mut out.ink;
                        if let Some(o) = place(&mut scaler, g, pen, fill, plan, scratch, ink)? {
                            out.outlines.push(o);
                        }
                    }
                }
            }
            at = end;
        }
        Ok(out)
    }
}

/// The checks before any font file is read: the scale, the origin, a measured plan, and the
/// plan's boxes equal to the shaped ones (the errors' order is part of the contract).
pub(crate) fn validate(
    caption: &CaptionPlan,
    shaped: &ShapedText,
    scale: f64,
) -> Result<(), CoreError> {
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
    if caption.layout.is_none() {
        return Err(unmeasured(caption));
    }
    crate::check_plan(caption, shaped)
}

#[cfg(test)]
mod tests;
