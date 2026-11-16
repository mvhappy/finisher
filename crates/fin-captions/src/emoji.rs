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
//! **Draw.** The PNG is decoded with `png` to 8-bit, premultiplied, scaled to
//! `round(source × size / strike ppem)` by area (down: the box filter, each destination pixel
//! the exact average of the source it covers, which is the box mip chain's result at any
//! ratio) or linearly (up), in `f32` in a fixed order, quantised to RGBA8, placed at the
//! pixel nearest its pen position, and composited over the word's fill. The image's own
//! colours are kept; only the word's visibility (its fill) gates it. A strike that does not
//! decode, or is past the limits, draws nothing: the glyph is skipped, never an error.
//!
//! **Limits.** The destination box is planned with the masks before anything is decoded
//! (`limits`; 4 B per pixel against the mask budget), and the source is at most
//! [`MAX_SOURCE_SIDE`] px a side, so a decode holds at most 1 MiB of samples, 4 MiB as `f32`,
//! and one intermediate of at most the smaller of `tw × sh` and `sw × th` pixels (16 B each,
//! ≤ 23 MiB under the raster's limits).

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
    /// The strike's pixels per em.
    ppem: f32,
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
                ppem: g.ppem_y,
                bearing_x: g.inner_bearing_x,
                bearing_y: g.inner_bearing_y,
            },
            _ => return Some(Found::Unusable),
        };
        let usable = g.placement_origin == Origin::TopLeft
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

/// An emoji planned: its PNG and its destination box in absolute output px.
pub(crate) struct Planned<'a> {
    png: &'a [u8],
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
    let s = ppem / f64::from(strike.ppem);
    let left = (x + f64::from(strike.bearing_x) * s + 0.5).floor();
    let top = (y - f64::from(strike.bearing_y) * s + 0.5).floor();
    let width = (f64::from(strike.width) * s + 0.5).floor().max(1.0);
    let height = (f64::from(strike.height) * s + 0.5).floor().max(1.0);
    // 4 bytes a pixel, where a mask is 1 and the planned box is checked before it is cast.
    plan.add_weighted("emoji", [left, top, left + width, top + height], 4.0)?;
    Ok(Planned {
        png: strike.png,
        left: left as i32,
        top: top as i32,
        width: width as u32,
        height: height as u32,
    })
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
    /// The decoded, scaled image; `None` when the PNG does not decode (as its header said).
    pub(crate) fn render(&self) -> Option<Image> {
        let (src, sw, sh) = decode(self.png)?;
        let rgba8 = resample(&src, (sw, sh), (self.width, self.height));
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
fn decode(png: &[u8]) -> Option<(Vec<f32>, u32, u32)> {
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
    let mut px = Vec::with_capacity(w as usize * h as usize * 4);
    for p in rows.chunks_exact(channels) {
        let (rgb, a) = match channels {
            1 => ([p[0]; 3], 255),
            2 => ([p[0]; 3], p[1]),
            3 => ([p[0], p[1], p[2]], 255),
            _ => ([p[0], p[1], p[2]], p[3]),
        };
        let a = f32::from(a);
        px.extend(rgb.map(|c| f32::from(c) * a / 255.0));
        px.push(a);
    }
    (px.len() == w as usize * h as usize * 4).then_some((px, w, h))
}

/// Source index `j` of a destination pixel and its weight.
type Taps = Vec<(usize, f32)>;

/// For each of `dst` pixels, the `src` pixels it takes and their weights (summing to 1), in
/// order: by area when shrinking or keeping the size (integer edges, so the weights are exact
/// ratios), linearly between pixel centres when growing.
fn taps(src: u32, dst: u32) -> Vec<Taps> {
    let (n, m) = (u64::from(src), u64::from(dst));
    (0..m)
        .map(|i| {
            if m <= n {
                // Destination `i` spans [i·n, (i+1)·n) in units of 1/m source px.
                let (a, b) = (i * n, (i + 1) * n);
                (a / m..=(b - 1) / m)
                    .map(|j| {
                        let overlap = b.min((j + 1) * m) - a.max(j * m);
                        (j as usize, overlap as f32 / n as f32)
                    })
                    .collect()
            } else {
                // The source coordinate of the centre is ((2i+1)·n − m) / 2m.
                let num = ((2 * i + 1) * n).saturating_sub(m);
                let j0 = (num / (2 * m)).min(n - 1);
                let t = (num - j0 * 2 * m) as f32 / (2 * m) as f32;
                let j1 = (j0 + 1).min(n - 1);
                if t <= 0.0 || j1 == j0 {
                    vec![(j0 as usize, 1.0)]
                } else {
                    vec![(j0 as usize, 1.0 - t), (j1 as usize, t)]
                }
            }
        })
        .collect()
}

/// One pass of `src` (`w × h` px, 4 channels) along `x` (columns) or `y` (rows): each output
/// pixel the weighted sum of its taps, accumulated in tap order.
fn pass(src: &[f32], (w, h): (usize, usize), taps: &[Taps], along_x: bool) -> Vec<f32> {
    let (ow, oh) = if along_x {
        (taps.len(), h)
    } else {
        (w, taps.len())
    };
    let mut out = vec![0.0f32; ow * oh * 4];
    for y in 0..oh {
        for x in 0..ow {
            let mut acc = [0.0f32; 4];
            for &(j, wt) in &taps[if along_x { x } else { y }] {
                let at = if along_x { y * w + j } else { j * w + x } * 4;
                for (a, s) in acc.iter_mut().zip(&src[at..at + 4]) {
                    *a += s * wt;
                }
            }
            out[(y * ow + x) * 4..][..4].copy_from_slice(&acc);
        }
    }
    out
}

/// `src` (`sw × sh`) scaled to `dw × dh` as premultiplied RGBA8, `round(v)`, colour never
/// above alpha. The axis that makes the smaller intermediate goes first.
fn resample(src: &[f32], (sw, sh): (u32, u32), (dw, dh): (u32, u32)) -> Vec<u8> {
    let (tx, ty) = (taps(sw, dw), taps(sh, dh));
    let dims = (sw as usize, sh as usize);
    let horizontal_first = u64::from(dw) * u64::from(sh) <= u64::from(sw) * u64::from(dh);
    let (mid, mid_dims) = if horizontal_first {
        (pass(src, dims, &tx, true), (dw as usize, sh as usize))
    } else {
        (pass(src, dims, &ty, false), (sw as usize, dh as usize))
    };
    // The second pass is quantised as it goes: no `f32` image of the destination.
    let (second, along_x) = if horizontal_first {
        (&ty, false)
    } else {
        (&tx, true)
    };
    let (ow, oh) = (dw as usize, dh as usize);
    let mut out = vec![0u8; ow * oh * 4];
    for y in 0..oh {
        for x in 0..ow {
            let mut acc = [0.0f32; 4];
            for &(j, wt) in &second[if along_x { x } else { y }] {
                let at = if along_x {
                    y * mid_dims.0 + j
                } else {
                    j * mid_dims.0 + x
                } * 4;
                for (a, s) in acc.iter_mut().zip(&mid[at..at + 4]) {
                    *a += s * wt;
                }
            }
            let q = |v: f32| (v.clamp(0.0, 255.0) + 0.5) as u32 as u8;
            let a = q(acc[3]);
            out[(y * ow + x) * 4..][..4].copy_from_slice(&[
                q(acc[0]).min(a),
                q(acc[1]).min(a),
                q(acc[2]).min(a),
                a,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_are_exact_ratios() {
        // 8 → 4: each destination pixel is two source pixels at half weight.
        assert_eq!(taps(8, 4)[1], vec![(2, 0.5), (3, 0.5)]);
        // 3 → 2: a destination pixel spans 1.5 source pixels: 2/3 + 1/3 of the middle one.
        let t = taps(3, 2);
        assert_eq!(t[0], vec![(0, 2.0 / 3.0), (1, 1.0 / 3.0)]);
        assert_eq!(t[1], vec![(1, 1.0 / 3.0), (2, 2.0 / 3.0)]);
        // 1 → 4: one pixel, every tap on it.
        assert!(taps(1, 4).iter().all(|t| t == &vec![(0, 1.0)]));
        // 2 → 4: centres at −¼ (clamped), ¼, ¾, 1¼ (clamped).
        let t = taps(2, 4);
        assert_eq!(t[0], vec![(0, 1.0)]);
        assert_eq!(t[1], vec![(0, 0.75), (1, 0.25)]);
        assert_eq!(t[3], vec![(1, 1.0)]);
        for (s, d) in [(136, 48), (136, 300), (7, 13), (128, 1)] {
            for t in taps(s, d) {
                let sum: f32 = t.iter().map(|&(_, w)| w).sum();
                assert!((sum - 1.0).abs() < 1e-5, "{s}→{d}: {sum}");
            }
        }
    }
}
