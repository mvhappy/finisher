//! Bitmap colour emoji (plan 6D Task 21, spec §11.4): a glyph a font carries as a `CBDT`
//! strike (`CBLC` index, PNG images: the catalog's Noto Color Emoji bitmap build) is drawn as
//! that image, scaled to the glyph's size, instead of its outline.
//!
//! **Lookup.** `skrifa` (swash's own font reader) finds the strike: the exact `ppem` the glyph
//! is drawn at, else the nearest larger, else the nearest smaller. swash's `scale_color_bitmap`
//! is not used: it sizes its buffer from the PNG header's own claim before decoding, so a font
//! can ask it for gigabytes; here the header is read first and checked ([`MAX_SOURCE_SIDE`]).
//! Only `CBDT` PNG strikes are drawn: `sbix`, `EBDT` and uncompressed or alpha-only strikes
//! are not (a glyph with such a bitmap draws nothing), and a font with no strike for a glyph
//! (COLR-only fonts, ordinary text) is drawn from its outline as always.
//!
//! **Draw.** The PNG is decoded with `png` to 8-bit, premultiplied (so transparent texels
//! never darken an edge), and scaled to `round(width × size / ppem_x) × round(height × size /
//! ppem_y)` (a strike's two ppems scale their own axes) by the **box mip chain of spec §5.1**,
//! as the compositor's reference does it (`fin-compositor::reference::mipchain`, mirrored here
//! because `fin-captions` links no compositor): levels of exact 2×2 averages (`⌈w/2⌉ × ⌈h/2⌉`,
//! an odd last row or column averaged with itself, down to 1×1), the explicit level
//! `L = max(0, log2(1/s))` for `s` the smaller axis scale in output px per source px (`libm`),
//! and each destination pixel centre sampled bilinearly (texel centres at `(i + ½)/n`, clamped
//! to the edge) in levels `⌊L⌋` and `⌈L⌉`, mixed by the fraction of `L`. Magnification is
//! the same sampling at level 0. All `f32`, in a fixed order, quantised to RGBA8 and placed at
//! the pixel nearest its pen position, then composited over the word's fill. The image's own
//! colours are kept; only the word's visibility (its fill) gates it. A strike that does not
//! decode, or is past the limits, draws nothing: the glyph is skipped, never an error.
//!
//! **Limits.** The destination box is planned with the masks before anything is decoded
//! (`limits`; 4 B per pixel against the mask budget), and the source is at most
//! [`MAX_SOURCE_SIDE`] px a side, so a decode holds at most 1 MiB of samples and the chain
//! 5.4 MiB as `f32` (no intermediate image: each destination pixel samples the chain). Only
//! the bytes the PNG header implies are inflated, whatever the stream holds.

use std::io::Cursor;

use fin_core::CoreError;
use skrifa::bitmap::{BitmapData, BitmapFormat, BitmapStrikes, Origin};
use skrifa::instance::Size as PpemSize;

use crate::limits::Plan;

/// The largest PNG a strike may hold, on a side, in px (Noto Color Emoji's is 136 × 128).
pub(crate) const MAX_SOURCE_SIDE: u32 = 512;

/// What a font's `CBDT` strikes hold for a glyph.
pub(crate) enum Found<'a> {
    /// A PNG strike image, to be drawn.
    Image(Strike<'a>),
    /// A bitmap that cannot be drawn (not a PNG, an unreadable or oversized header): the glyph
    /// is skipped.
    Unusable,
}

/// A glyph's PNG and where it sits at its strike's size.
pub(crate) struct Strike<'a> {
    png: &'a [u8],
    /// The PNG header's size, in strike px.
    width: u32,
    height: u32,
    /// The strike's pixels per em, across and down.
    ppem_x: f32,
    ppem_y: f32,
    /// The bitmap's left edge from the pen, and its top above the baseline, in strike px.
    bearing_x: f32,
    bearing_y: f32,
}

/// A font face's `CBDT` strikes.
pub(crate) struct Strikes<'a>(BitmapStrikes<'a>);

impl<'a> Strikes<'a> {
    /// `face` of `data`'s `CBDT` strikes; `None` for a font without them.
    pub(crate) fn new(data: &'a [u8], face: u32) -> Option<Strikes<'a>> {
        let font = skrifa::FontRef::from_index(data, face).ok()?;
        BitmapStrikes::with_format(&font, BitmapFormat::Cbdt).map(Strikes)
    }

    /// The bitmap of glyph `id` drawn at `ppem` px per em; `None` when no strike has one.
    pub(crate) fn find(&self, id: u16, ppem: f32) -> Option<Found<'a>> {
        let g = self.0.glyph_for_size(PpemSize::new(ppem), id.into())?;
        let BitmapData::Png(png) = g.data else {
            return Some(Found::Unusable);
        };
        let side = |v: u32| (1..=MAX_SOURCE_SIDE).contains(&v);
        let strike = match header(png) {
            Some((width, height)) if side(width) && side(height) => Strike {
                png,
                width,
                height,
                ppem_x: g.ppem_x,
                ppem_y: g.ppem_y,
                bearing_x: g.inner_bearing_x,
                bearing_y: g.inner_bearing_y,
            },
            _ => return Some(Found::Unusable),
        };
        let usable = g.placement_origin == Origin::TopLeft
            && g.ppem_x > 0.0
            && g.ppem_y > 0.0
            && strike.bearing_x.is_finite()
            && strike.bearing_y.is_finite();
        Some(if usable {
            Found::Image(strike)
        } else {
            Found::Unusable
        })
    }
}

/// The PNG's `(width, height)` from its header, without decoding any image data.
fn header(png: &[u8]) -> Option<(u32, u32)> {
    let mut d = png::Decoder::new(Cursor::new(png));
    let info = d.read_header_info().ok()?;
    Some((info.width, info.height))
}

/// What an emoji is drawn from.
enum Source<'a> {
    /// A `CBDT` strike's PNG, scaled to the box.
    Png(&'a [u8]),
    /// A `COLR` glyph painted into the box (`colr`).
    Colr(Box<crate::colr::Glyph<'a>>),
}

/// An emoji planned: what it is drawn from and its destination box in absolute output px.
pub(crate) struct Planned<'a> {
    source: Source<'a>,
    left: i32,
    top: i32,
    width: u32,
    height: u32,
}

/// `strike` for a glyph with its pen at `(x, y)` (baseline, absolute output px) drawn at
/// `ppem` px per em, its box planned in `plan`.
pub(crate) fn place<'a>(
    strike: &Strike<'a>,
    x: f64,
    y: f64,
    ppem: f64,
    plan: &mut Plan,
) -> Result<Planned<'a>, CoreError> {
    let (sx, sy) = (
        ppem / f64::from(strike.ppem_x),
        ppem / f64::from(strike.ppem_y),
    );
    let left = (x + f64::from(strike.bearing_x) * sx + 0.5).floor();
    let top = (y - f64::from(strike.bearing_y) * sy + 0.5).floor();
    let width = (f64::from(strike.width) * sx + 0.5).floor().max(1.0);
    let height = (f64::from(strike.height) * sy + 0.5).floor().max(1.0);
    // 4 bytes a pixel, where a mask is 1 and the planned box is checked before it is cast.
    plan.add_weighted("emoji", [left, top, left + width, top + height], 4.0)?;
    Ok(Planned {
        source: Source::Png(strike.png),
        left: left as i32,
        top: top as i32,
        width: width as u32,
        height: height as u32,
    })
}

/// `glyph` (a `COLR` glyph with a box) planned in `plan` like a strike's image (4 B a pixel);
/// `None` when it paints nothing.
pub(crate) fn place_colr<'a>(
    mut glyph: crate::colr::Glyph<'a>,
    plan: &mut Plan,
    budget: &std::cell::Cell<f64>,
) -> Result<Option<Planned<'a>>, CoreError> {
    let Some([left, top, right, bottom]) = glyph.rect else {
        return Ok(None);
    };
    // Its box is planned first (past the raster limits the caption fails, as for a bitmap),
    // then its painting's work is taken from the caption's budget (past it: nothing drawn).
    plan.add_weighted("emoji", [left, top, right, bottom], 4.0)?;
    if !glyph.charge(budget) {
        return Ok(None);
    }
    Ok(Some(Planned {
        left: left as i32,
        top: top as i32,
        width: (right - left) as u32,
        height: (bottom - top) as u32,
        source: Source::Colr(Box::new(glyph)),
    }))
}

/// A drawn emoji: premultiplied RGBA8 at an absolute output-px position.
pub(crate) struct Image {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba8: Vec<u8>,
}

impl Image {
    pub(crate) fn rect(&self) -> [i32; 4] {
        [
            self.left,
            self.top,
            self.left + self.width as i32,
            self.top + self.height as i32,
        ]
    }
}

impl Planned<'_> {
    /// The pixel box it is drawn into, `[left, top, right, bottom]`.
    pub(crate) fn rect(&self) -> [i32; 4] {
        [
            self.left,
            self.top,
            self.left + self.width as i32,
            self.top + self.height as i32,
        ]
    }

    /// The decoded, scaled image (or the painted `COLR` glyph); `None` when the PNG does not
    /// decode (as its header said) or the glyph paints nothing.
    pub(crate) fn render(&self) -> Option<Image> {
        let png = match &self.source {
            Source::Png(png) => png,
            Source::Colr(g) => return g.render(),
        };
        let (src, sw, sh) = decode(png)?;
        let rgba8 = resample(src, (sw, sh), (self.width, self.height));
        Some(Image {
            left: self.left,
            top: self.top,
            width: self.width,
            height: self.height,
            rgba8,
        })
    }
}

/// `png` premultiplied: `[r, g, b, a]` 0…255 as `f32`, `width × height` px; `None` for any
/// decoding error or a size the header did not promise.
fn decode(png: &[u8]) -> Option<(Vec<[f32; 4]>, u32, u32)> {
    let limits = png::Limits {
        bytes: 4 * MAX_SOURCE_SIDE as usize * MAX_SOURCE_SIDE as usize,
    };
    let mut d = png::Decoder::new_with_limits(Cursor::new(png), limits);
    d.set_transformations(png::Transformations::normalize_to_color8());
    let (w, h) = {
        let info = d.read_header_info().ok()?;
        (info.width, info.height)
    };
    if !(1..=MAX_SOURCE_SIDE).contains(&w) || !(1..=MAX_SOURCE_SIDE).contains(&h) {
        return None;
    }
    let mut reader = d.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let out = reader.next_frame(&mut buf).ok()?;
    if (out.width, out.height) != (w, h) || out.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let channels = match out.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let rows = &buf[..out.buffer_size()];
    let mut px = Vec::with_capacity(w as usize * h as usize);
    for p in rows.chunks_exact(channels) {
        let (rgb, a) = match channels {
            1 => ([p[0]; 3], 255),
            2 => ([p[0]; 3], p[1]),
            3 => ([p[0], p[1], p[2]], 255),
            _ => ([p[0], p[1], p[2]], p[3]),
        };
        let a = f32::from(a);
        let [r, g, b] = rgb.map(|c| f32::from(c) * a / 255.0);
        px.push([r, g, b, a]);
    }
    (px.len() == w as usize * h as usize).then_some((px, w, h))
}

/// A premultiplied RGBA `f32` image (0…255 per channel): a level of the mip chain.
struct Level {
    width: usize,
    height: usize,
    px: Vec<[f32; 4]>,
}

impl Level {
    fn get(&self, x: isize, y: isize) -> [f32; 4] {
        let x = x.clamp(0, self.width as isize - 1) as usize;
        let y = y.clamp(0, self.height as isize - 1) as usize;
        self.px[y * self.width + x]
    }

    /// Bilinear at normalised `(u, v)`: texel centres at `(i + ½) / width`, clamped to edge.
    fn sample(&self, u: f64, v: f64) -> [f32; 4] {
        let x = (u * self.width as f64 - 0.5) as f32;
        let y = (v * self.height as f64 - 0.5) as f32;
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let (xi, yi) = (x0 as isize, y0 as isize);
        let (a, b) = (self.get(xi, yi), self.get(xi + 1, yi));
        let (c, d) = (self.get(xi, yi + 1), self.get(xi + 1, yi + 1));
        let mut out = [0.0; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bottom = c[k] + (d[k] - c[k]) * tx;
            out[k] = top + (bottom - top) * ty;
        }
        out
    }

    /// The next level: `⌈w/2⌉ × ⌈h/2⌉`, each texel the mean of its 2×2 block.
    fn half(&self) -> Level {
        let (w, h) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            let (y0, y1) = (2 * y, (2 * y + 1).min(self.height - 1));
            for x in 0..w {
                let (x0, x1) = (2 * x, (2 * x + 1).min(self.width - 1));
                let (a, b) = (self.px[y0 * self.width + x0], self.px[y0 * self.width + x1]);
                let (c, d) = (self.px[y1 * self.width + x0], self.px[y1 * self.width + x1]);
                px.push([0, 1, 2, 3].map(|k| ((a[k] + b[k]) + (c[k] + d[k])) * 0.25));
            }
        }
        Level {
            width: w,
            height: h,
            px,
        }
    }
}

/// `src` (`sw × sh`) at `(dw, dh)` as premultiplied RGBA8: the explicit-level box mip sampling
/// of the module docs; `round(v)`, colour never above alpha.
fn resample(src: Vec<[f32; 4]>, (sw, sh): (u32, u32), (dw, dh): (u32, u32)) -> Vec<u8> {
    let s = (f64::from(dw) / f64::from(sw)).min(f64::from(dh) / f64::from(sh));
    let level = if s.is_finite() && s > 0.0 {
        libm::log2(1.0 / s).max(0.0)
    } else {
        0.0
    };
    let mut chain = vec![Level {
        width: sw as usize,
        height: sh as usize,
        px: src,
    }];
    while chain.len() <= level.ceil() as usize {
        let last = chain.last().expect("level 0");
        if last.width == 1 && last.height == 1 {
            break;
        }
        let next = last.half();
        chain.push(next);
    }
    let lo = (level.floor() as usize).min(chain.len() - 1);
    let hi = (level.ceil() as usize).min(chain.len() - 1);
    let t = (level - level.floor()) as f32;
    let q = |v: f32| (v.clamp(0.0, 255.0) + 0.5) as u32 as u8;
    let mut out = Vec::with_capacity(dw as usize * dh as usize * 4);
    for y in 0..dh {
        let v = (f64::from(y) + 0.5) / f64::from(dh);
        for x in 0..dw {
            let u = (f64::from(x) + 0.5) / f64::from(dw);
            let a = chain[lo].sample(u, v);
            let p = if hi == lo {
                a
            } else {
                let b = chain[hi].sample(u, v);
                [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * t)
            };
            let alpha = q(p[3]);
            out.extend([
                q(p[0]).min(alpha),
                q(p[1]).min(alpha),
                q(p[2]).min(alpha),
                alpha,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(w: usize, h: usize, v: &[f32]) -> Level {
        Level {
            width: w,
            height: h,
            px: v.iter().map(|&g| [g, g, g, 255.0]).collect(),
        }
    }

    /// An odd last column or row is averaged with itself, and the chain's sizes round up.
    #[test]
    fn half_rounds_up_and_repeats_the_edge() {
        let l = grey(3, 3, &[0., 4., 8., 12., 16., 20., 24., 28., 32.]);
        let h = l.half();
        assert_eq!((h.width, h.height), (2, 2));
        let v: Vec<f32> = h.px.iter().map(|p| p[0]).collect();
        // [(0+4+12+16)/4, (8+8+20+20)/4, (24+28+24+28)/4, (32+32+32+32)/4]
        assert_eq!(v, [8.0, 14.0, 26.0, 32.0]);
    }

    /// Sampling at texel centres returns the texels; between them, the mean; off the edge,
    /// the edge.
    #[test]
    fn bilinear_clamps_to_the_edge() {
        let l = grey(2, 1, &[0.0, 100.0]);
        assert_eq!(l.sample(0.25, 0.5)[0], 0.0);
        assert_eq!(l.sample(0.75, 0.5)[0], 100.0);
        assert_eq!(l.sample(0.5, 0.5)[0], 50.0);
        assert_eq!(l.sample(0.0, 0.5)[0], 0.0);
        assert_eq!(l.sample(1.0, 0.5)[0], 100.0);
    }

    /// Same size is the identity; a halving is the 2×2 mean exactly (level 1 at its centres).
    #[test]
    fn identity_and_halving() {
        let px: Vec<[f32; 4]> = (0..16).map(|i| [i as f32, 0.0, 0.0, 255.0]).collect();
        let same = resample(px.clone(), (4, 4), (4, 4));
        assert!(
            same.chunks(4)
                .enumerate()
                .all(|(i, p)| p == [i as u8, 0, 0, 255])
        );
        let half = resample(px, (4, 4), (2, 2));
        // The mean of 0,1,4,5 is 2.5 → 3; of 2,3,6,7 4.5 → 5; of 8,9,12,13 10.5 → 11.
        assert_eq!(half[0], 3);
        assert_eq!(half[4], 5);
        assert_eq!(half[8], 11);
    }
}
