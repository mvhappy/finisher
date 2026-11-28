//! The raster pass (plan 6D Decisions 18 and 19), in two phases:
//!
//! 1. **Plan** (`prepare`): every line's background box and every drawn word's outlines
//!    (`raster`, each word at its own offset; `animate`), the block's first, then each word
//!    quad's at `QUAD_OVERSAMPLE` × the scale, each quad a raster of its own in the same
//!    `limits::Plan`, so every mask, every bitmap and the quads' ×2 pixels are checked before
//!    anything is drawn.
//!    In [`Scaled::Quads`] mode the quads are then checked against the other words' ink
//!    (`animate::Clearance`): a quad whose stroke would, at its word's scale, reach another
//!    word's fill (or whose fill a later word's, or whose translucent stroke one of its own
//!    opacity) cannot keep plan Decision 18's order (a quad is composited over the finished
//!    block), so the whole block is planned again [`Scaled::Inline`] and drawn as that raster,
//!    bit for bit, with no quads.
//! 2. **Draw**: zeno 8-bit masks, then the block: the boxes, the strokes under the fills, each
//!    word's fill and emoji; boxes and strokes each composited once per group of one opacity
//!    through the union of the group's masks (`paint`), so a still block is one union each, as
//!    before animation. Then each quad the same way (its word's stroke, fill and emoji).

use fin_core::CoreError;
use fin_core::eval::CaptionPlan;
use zeno::{Fill, Scratch, Style};

use crate::animate::{self, Clearance, LineMotion, Motion, WordInk};
use crate::emoji;
use crate::limits::{self, Plan};
use crate::paint::{Accum, Plane, fade, length, premultiply, unit, word_colour};
use crate::raster::{Faces, FontFile, Mask, Pen, WordOutlines, font_bytes, unmeasured, validate};
use crate::{
    CaptionRaster, FontBytes, MAX_RASTER_PIXELS, Scaled, ShapedText, Size, WordQuad, boxes, stroke,
};

/// Everything a raster draws, planned and checked (phase 1); nothing drawn yet.
pub(crate) struct Prepared<'a> {
    /// Each drawn line's box, with its line's index.
    pub(crate) rects: Vec<(usize, boxes::RoundRect)>,
    pub(crate) lines: Vec<LineMotion>,
    pub(crate) motions: Vec<Motion>,
    /// The block's words, one per plan word (nothing for a quad's or a hidden word).
    pub(crate) words: Vec<WordOutlines<'a>>,
    /// The quads' words, with their indices.
    pub(crate) quads: Vec<(usize, WordOutlines<'a>)>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) plan: Plan,
}

/// Word `i`'s fill at its opacity, premultiplied.
fn fill_colour(caption: &CaptionPlan, i: usize, m: &Motion) -> [f32; 4] {
    fade(
        premultiply(word_colour(&caption.paint, &caption.words[i])),
        m.opacity,
    )
}

/// Phase 1 for validated input and the font files its glyphs use (`fonts`, borrowed by the
/// emoji it plans), its rasters within `max_pixels` ([`Plan::within`]).
pub(crate) fn prepare<'a>(
    caption: &CaptionPlan,
    shaped: &ShapedText,
    fonts: &'a [FontFile],
    (scale, scaled): (f64, Scaled),
    max_pixels: u64,
) -> Result<Prepared<'a>, CoreError> {
    let layout = caption.layout.as_ref().ok_or_else(|| unmeasured(caption))?;
    let reach = caption
        .paint
        .stroke
        .as_ref()
        .filter(|s| premultiply(s.color)[3] > 0.0)
        .map_or(0.0, |s| length(s.width));
    let motions: Vec<Motion> = caption
        .words
        .iter()
        .map(|w| Motion::of(w, scaled))
        .collect();
    let lines = animate::lines(layout, &motions);
    let mut plan = Plan::within(max_pixels);
    let rects = boxes::line_boxes(layout, &caption.paint, scale, &lines, &mut plan)?;
    let origin = caption.paint.origin;
    let pen = |offset: [f64; 2], i: usize, scale: f64, grow: f64| {
        let o = [origin[0] + offset[0], origin[1] + offset[1]];
        let c = animate::box_centre(layout, o, i);
        let mut stroke = 2.0 * reach * scale;
        if grow != 1.0 {
            stroke *= grow;
        }
        Pen {
            origin: o,
            scale,
            stroke: stroke as f32,
            grow,
            centre: [c[0] * scale, c[1] * scale],
            foreground: word_colour(&caption.paint, &caption.words[i]).map(unit),
        }
    };
    let mut faces = Faces::new(fonts);
    let mut scratch = Scratch::new();
    // Which `COLR` glyphs draw is decided once, every word at rest, so it holds at every frame.
    let allowed = shaped
        .words
        .iter()
        .enumerate()
        .map(|(i, word)| faces.colr_at_rest(word, &pen([0.0; 2], i, scale, 1.0)))
        .collect::<Result<Vec<_>, _>>()?;
    let mut words = Vec::with_capacity(shaped.words.len());
    for (i, word) in shaped.words.iter().enumerate() {
        let m = &motions[i];
        if !m.drawn() || m.quad {
            words.push(WordOutlines::none());
            continue;
        }
        // Quads mode leaves only words at scale 1 here; inline, the scale is drawn.
        let p = pen(m.offset, i, scale, m.scale);
        let fill = fill_colour(caption, i, m)[3] > 0.0;
        words.push(faces.word(word, &p, fill, &allowed[i], &mut plan, &mut scratch)?);
    }
    let mut quads = Vec::new();
    for (i, word) in shaped.words.iter().enumerate() {
        let m = &motions[i];
        if !(m.drawn() && m.quad) {
            continue;
        }
        plan.next_raster();
        let p = pen(m.offset, i, animate::quad_scale(scale), 1.0);
        let fill = fill_colour(caption, i, m)[3] > 0.0;
        let allowed = &allowed[i];
        quads.push((
            i,
            faces.word(word, &p, fill, allowed, &mut plan, &mut scratch)?,
        ));
    }
    Ok(Prepared {
        rects,
        lines,
        motions,
        words,
        quads,
        plan,
    })
}

/// One word's masks (and decoded emoji), kept per word until composited.
#[derive(Default)]
struct WordMasks {
    stroke: Vec<Mask>,
    fill: Vec<Mask>,
    images: Vec<emoji::Image>,
}

fn render_word(w: &WordOutlines, scratch: &mut Scratch) -> WordMasks {
    let style = Style::Stroke(stroke::style(w.stroke));
    let mut out = WordMasks::default();
    for o in &w.outlines {
        if w.stroke > 0.0 {
            out.stroke.push(Mask::render(o.path(), style, scratch));
        }
        if w.fill {
            out.fill
                .push(Mask::render(o.path(), Style::Fill(Fill::NonZero), scratch));
        }
    }
    // An emoji that does not decode draws nothing.
    out.images = w.emoji.iter().filter_map(emoji::Planned::render).collect();
    out
}

/// The pixel rectangle `[left, top, right, bottom]` all `masks` and `images` cover, if any.
fn bounds<'a>(
    masks: impl IntoIterator<Item = &'a Mask>,
    images: impl IntoIterator<Item = &'a emoji::Image>,
) -> Option<[i32; 4]> {
    let mut out: Option<[i32; 4]> = None;
    let rects = masks
        .into_iter()
        .filter(|m| !m.is_empty())
        .map(|m| [m.left, m.top, m.right(), m.bottom()])
        .chain(images.into_iter().map(emoji::Image::rect));
    for [l, t, r, b] in rects {
        let u = out.get_or_insert([l, t, r, b]);
        *u = [u[0].min(l), u[1].min(t), u[2].max(r), u[3].max(b)];
    }
    out
}

/// Composites `colour` through the union of `masks`: one mask directly, several through a
/// coverage plane (so where they overlap the colour is laid once).
fn layer(acc: &mut Accum, masks: &[&Mask], colour: [f32; 4]) {
    let masks: Vec<&Mask> = masks.iter().copied().filter(|m| !m.is_empty()).collect();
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

/// [`layer`] per group of masks of one opacity, groups in the order first met, each at
/// `colour` faded by its opacity.
fn grouped<'m>(
    acc: &mut Accum,
    masks: impl IntoIterator<Item = (f32, &'m Mask)>,
    colour: [f32; 4],
) {
    let mut groups: Vec<(u32, Vec<&Mask>)> = Vec::new();
    for (opacity, m) in masks {
        match groups.iter_mut().find(|(o, _)| *o == opacity.to_bits()) {
            Some((_, ms)) => ms.push(m),
            None => groups.push((opacity.to_bits(), vec![m])),
        }
    }
    for (opacity, ms) in groups {
        layer(acc, &ms, fade(colour, f32::from_bits(opacity)));
    }
}

/// A drawn bitmap at an absolute output-px position.
struct Drawn {
    left: i32,
    top: i32,
    size: Size,
    rgba8: Vec<u8>,
}

/// The bitmap of the boxes `backs` (with their lines' indices) and the words `words` (with
/// their indices), or `None` when they cover nothing.
fn compose(
    caption: &CaptionPlan,
    p: &Prepared,
    backs: &[(usize, Mask)],
    words: &[(usize, WordMasks)],
) -> Result<Option<Drawn>, CoreError> {
    let all = backs.iter().map(|(_, m)| m).chain(
        words
            .iter()
            .flat_map(|(_, w)| w.stroke.iter().chain(&w.fill)),
    );
    let images = words.iter().flat_map(|(_, w)| &w.images);
    let Some([left, top, right, bottom]) = bounds(all, images) else {
        return Ok(None);
    };
    // Inside the planned union, which `limits` bounded; checked again on what was drawn
    // (a backstop: zeno and the plan agree on every mask's box, tested in `raster`).
    let (width, height) = ((right - left) as usize, (bottom - top) as usize);
    limits::check("raster", width as f64, height as f64, MAX_RASTER_PIXELS)?;
    let mut acc = Accum::new(left, top, width, height);
    if let Some(b) = &caption.paint.background {
        let masks = backs.iter().map(|(l, m)| (p.lines[*l].opacity, m));
        grouped(&mut acc, masks, premultiply(b.color));
    }
    if let Some(s) = &caption.paint.stroke {
        let masks = words
            .iter()
            .flat_map(|(i, w)| w.stroke.iter().map(|m| (p.motions[*i].opacity, m)));
        grouped(&mut acc, masks, premultiply(s.color));
    }
    for (i, w) in words {
        let m = &p.motions[*i];
        let fills: Vec<&Mask> = w.fill.iter().collect();
        layer(&mut acc, &fills, fill_colour(caption, *i, m));
        for img in &w.images {
            let size = (img.width as usize, img.height as usize);
            acc.composite_image((img.left, img.top), size, &img.rgba8, m.opacity);
        }
    }
    Ok(Some(Drawn {
        left,
        top,
        size: Size {
            width: width as u32,
            height: height as u32,
        },
        rgba8: acc.quantise(),
    }))
}

/// Where `p`'s words lay ink (a quads-mode plan at `scale`), frame px.
fn clearance(caption: &CaptionPlan, p: &Prepared, scale: f64) -> Clearance {
    let stroke_alpha = caption
        .paint
        .stroke
        .as_ref()
        .map_or(0.0, |s| premultiply(s.color)[3]);
    let mut c = Clearance {
        block: Vec::new(),
        quads: Vec::new(),
        pad: 1.0 / scale,
        stroke_alpha,
    };
    if p.quads.is_empty() {
        // Nothing to check (and nothing for a cache entry to keep).
        return c;
    }
    let ink = |w: &WordOutlines, i: usize, s: f64| {
        let frame = |[l, t, r, b]: [f64; 4]| [l / s, t / s, r / s, b / s];
        (w.ink.stroke.is_some() || w.ink.fill.is_some()).then(|| WordInk {
            word: i,
            stroke: w.ink.stroke.map(frame),
            fill: w.ink.fill.map(frame),
            opacity: p.motions[i].opacity,
        })
    };
    let layout = caption.layout.as_ref().expect("validated");
    let o = caption.paint.origin;
    let qs = animate::quad_scale(scale);
    c.block = p
        .words
        .iter()
        .enumerate()
        .filter_map(|(i, w)| ink(w, i, scale))
        .collect();
    c.quads = p
        .quads
        .iter()
        .filter_map(|(i, w)| {
            let m = &p.motions[*i];
            let centre = animate::box_centre(layout, [o[0] + m.offset[0], o[1] + m.offset[1]], *i);
            ink(w, *i, qs).map(|k| (k, centre))
        })
        .collect();
    c
}

pub(crate) fn draw(
    caption: &CaptionPlan,
    shaped: &ShapedText,
    fonts: &dyn FontBytes,
    (scale, scaled): (f64, Scaled),
    max_pixels: u64,
) -> Result<CaptionRaster, CoreError> {
    Ok(draw_checked(caption, shaped, fonts, (scale, scaled), max_pixels)?.0)
}

/// [`draw`], with the quads' [`Clearance`] when the raster was drawn in quads mode (`None`: it
/// is the inline raster, asked for or fallen back to).
pub(crate) fn draw_checked(
    caption: &CaptionPlan,
    shaped: &ShapedText,
    fonts: &dyn FontBytes,
    (scale, scaled): (f64, Scaled),
    max_pixels: u64,
) -> Result<(CaptionRaster, Option<Clearance>), CoreError> {
    validate(caption, shaped, scale)?;
    let bytes = font_bytes(shaped, fonts)?;
    let mut p = prepare(caption, shaped, &bytes, (scale, scaled), max_pixels)?;
    let mut clear = None;
    if scaled == Scaled::Quads {
        let c = clearance(caption, &p, scale);
        if c.holds(&caption.words) {
            clear = Some(c);
        } else {
            p = prepare(caption, shaped, &bytes, (scale, Scaled::Inline), max_pixels)?;
        }
    }
    let raster = paint_prepared(caption, &p, scale)?;
    Ok((raster, clear))
}

/// Phase 2: draws `p` (planned at `scale`).
fn paint_prepared(
    caption: &CaptionPlan,
    p: &Prepared,
    scale: f64,
) -> Result<CaptionRaster, CoreError> {
    let mut scratch = Scratch::new();
    let block = {
        let backs: Vec<(usize, Mask)> = p
            .rects
            .iter()
            .map(|(l, r)| (*l, boxes::render(r, &mut scratch)))
            .collect();
        let words: Vec<(usize, WordMasks)> = p
            .words
            .iter()
            .enumerate()
            .map(|(i, w)| (i, render_word(w, &mut scratch)))
            .collect();
        compose(caption, p, &backs, &words)?
    };
    let qs = animate::quad_scale(scale);
    let mut quads = Vec::with_capacity(p.quads.len());
    for (i, w) in &p.quads {
        let words = [(*i, render_word(w, &mut scratch))];
        let Some(d) = compose(caption, p, &[], &words)? else {
            continue;
        };
        let m = &p.motions[*i];
        let layout = caption.layout.as_ref().expect("validated");
        let o = caption.paint.origin;
        quads.push(WordQuad {
            word: *i,
            rect: [
                f64::from(d.left) / qs,
                f64::from(d.top) / qs,
                f64::from(d.size.width) / qs,
                f64::from(d.size.height) / qs,
            ],
            centre: animate::box_centre(layout, [o[0] + m.offset[0], o[1] + m.offset[1]], *i),
            size: d.size,
            rgba8: d.rgba8,
        });
    }
    Ok(match block {
        Some(d) => CaptionRaster {
            size: d.size,
            origin: [f64::from(d.left) / scale, f64::from(d.top) / scale],
            rgba8: d.rgba8,
            quads,
        },
        None => CaptionRaster {
            size: Size {
                width: 0,
                height: 0,
            },
            origin: caption.paint.origin,
            rgba8: Vec::new(),
            quads,
        },
    })
}
