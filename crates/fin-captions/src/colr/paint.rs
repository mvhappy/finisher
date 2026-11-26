//! The raster painter of a `COLR` glyph (module docs of [`super`], "Painting").

use skrifa::color::{CompositeMode, Extend};
use skrifa::instance::Location;
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId};
use zeno::{Command, Fill, Scratch, Style};

use super::blend::composite;
use super::walk::{Brush, Canvas, Stop};
use super::{Affine, MAX_SCRATCH, box_path, outline};

/// The most work one caption's `COLR` glyphs may do together, in weighted pixels: the sum,
/// over their fills, clips and layers, of the pixels each touches (a fill or clip its box, a
/// layer the image) times the weight of its kind. The bounds pass reckons each glyph's before
/// anything is painted; the caption's glyphs are charged in order at rest, and one past what
/// is left draws nothing in any frame. A unit is about 3–7 ns in release, so a caption's emoji
/// paint in about half a second at worst whatever its fonts ask (a word drawn as a quad, at
/// 2×, up to 4× that, once: its bitmap serves every frame; a word grown inline is drawn again
/// each frame at its scale², so ×1.32 a frame for a 1.15 pop); real emoji cost less (Noto Color
/// Emoji about 1–3 ns a unit), and this fits ~200 typical Noto emoji at 200 px (spec 6 §11.4).
pub(crate) const MAX_WORK: f64 = (80 << 20) as f64;

/// What one pixel of each kind of work weighs in [`MAX_WORK`]'s units: about its release cost
/// relative to the cheapest (a solid fill or a clip mask, about 4–6 ns a pixel), measured with
/// `fin-testfonts`' `test_colr_work` (spec 6 §11.4).
pub(crate) const W_SOLID: f64 = 1.0;
pub(crate) const W_CLIP: f64 = 1.0;
/// A layer: its push, and its pop composited over the image.
pub(crate) const W_LAYER: f64 = 2.0;
pub(crate) const W_LINEAR: f64 = 10.0;
pub(crate) const W_RADIAL: f64 = 12.0;
pub(crate) const W_SWEEP: f64 = 10.0;

/// The weight of a pixel of `brush`.
pub(crate) fn weight(brush: &Brush) -> f64 {
    match brush {
        Brush::Solid { .. } => W_SOLID,
        Brush::Linear { .. } => W_LINEAR,
        Brush::Radial { .. } => W_RADIAL,
        Brush::Sweep { .. } => W_SWEEP,
    }
}
/// The most outline points one glyph's clips may decode (each clip glyph's outline counts).
pub(crate) const MAX_POINTS: usize = 1 << 18;
/// The largest a clip path's coordinate may be, in px from the image (zeno's fixed point
/// holds far more; a path past it is a glyph scaled out of all proportion: refused).
pub(crate) const MAX_COORD: f32 = (1 << 20) as f32;

/// The raster painter (module docs, "Painting").
pub(super) struct Painter<'a, 'l> {
    pub(super) font: FontRef<'a>,
    pub(super) location: &'l Location,
    pub(super) palette: &'l [[f32; 4]],
    pub(super) foreground: [f32; 4],
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) transforms: Vec<Affine>,
    /// Open clips: coverage (0…1) over its pixel box `[x0, y0, x1, y1]` only (row by row; zero
    /// outside it), each already times the one before; `None` a clip that could not be made.
    pub(super) clips: Vec<Option<(Vec<f32>, [usize; 4])>>,
    /// Open layers (premultiplied 0…1) with the mode each is composited down with.
    pub(super) layers: Vec<(Vec<[f32; 4]>, CompositeMode)>,
    /// Bytes held (layers, clips, the output to come), against [`MAX_SCRATCH`].
    pub(super) used: usize,
    /// Pixel work done, against `limit` (what the bounds pass reckoned for this glyph).
    pub(super) work: f64,
    pub(super) limit: f64,
    /// Outline points decoded, against [`MAX_POINTS`].
    pub(super) points: usize,
    pub(super) failed: bool,
    pub(super) scratch: Scratch,
}

/// sRGB-encoded 0…1 to linear light (`libm`).
fn linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        libm::powf((c + 0.055) / 1.055, 2.4)
    }
}

/// Linear light 0…1 to sRGB-encoded, exactly (`libm`).
fn encoded_exact(l: f32) -> f32 {
    if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * libm::powf(l, 1.0 / 2.4) - 0.055
    }
}

/// The steps of [`encoded`]'s table over 0…1.
const ENCODE_STEPS: usize = 4096;

/// Linear light 0…1 to sRGB-encoded, per gradient pixel: [`encoded_exact`] at 4,097 points
/// (made once with `libm`, the same bits everywhere), linearly between them (off by less than
/// 1e-4, far below an 8-bit step). Three `powf` a pixel were most of a gradient's cost.
fn encoded(l: f32) -> f32 {
    static TABLE: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0..=ENCODE_STEPS)
            .map(|i| encoded_exact(i as f32 / ENCODE_STEPS as f32))
            .collect()
    });
    let x = l.clamp(0.0, 1.0) * ENCODE_STEPS as f32;
    let i = (x as usize).min(ENCODE_STEPS - 1);
    let f = x - i as f32;
    table[i] + (table[i + 1] - table[i]) * f
}

impl Painter<'_, '_> {
    fn m(&self) -> Affine {
        *self.transforms.last().expect("the base transform")
    }

    fn n(&self) -> usize {
        self.width * self.height
    }

    /// Holds `bytes` more; past [`MAX_SCRATCH`] the glyph fails.
    fn take(&mut self, bytes: usize) -> bool {
        self.used = self.used.saturating_add(bytes);
        if self.used > MAX_SCRATCH {
            self.failed = true;
        }
        !self.failed
    }

    /// Does `px` pixels of work of weight `w`; past the glyph's reckoned work the glyph fails.
    fn work(&mut self, px: usize, w: f64) -> bool {
        self.work += px as f64 * w;
        if self.work > self.limit {
            self.failed = true;
        }
        !self.failed
    }

    /// The current clip's pixel box (the image without one).
    fn rect(&self) -> [usize; 4] {
        match self.clips.last() {
            None => [0, 0, self.width, self.height],
            Some(Some(c)) => c.1,
            Some(None) => [0, 0, 0, 0],
        }
    }

    /// Opens a clip of `path` (box-local px): its coverage times the enclosing clip's, over the
    /// path's box within the enclosing clip's only (the mask, the plane and the work are that
    /// box's); a path with a coordinate that is not finite or past [`MAX_COORD`] fails the glyph.
    fn clip(&mut self, path: Option<Vec<Command>>) {
        let finite = |p: &zeno::Point| {
            p.x.is_finite() && p.y.is_finite() && p.x.abs() <= MAX_COORD && p.y.abs() <= MAX_COORD
        };
        let sane = path.as_ref().is_none_or(|path| {
            path.iter().all(|c| match c {
                Command::MoveTo(p) | Command::LineTo(p) => finite(p),
                Command::QuadTo(a, p) => finite(a) && finite(p),
                Command::CurveTo(a, b, p) => finite(a) && finite(b) && finite(p),
                Command::Close => true,
            })
        });
        if !sane {
            self.failed = true;
        }
        if let Some(p) = &path {
            self.points = self.points.saturating_add(p.len());
            if self.points > MAX_POINTS {
                self.failed = true;
            }
        }
        // The pixel box: the path's (control points: a cover) within the enclosing clip's.
        let [ox0, oy0, ox1, oy1] = self.rect();
        let rect = match path.as_deref().and_then(super::path_bounds) {
            Some([l, t, r, b]) if sane => {
                let c = |v: f32, lo: usize, hi: usize| (v.max(lo as f32).min(hi as f32)) as usize;
                let (x0, y0) = (c(l.floor(), ox0, ox1), c(t.floor(), oy0, oy1));
                let (x1, y1) = (c(r.ceil(), ox0, ox1).max(x0), c(b.ceil(), oy0, oy1).max(y0));
                [x0, y0, x1, y1]
            }
            _ => [ox0, oy0, ox0, oy0],
        };
        let (rw, rh) = (rect[2] - rect[0], rect[3] - rect[1]);
        let a = rw * rh;
        // The plane, and the 8-bit mask while it is made: both the box's.
        if self.failed
            || matches!(self.clips.last(), Some(None))
            || !self.take(5 * a)
            || !self.work(a, W_CLIP)
        {
            self.clips.push(None);
            return;
        }
        let mut cover = vec![0.0f32; a];
        if let Some(path) = path
            && a > 0
        {
            let (data, _) = zeno::Mask::with_scratch(&path, &mut self.scratch)
                .style(Style::Fill(Fill::NonZero))
                .offset(zeno::Vector::new(-(rect[0] as f32), -(rect[1] as f32)))
                .size(rw as u32, rh as u32)
                .render();
            for (c, v) in cover.iter_mut().zip(&data) {
                *c = f32::from(*v) / 255.0;
            }
        }
        self.used = self.used.saturating_sub(a);
        if let Some(Some((outer, [ox0, oy0, ox1, _]))) = self.clips.last() {
            let ow = ox1 - ox0;
            for y in 0..rh {
                let o = (rect[1] + y - oy0) * ow + (rect[0] - ox0);
                for (c, v) in cover[y * rw..(y + 1) * rw]
                    .iter_mut()
                    .zip(&outer[o..o + rw])
                {
                    *c *= *v;
                }
            }
        }
        self.clips.push(Some((cover, rect)));
    }

    /// Palette entry `index` (`0xFFFF`: the foreground) at `alpha`: straight sRGB and alpha.
    fn straight(&self, index: u16, alpha: f32) -> [f32; 4] {
        let c = if index == 0xFFFF {
            self.foreground
        } else {
            match self.palette.get(usize::from(index)) {
                Some(c) => *c,
                None => return [0.0; 4],
            }
        };
        [c[0], c[1], c[2], (c[3] * alpha).clamp(0.0, 1.0)]
    }

    /// A solid colour, premultiplied sRGB (as the text fill is).
    fn colour(&self, index: u16, alpha: f32) -> [f32; 4] {
        let c = self.straight(index, alpha);
        [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
    }

    /// A stop in linear light, premultiplied (CPAL "Interpolation of colors").
    fn stop(&self, s: &Stop) -> [f32; 4] {
        let c = self.straight(s.index, s.alpha);
        [
            linear(c[0]) * c[3],
            linear(c[1]) * c[3],
            linear(c[2]) * c[3],
            c[3],
        ]
    }

    /// `stops` in linear light, premultiplied, once per fill.
    fn line_of(&self, stops: &[Stop]) -> Vec<(f32, [f32; 4])> {
        stops.iter().map(|s| (s.offset, self.stop(s))).collect()
    }
}

/// The colour line `stops` (offsets and linear premultiplied colours, [`Painter::line_of`])
/// at `t` (already extended): interpolated in linear light, premultiplied, then encoded back
/// to premultiplied sRGB.
fn line(stops: &[(f32, [f32; 4])], t: f32) -> [f32; 4] {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return [0.0; 4];
    };
    let lin = if t <= first.0 {
        first.1
    } else if t >= last.0 {
        last.1
    } else {
        let mut out = last.1;
        for w in stops.windows(2) {
            let ((ao, ca), (bo, cb)) = (w[0], w[1]);
            if t >= ao && t <= bo {
                let span = bo - ao;
                out = if span <= 0.0 {
                    cb
                } else {
                    let u = (t - ao) / span;
                    [0, 1, 2, 3].map(|k| ca[k] + (cb[k] - ca[k]) * u)
                };
                break;
            }
        }
        out
    };
    let a = lin[3];
    if a <= 0.0 {
        return [0.0; 4];
    }
    let e = |v: f32| encoded((v / a).clamp(0.0, 1.0)) * a;
    [e(lin[0]), e(lin[1]), e(lin[2]), a]
}

pub(super) fn extend(t: f32, e: Extend) -> f32 {
    match e {
        Extend::Repeat => t - t.floor(),
        Extend::Reflect => {
            let u = t - 2.0 * (t * 0.5).floor();
            if u > 1.0 { 2.0 - u } else { u }
        }
        _ => t.clamp(0.0, 1.0),
    }
}

/// The two-point conical gradient's `t` at `(x, y)` (module docs): `None` where no circle of
/// radius > 0 holds the point.
pub(super) fn radial_t(
    x: f32,
    y: f32,
    c0: (f32, f32),
    r0: f32,
    c1: (f32, f32),
    r1: f32,
) -> Option<f32> {
    let (cdx, cdy) = (c1.0 - c0.0, c1.1 - c0.1);
    let (pdx, pdy) = (x - c0.0, y - c0.1);
    let dr = r1 - r0;
    let a = cdx * cdx + cdy * cdy - dr * dr;
    let b = pdx * cdx + pdy * cdy + r0 * dr;
    let c = pdx * pdx + pdy * pdy - r0 * r0;
    let ok = |t: f32| t.is_finite() && r0 + t * dr > 0.0;
    if a == 0.0 {
        if b == 0.0 {
            return None;
        }
        let t = c / (2.0 * b);
        return ok(t).then_some(t);
    }
    let disc = b * b - a * c;
    if disc < 0.0 {
        return None;
    }
    let s = libm::sqrtf(disc);
    let (t1, t2) = ((b + s) / a, (b - s) / a);
    let (hi, lo) = if t1 >= t2 { (t1, t2) } else { (t2, t1) };
    if ok(hi) {
        Some(hi)
    } else if ok(lo) {
        Some(lo)
    } else {
        None
    }
}

impl Canvas for Painter<'_, '_> {
    fn push_transform(&mut self, t: Affine) {
        let m = self.m().then(&t);
        self.transforms.push(m);
    }
    fn pop_transform(&mut self) {
        if self.transforms.len() > 1 {
            self.transforms.pop();
        }
    }
    fn push_clip_glyph(&mut self, gid: GlyphId) {
        let m = self.m();
        let path = outline(&self.font, self.location, gid, &m);
        self.clip(path);
    }
    fn push_clip_box(&mut self, clip_box: BoundingBox<f32>) {
        let path = box_path(&clip_box, &self.m());
        self.clip(Some(path));
    }
    fn pop_clip(&mut self) {
        if let Some(Some((c, _))) = self.clips.pop() {
            self.used = self.used.saturating_sub(4 * c.len());
        }
    }
    fn fill(&mut self, brush: &Brush) {
        let (w, h) = (self.width, self.height);
        if matches!(self.clips.last(), Some(None)) {
            return; // a clip that could not be made
        }
        let [x0, y0, x1, y1] = self.rect();
        if self.failed || !self.work((x1 - x0) * (y1 - y0), weight(brush)) {
            return;
        }
        // A solid colour needs no inverse: it fills its clip under any transform (review S8).
        let inv = match brush {
            Brush::Solid { .. } => Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            _ => match self.m().inverse() {
                Some(inv) => inv,
                None => return,
            },
        };
        let solid = match brush {
            Brush::Solid { index, alpha } => Some(self.colour(*index, *alpha)),
            _ => None,
        };
        let lin = match brush {
            Brush::Linear { stops, .. }
            | Brush::Radial { stops, .. }
            | Brush::Sweep { stops, .. } => self.line_of(stops),
            Brush::Solid { .. } => Vec::new(),
        };
        let mut layer = std::mem::take(&mut self.layers.last_mut().expect("the base layer").0);
        if layer.len() != w * h {
            self.layers.last_mut().expect("the base layer").0 = layer;
            return; // a layer that could not be made
        }
        let clip = self.clips.last().and_then(|c| c.as_ref()).map(|c| &c.0);
        let cw = x1 - x0;
        for py in y0..y1 {
            for px in x0..x1 {
                let i = py * w + px;
                let cover = clip.map_or(1.0, |c| c[(py - y0) * cw + (px - x0)]);
                if cover <= 0.0 {
                    continue;
                }
                let src = match (solid, brush) {
                    (Some(c), _) => c,
                    (
                        None,
                        Brush::Linear {
                            p0,
                            p1,
                            stops: _,
                            extend: e,
                        },
                    ) => {
                        let (x, y) = inv.apply(px as f32 + 0.5, py as f32 + 0.5);
                        let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
                        let len2 = dx * dx + dy * dy;
                        if len2 == 0.0 {
                            continue; // a guard: the walk refuses degenerate lines
                        }
                        let t = ((x - p0.0) * dx + (y - p0.1) * dy) / len2;
                        line(&lin, extend(t, *e))
                    }
                    (
                        None,
                        Brush::Radial {
                            c0,
                            r0,
                            c1,
                            r1,
                            stops: _,
                            extend: e,
                        },
                    ) => {
                        let (x, y) = inv.apply(px as f32 + 0.5, py as f32 + 0.5);
                        match radial_t(x, y, *c0, *r0, *c1, *r1) {
                            Some(t) => line(&lin, extend(t, *e)),
                            None => continue,
                        }
                    }
                    (
                        None,
                        Brush::Sweep {
                            c,
                            start,
                            end,
                            stops: _,
                            extend: e,
                        },
                    ) => {
                        // Counter-clockwise on the design grid (y up), 0…360°.
                        let (x, y) = inv.apply(px as f32 + 0.5, py as f32 + 0.5);
                        let mut deg = libm::atan2f(y - c.1, x - c.0).to_degrees();
                        if deg < 0.0 {
                            deg += 360.0;
                        }
                        let span = end - start;
                        let t = if span == 0.0 {
                            if deg < *start { 0.0 } else { 1.0 }
                        } else {
                            (deg - start) / span
                        };
                        line(&lin, extend(t, *e))
                    }
                    (None, Brush::Solid { .. }) => unreachable!("solid colours are taken above"),
                };
                let s = src.map(|v| v * cover);
                let d = &mut layer[i];
                let k = 1.0 - s[3];
                *d = [0, 1, 2, 3].map(|c| s[c] + d[c] * k);
            }
        }
        self.layers.last_mut().expect("the base layer").0 = layer;
    }
    fn push_layer(&mut self, mode: CompositeMode) {
        let n = self.n();
        if self.failed || !self.take(16 * n) {
            // Unbalanced pushes stay counted so `pop_layer` finds what it expects.
            self.layers.push((Vec::new(), mode));
            return;
        }
        self.layers.push((vec![[0.0; 4]; n], mode));
    }
    fn pop_layer(&mut self) {
        if self.layers.len() < 2 {
            return;
        }
        let (src, mode) = self.layers.pop().expect("an open layer");
        self.used = self.used.saturating_sub(16 * src.len());
        if self.failed || !self.work(self.n(), W_LAYER) {
            return;
        }
        let dst = &mut self.layers.last_mut().expect("the base layer").0;
        if src.len() != dst.len() {
            return;
        }
        for (d, s) in dst.iter_mut().zip(&src) {
            *d = composite(*s, *d, mode);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{encoded, encoded_exact};

    /// Review SF3: the table's ends are exact, it rises over a fine sweep, and it stays within
    /// 1e-4 of the exact encode.
    #[test]
    fn encode_table_is_exact_at_the_ends_monotone_and_close() {
        assert_eq!(encoded(0.0), encoded_exact(0.0));
        assert_eq!(encoded(1.0), encoded_exact(1.0));
        let mut last = encoded(0.0);
        for i in 1..=1_000_000 {
            let l = i as f32 / 1_000_000.0;
            let (e, x) = (encoded(l), encoded_exact(l));
            assert!(e >= last, "falls at {l}: {last} then {e}");
            assert!((e - x).abs() < 1e-4, "{l}: {e} against {x}");
            last = e;
        }
    }
}
