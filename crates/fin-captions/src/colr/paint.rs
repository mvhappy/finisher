//! The raster painter of a `COLR` glyph (module docs of [`super`], "Painting").

use skrifa::color::{CompositeMode, Extend};
use skrifa::instance::Location;
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId};
use zeno::{Command, Fill, Scratch, Style};

use super::blend::composite;
use super::walk::{Brush, Canvas, Stop};
use super::{Affine, MAX_SCRATCH, box_path, outline};

/// The most pixel work one glyph's painting may do: the sum, over its fills and clips, of the
/// pixels each touches (its image's area each).
pub(crate) const MAX_WORK: usize = 64 << 20;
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
    /// Open clips' coverage (0…1), each already times the one before.
    pub(super) clips: Vec<Vec<f32>>,
    /// Open layers (premultiplied 0…1) with the mode each is composited down with.
    pub(super) layers: Vec<(Vec<[f32; 4]>, CompositeMode)>,
    /// Bytes held (layers, clips, the output to come), against [`MAX_SCRATCH`].
    pub(super) used: usize,
    /// Pixel work done, against [`MAX_WORK`].
    pub(super) work: usize,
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

/// Linear light 0…1 to sRGB-encoded (`libm`).
fn encoded(l: f32) -> f32 {
    if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * libm::powf(l, 1.0 / 2.4) - 0.055
    }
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

    /// Does one pass over the image; past [`MAX_WORK`] the glyph fails.
    fn work(&mut self) -> bool {
        self.work = self.work.saturating_add(self.n());
        if self.work > MAX_WORK {
            self.failed = true;
        }
        !self.failed
    }

    /// Opens a clip of `path` (box-local px): its coverage times the enclosing clip's. The
    /// mask is rasterised at the image's size only (zeno clips to it); a path with a coordinate
    /// that is not finite or past [`MAX_COORD`] fails the glyph.
    fn clip(&mut self, path: Option<Vec<Command>>) {
        let n = self.n();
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
        // The plane, and the 8-bit mask while it is made.
        if self.failed || !self.take(5 * n) || !self.work() {
            self.clips.push(Vec::new());
            return;
        }
        let mut cover = vec![0.0f32; n];
        if let Some(path) = path {
            let (data, _) = zeno::Mask::with_scratch(&path, &mut self.scratch)
                .style(Style::Fill(Fill::NonZero))
                .size(self.width as u32, self.height as u32)
                .render();
            for (c, v) in cover.iter_mut().zip(&data) {
                *c = f32::from(*v) / 255.0;
            }
        }
        self.used = self.used.saturating_sub(n);
        if let Some(outer) = self.clips.last()
            && outer.len() == n
        {
            for (c, o) in cover.iter_mut().zip(outer) {
                *c *= *o;
            }
        }
        self.clips.push(cover);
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

    /// The colour line `stops` at `t` (already extended): interpolated in linear light,
    /// premultiplied, then encoded back to premultiplied sRGB.
    fn line(&self, stops: &[Stop], t: f32) -> [f32; 4] {
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
            return [0.0; 4];
        };
        let lin = if t <= first.offset {
            self.stop(first)
        } else if t >= last.offset {
            self.stop(last)
        } else {
            let mut out = self.stop(last);
            for w in stops.windows(2) {
                let (a, b) = (&w[0], &w[1]);
                if t >= a.offset && t <= b.offset {
                    let (ca, cb) = (self.stop(a), self.stop(b));
                    let span = b.offset - a.offset;
                    out = if span <= 0.0 {
                        cb
                    } else {
                        let u = (t - a.offset) / span;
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
        if self.clips.pop().is_some() {
            self.used = self.used.saturating_sub(4 * self.n());
        }
    }
    fn fill(&mut self, brush: &Brush) {
        if self.failed || !self.work() {
            return;
        }
        let (w, h) = (self.width, self.height);
        if self.clips.last().is_some_and(|c| c.len() != w * h) {
            return; // a clip that could not be made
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
        let mut layer = std::mem::take(&mut self.layers.last_mut().expect("the base layer").0);
        let clip = self.clips.last();
        for py in 0..h {
            for px in 0..w {
                let i = py * w + px;
                let cover = clip.map_or(1.0, |c| c[i]);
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
                            stops,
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
                        self.line(stops, extend(t, *e))
                    }
                    (
                        None,
                        Brush::Radial {
                            c0,
                            r0,
                            c1,
                            r1,
                            stops,
                            extend: e,
                        },
                    ) => {
                        let (x, y) = inv.apply(px as f32 + 0.5, py as f32 + 0.5);
                        match radial_t(x, y, *c0, *r0, *c1, *r1) {
                            Some(t) => self.line(stops, extend(t, *e)),
                            None => continue,
                        }
                    }
                    (
                        None,
                        Brush::Sweep {
                            c,
                            start,
                            end,
                            stops,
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
                        self.line(stops, extend(t, *e))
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
        if self.failed || !self.work() {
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
