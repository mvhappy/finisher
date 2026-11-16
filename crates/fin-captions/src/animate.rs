//! Word animation in the raster (6D Task 20, plan Decision 19, spec §11.4): the plan's
//! per-word `scale`, `offset` and `opacity` (`color` is the fill's, `paint::word_colour`).
//!
//! - **Sanitised first** (as the paint is, `paint::unit` and `length`): an opacity is clamped
//!   to 0…1 and is 0 when not finite; an offset component that is not finite is 0; a scale
//!   that is not finite or not positive is 0. A word at opacity 0 or scale 0 is not drawn.
//! - **Offset and opacity** are applied while the block is built: the word's glyphs are placed
//!   from the paint's origin plus its offset (frame px), and its fill, its stroke and its emoji
//!   are composited at its opacity. Strokes are composited per group of words of one opacity,
//!   each group the union of its outlines (so a still block keeps Task 19's single union).
//! - **Line boxes** follow their words: a line's background box moves by its words' offset
//!   when they all share it (bit for bit; otherwise it stays), and is drawn at the largest of
//!   its words' opacities (so it fades in with the first word and never jumps).
//! - **Scale** about the word box's centre (its line's vertical middle, its ink box's
//!   horizontal one, plus its offset): with [`Scaled::Quads`] a word whose scale is not 1 is
//!   left out of the block and drawn on its own at [`QUAD_OVERSAMPLE`] × the output scale at
//!   scale 1 (its stroke under its fill, at its colour and opacity), a [`WordQuad`] the
//!   compositor scales by [`WordQuad::placed`]; its line's box stays in the block. With
//!   [`Scaled::Inline`] its outlines are scaled into the block instead, and so they are in
//!   quads mode too when a quad would not keep the block's order ([`Clearance`]: its stroke
//!   over another word's fill, its fill under a later word's, a translucent stroke laid twice).

use fin_core::eval::WordPlan;
use fin_core::layout::TextLayout;

use crate::paint::unit;
use crate::{QUAD_OVERSAMPLE, Scaled, Size};

/// A word drawn as its own quad: its bitmap of `size` px (premultiplied RGBA8, tight) covers
/// `rect` (frame px `[x, y, width, height]`, the word at scale 1 with its offset), drawn at
/// `QUAD_OVERSAMPLE` × the block's output scale; it is shown scaled by the word's scale about
/// `centre` ([`WordQuad::placed`]). Its bitmap does not depend on the scale, so a cached block
/// serves every frame of a scale animation.
#[derive(Debug, Clone, PartialEq)]
pub struct WordQuad {
    /// The word's index in the plan.
    pub word: usize,
    pub rect: [f64; 4],
    /// Frame px of the word box's centre, its offset applied.
    pub centre: [f64; 2],
    pub size: Size,
    pub rgba8: Vec<u8>,
}

impl WordQuad {
    /// The frame-px rectangle `[x, y, width, height]` the quad is shown at for a word of
    /// `scale` (the plan's `WordPlan::scale`): `rect` scaled about `centre`.
    pub fn placed(&self, scale: f64) -> [f64; 4] {
        let [x, y, w, h] = self.rect;
        let [cx, cy] = self.centre;
        [
            cx + (x - cx) * scale,
            cy + (y - cy) * scale,
            w * scale,
            h * scale,
        ]
    }
}

/// One word's animation as the raster draws it, sanitised.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Motion {
    pub(crate) opacity: f32,
    pub(crate) offset: [f64; 2],
    pub(crate) scale: f64,
    /// Drawn as its own quad.
    pub(crate) quad: bool,
}

impl Motion {
    pub(crate) fn of(w: &WordPlan, scaled: Scaled) -> Motion {
        let scale = if w.scale.is_finite() && w.scale > 0.0 {
            w.scale
        } else {
            0.0
        };
        Motion {
            opacity: unit(w.opacity),
            offset: w.offset.map(|v| if v.is_finite() { v } else { 0.0 }),
            scale,
            quad: scaled == Scaled::Quads && scale > 0.0 && scale != 1.0,
        }
    }

    /// Whether any of the word is drawn.
    pub(crate) fn drawn(&self) -> bool {
        self.opacity > 0.0 && self.scale > 0.0
    }
}

/// A line's background box's animation: its words' common offset and largest opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LineMotion {
    pub(crate) opacity: f32,
    pub(crate) offset: [f64; 2],
}

/// Each line's [`LineMotion`] from its words' (`first_word..end_word`); a line without words
/// is still (opacity 1, no offset).
pub(crate) fn lines(layout: &TextLayout, words: &[Motion]) -> Vec<LineMotion> {
    layout
        .lines
        .iter()
        .map(|l| {
            let end = (l.end_word as usize).min(words.len());
            let ws = words.get(l.first_word as usize..end).unwrap_or(&[]);
            let Some(first) = ws.first() else {
                return LineMotion {
                    opacity: 1.0,
                    offset: [0.0; 2],
                };
            };
            let same = |a: [f64; 2], b: [f64; 2]| a.map(f64::to_bits) == b.map(f64::to_bits);
            let shared = ws.iter().all(|m| same(m.offset, first.offset));
            LineMotion {
                opacity: ws.iter().map(|m| m.opacity).fold(0.0, f32::max),
                offset: if shared { first.offset } else { [0.0; 2] },
            }
        })
        .collect()
}

/// Word `i`'s box centre in frame px, unanimated: its ink box's horizontal middle on its line's
/// vertical one, from the layout's origin `origin`.
pub(crate) fn box_centre(layout: &TextLayout, origin: [f64; 2], i: usize) -> [f64; 2] {
    let b = &layout.words[i];
    let (top, height) = layout
        .lines
        .get(b.line as usize)
        .map_or((0, 0), |l| (l.top, l.height));
    [
        origin[0] + (f64::from(b.x) + f64::from(b.width) / 2.0) / 64.0,
        origin[1] + (f64::from(top) + f64::from(height) / 2.0) / 64.0,
    ]
}

/// Where a [`Scaled::Quads`] raster's words lay ink, for the check that keeps plan Decision
/// 18's order: every stroke under every fill, fills in word order, a stroke laid once where
/// words of one opacity meet. Quads are composited over the finished block in word order, so
/// a quad drawn over another word (a block word, or an earlier quad) changes the picture where,
/// at its word's scale:
///
/// - its **stroke** meets the other's fill (the block keeps strokes under fills);
/// - its **fill** meets the fill of a word that comes **after** it (the block draws that one
///   on top); over an earlier word's fill it is drawn as the block draws it;
/// - its stroke meets the other's stroke at the **same opacity** while the stroke is
///   **translucent** (its alpha × the opacity below 1): the block lays that union once, a quad
///   lays it twice. An opaque stroke over itself, or over another opacity group's (which the
///   block composites one after the other too), draws the same.
///
/// The raster is drawn with quads only while none of this happens for any quad, padded by one
/// output px ([`Clearance::holds`]); otherwise the block is drawn [`Scaled::Inline`]. It is a
/// function of the raster's cache key except the quads' scales, so a cached quad entry keeps it
/// and checks it against each plan it serves (`cache`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Clearance {
    /// The block's words' ink.
    pub(crate) block: Vec<WordInk>,
    /// Each quad's ink at scale 1 (its offset applied) and the centre it is scaled about
    /// ([`WordQuad::placed`]'s), in word order.
    pub(crate) quads: Vec<(WordInk, [f64; 2])>,
    /// One output px, in frame px.
    pub(crate) pad: f64,
    /// The stroke's premultiplied alpha (0: none).
    pub(crate) stroke_alpha: f32,
}

/// Word `word`'s ink in frame px `[left, top, right, bottom]` (its strokes' box and its fill
/// pass's, `None` for none) and its opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WordInk {
    pub(crate) word: usize,
    pub(crate) stroke: Option<[f64; 4]>,
    pub(crate) fill: Option<[f64; 4]>,
    pub(crate) opacity: f32,
}

impl WordInk {
    /// Scaled by `s` about `c`.
    fn scaled(&self, s: f64, [cx, cy]: [f64; 2]) -> WordInk {
        let at = |[l, t, r, b]: [f64; 4]| {
            [
                cx + (l - cx) * s,
                cy + (t - cy) * s,
                cx + (r - cx) * s,
                cy + (b - cy) * s,
            ]
        };
        WordInk {
            stroke: self.stroke.map(at),
            fill: self.fill.map(at),
            ..*self
        }
    }
}

impl Clearance {
    /// Whether every quad, at the scale `words` give its word, keeps the block's order.
    pub(crate) fn holds(&self, words: &[WordPlan]) -> bool {
        let placed: Vec<WordInk> = self
            .quads
            .iter()
            .map(|&(ink, c)| {
                let w = words.get(ink.word);
                ink.scaled(w.map_or(1.0, |w| Motion::of(w, Scaled::Quads).scale), c)
            })
            .collect();
        let pad = self.pad;
        let meets = |a: Option<[f64; 4]>, b: Option<[f64; 4]>| {
            a.zip(b).is_some_and(|(a, b)| {
                a[0] - pad < b[2] && b[0] < a[2] + pad && a[1] - pad < b[3] && b[1] < a[3] + pad
            })
        };
        // Quad `q`, composited over `o`, draws what the block's order would not.
        let breaks = |q: &WordInk, o: &WordInk| {
            meets(q.stroke, o.fill)
                || (o.word > q.word && meets(q.fill, o.fill))
                || (q.opacity == o.opacity
                    && self.stroke_alpha * q.opacity < 1.0
                    && meets(q.stroke, o.stroke))
        };
        placed.iter().enumerate().all(|(n, q)| {
            !self.block.iter().any(|b| breaks(q, b)) && !placed[..n].iter().any(|o| breaks(q, o))
        })
    }

    /// The bytes it holds, for cache budgets.
    pub(crate) fn bytes(&self) -> usize {
        std::mem::size_of::<Clearance>()
            + self.block.capacity() * std::mem::size_of::<WordInk>()
            + self.quads.capacity() * std::mem::size_of::<(WordInk, [f64; 2])>()
    }
}

/// The output scale a quad is drawn at for a block at `scale`.
pub(crate) fn quad_scale(scale: f64) -> f64 {
    scale * QUAD_OVERSAMPLE
}

/// What of word `w`'s scale a raster's cache key holds: with [`Scaled::Quads`], nothing when
/// it is a quad (its bitmap does not depend on the scale), else the scale's bits.
pub(crate) fn scale_key(w: &WordPlan, scaled: Scaled) -> Option<u64> {
    (!Motion::of(w, scaled).quad).then(|| w.scale.to_bits())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fin_core::time::Rational;

    fn word(scale: f64, offset: [f64; 2], opacity: f64) -> WordPlan {
        let mut w = WordPlan::still("w".into(), Rational::zero(), Rational::zero(), false);
        w.scale = scale;
        w.offset = offset;
        w.opacity = opacity;
        w
    }

    #[test]
    fn motions_are_sanitised() {
        let m = Motion::of(
            &word(f64::NAN, [f64::NAN, 2.0], f64::INFINITY),
            Scaled::Quads,
        );
        assert_eq!(
            (m.scale, m.offset, m.opacity, m.quad),
            (0.0, [0.0, 2.0], 0.0, false)
        );
        assert!(!m.drawn());
        let m = Motion::of(&word(1.15, [0.0; 2], 0.5), Scaled::Quads);
        assert!(m.quad && m.drawn());
        assert!(!Motion::of(&word(1.15, [0.0; 2], 0.5), Scaled::Inline).quad);
        assert!(!Motion::of(&word(1.0, [0.0; 2], 1.0), Scaled::Quads).quad);
        assert_eq!(scale_key(&word(1.15, [0.0; 2], 1.0), Scaled::Quads), None);
        assert_eq!(
            scale_key(&word(1.15, [0.0; 2], 1.0), Scaled::Inline),
            Some(1.15f64.to_bits())
        );
    }

    #[test]
    fn placed_scales_about_the_centre() {
        let q = WordQuad {
            word: 0,
            rect: [10.0, 20.0, 30.0, 40.0],
            centre: [25.0, 40.0],
            size: Size {
                width: 60,
                height: 80,
            },
            rgba8: Vec::new(),
        };
        assert_eq!(q.placed(1.0), q.rect);
        assert_eq!(q.placed(2.0), [-5.0, 0.0, 60.0, 80.0]);
    }
}
