//! Colours and compositing: the paint's sRGB 0…1 colours as premultiplied `f32`, coverage
//! planes (the union of 8-bit masks, for a word drawn from several faces), source-over onto the block's accumulation, and the final
//! RGBA8 quantisation. Fixed order, scalar `f32`, no fused operations (spec §13.4).

use fin_core::eval::{CaptionPaint, WordPlan};

use crate::raster::Mask;

/// A colour channel or alpha in 0…1: a non-finite value is 0.
pub(crate) fn unit(v: f64) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

/// A length in px: a non-finite or negative value is 0.
pub(crate) fn length(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// Straight sRGB `[r, g, b, a]` (0…1) as premultiplied `f32`, each channel clamped first.
pub(crate) fn premultiply(c: [f64; 4]) -> [f32; 4] {
    let a = unit(c[3]);
    [unit(c[0]) * a, unit(c[1]) * a, unit(c[2]) * a, a]
}

/// A premultiplied colour at `opacity` (0…1): every channel times it (exact at 1).
pub(crate) fn fade(c: [f32; 4], opacity: f32) -> [f32; 4] {
    c.map(|v| v * opacity)
}

/// A word's fill (plan 6D Decision 19, `WordPlan` docs): its animation's colour, else the
/// highlight while it is spoken, else the paint's colour.
pub(crate) fn word_colour(paint: &CaptionPaint, word: &WordPlan) -> [f64; 4] {
    if let Some(c) = word.color {
        return c;
    }
    match (word.active, paint.highlight) {
        (true, Some(h)) => h,
        _ => paint.color,
    }
}

/// A coverage plane over a pixel rectangle of the block (output px, absolute): the union of
/// the masks added to it, `u ← u + c·(1 − u)` with `c` = mask / 255, in the order added.
pub(crate) struct Plane {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    cover: Vec<f32>,
}

impl Plane {
    /// The union of `masks` over their bounding rectangle; `None` when they cover nothing.
    pub(crate) fn union<'a>(masks: impl IntoIterator<Item = &'a Mask> + Clone) -> Option<Plane> {
        let mut bounds: Option<[i32; 4]> = None;
        for m in masks.clone() {
            if m.is_empty() {
                continue;
            }
            let [l, t, r, b] = bounds.get_or_insert([m.left, m.top, m.right(), m.bottom()]);
            *l = (*l).min(m.left);
            *t = (*t).min(m.top);
            *r = (*r).max(m.right());
            *b = (*b).max(m.bottom());
        }
        let [left, top, right, bottom] = bounds?;
        let (width, height) = ((right - left) as usize, (bottom - top) as usize);
        let mut plane = Plane {
            left,
            top,
            width,
            height,
            cover: vec![0.0; width * height],
        };
        for m in masks {
            if !m.is_empty() {
                plane.add(m);
            }
        }
        Some(plane)
    }

    /// Adds `mask` (inside the plane) to the union.
    fn add(&mut self, mask: &Mask) {
        let dx = (mask.left - self.left) as usize;
        let dy = (mask.top - self.top) as usize;
        let w = mask.width as usize;
        for y in 0..mask.height as usize {
            let row = &mask.data[y * w..(y + 1) * w];
            let at = (dy + y) * self.width + dx;
            for (u, &m) in self.cover[at..at + w].iter_mut().zip(row) {
                if m != 0 {
                    let c = f32::from(m) / 255.0;
                    *u += c * (1.0 - *u);
                }
            }
        }
    }
}

/// The block's premultiplied accumulation over its pixel rectangle (output px, absolute),
/// transparent at first.
pub(crate) struct Accum {
    left: i32,
    top: i32,
    width: usize,
    px: Vec<[f32; 4]>,
}

impl Accum {
    pub(crate) fn new(left: i32, top: i32, width: usize, height: usize) -> Accum {
        Accum {
            left,
            top,
            width,
            px: vec![[0.0; 4]; width * height],
        }
    }

    /// Source-over of `colour` (premultiplied) through `plane`'s coverage.
    pub(crate) fn composite(&mut self, plane: &Plane, colour: [f32; 4]) {
        let (w, cover) = (plane.width, &plane.cover);
        self.over(plane.left, plane.top, w, plane.height, colour, |i| cover[i]);
    }

    /// Source-over of `colour` (premultiplied) through `mask`'s coverage (`m / 255`).
    pub(crate) fn composite_mask(&mut self, mask: &Mask, colour: [f32; 4]) {
        let data = &mask.data;
        let (w, h) = (mask.width as usize, mask.height as usize);
        self.over(mask.left, mask.top, w, h, colour, |i| {
            f32::from(data[i]) / 255.0
        });
    }

    /// Source-over of a premultiplied RGBA8 image (`width × height`, inside the accumulation)
    /// at `(left, top)` at `opacity` `o`: `d ← s·o + d·(1 − α·o)` per channel (at 1, exactly
    /// `s + d·(1 − α)`).
    pub(crate) fn composite_image(
        &mut self,
        (left, top): (i32, i32),
        (width, height): (usize, usize),
        rgba8: &[u8],
        opacity: f32,
    ) {
        let dx = (left - self.left) as usize;
        let dy = (top - self.top) as usize;
        for y in 0..height {
            let at = (dy + y) * self.width + dx;
            let row = &rgba8[y * width * 4..(y + 1) * width * 4];
            for (d, s) in self.px[at..at + width]
                .iter_mut()
                .zip(row.as_chunks::<4>().0)
            {
                if s[3] == 0 {
                    continue;
                }
                let c = |i: usize| f32::from(s[i]) / 255.0 * opacity;
                let keep = 1.0 - c(3);
                *d = [
                    c(0) + d[0] * keep,
                    c(1) + d[1] * keep,
                    c(2) + d[2] * keep,
                    c(3) + d[3] * keep,
                ];
            }
        }
    }

    /// Source-over of `colour` through the coverage `k = cover(y·width + x)` of the
    /// `width × height` rectangle at `(left, top)` (inside the accumulation):
    /// `d ← c·k + d·(1 − α·k)` per channel.
    fn over(
        &mut self,
        left: i32,
        top: i32,
        width: usize,
        height: usize,
        colour: [f32; 4],
        cover: impl Fn(usize) -> f32,
    ) {
        if colour[3] <= 0.0 {
            return;
        }
        let dx = (left - self.left) as usize;
        let dy = (top - self.top) as usize;
        for y in 0..height {
            let at = (dy + y) * self.width + dx;
            for (x, d) in self.px[at..at + width].iter_mut().enumerate() {
                let k = cover(y * width + x);
                if k <= 0.0 {
                    continue;
                }
                let keep = 1.0 - colour[3] * k;
                *d = [
                    colour[0] * k + d[0] * keep,
                    colour[1] * k + d[1] * keep,
                    colour[2] * k + d[2] * keep,
                    colour[3] * k + d[3] * keep,
                ];
            }
        }
    }

    /// The RGBA8 bytes: each channel `round(v × 255)` clamped to 0…255, colour bytes never
    /// above alpha (so the bytes stay premultiplied whatever the `f32` rounding did).
    /// A pixel never composited stays all zero (alpha 0 means nothing was drawn there: a
    /// colour of alpha 0 is never composited).
    pub(crate) fn quantise(&self) -> Vec<u8> {
        fn q(v: f32) -> u8 {
            // Every input was clamped, so `v` is finite; 0.5…255.5 after the scale.
            (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32 as u8
        }
        let mut out = vec![0u8; self.px.len() * 4];
        for (o, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(&self.px) {
            if p[3] <= 0.0 {
                continue;
            }
            let a = q(p[3]);
            *o = [q(p[0]).min(a), q(p[1]).min(a), q(p[2]).min(a), a];
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_clamp_and_premultiply() {
        assert_eq!(premultiply([1.0, 0.5, 0.0, 0.5]), [0.5, 0.25, 0.0, 0.5]);
        assert_eq!(
            premultiply([f64::NAN, 2.0, -1.0, 1.0]),
            [0.0, 1.0, 0.0, 1.0]
        );
        assert_eq!(premultiply([1.0, 1.0, 1.0, f64::NAN]), [0.0; 4]);
        assert_eq!(length(f64::NAN), 0.0);
        assert_eq!(length(-3.0), 0.0);
        assert_eq!(length(2.5), 2.5);
    }

    #[test]
    fn union_never_doubles_coverage() {
        let half = Mask::test(0, 0, 2, 1, vec![128, 255]);
        let other = Mask::test(1, 0, 2, 1, vec![255, 128]);
        let plane = Plane::union([&half, &other]).unwrap();
        assert_eq!((plane.left, plane.width, plane.height), (0, 3, 1));
        let c = 128.0 / 255.0;
        assert_eq!(plane.cover, vec![c, 1.0, c]);
        let mut acc = Accum::new(0, 0, 3, 1);
        acc.composite(&plane, premultiply([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(
            acc.quantise(),
            vec![128, 0, 0, 128, 255, 0, 0, 255, 128, 0, 0, 128]
        );
    }
}
