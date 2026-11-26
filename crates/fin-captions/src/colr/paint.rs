//! The raster painter of a `COLR` glyph (module docs of [`super`], "Painting").

use skrifa::color::{Brush, ColorPainter, ColorStop, CompositeMode, Extend, Transform};
use skrifa::instance::Location;
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId};
use zeno::{Command, Fill, Scratch, Style};

use super::blend::composite;
use super::{Affine, MAX_SCRATCH, box_path, outline};
use crate::raster::Mask;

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
    pub(super) used: usize,
    pub(super) failed: bool,
    pub(super) scratch: Scratch,
}

impl Painter<'_, '_> {
    fn m(&self) -> Affine {
        *self.transforms.last().expect("the base transform")
    }

    fn take(&mut self, bytes: usize) -> bool {
        self.used += bytes;
        if self.used > MAX_SCRATCH {
            self.failed = true;
        }
        !self.failed
    }

    /// Opens a clip of `path` (box-local px): its coverage times the enclosing clip's.
    fn clip(&mut self, path: Option<Vec<Command>>) {
        let n = self.width * self.height;
        if !self.take(4 * n) {
            self.clips.push(Vec::new());
            return;
        }
        let mut cover = vec![0.0f32; n];
        if let Some(path) = path {
            let m = Mask::render(&path, Style::Fill(Fill::NonZero), &mut self.scratch);
            for my in 0..m.height as i32 {
                let y = m.top + my;
                if y < 0 || y >= self.height as i32 {
                    continue;
                }
                for mx in 0..m.width as i32 {
                    let x = m.left + mx;
                    if x < 0 || x >= self.width as i32 {
                        continue;
                    }
                    let v = m.data[(my * m.width as i32 + mx) as usize];
                    cover[y as usize * self.width + x as usize] = f32::from(v) / 255.0;
                }
            }
        }
        if let Some(outer) = self.clips.last()
            && outer.len() == n
        {
            for (c, o) in cover.iter_mut().zip(outer) {
                *c *= *o;
            }
        }
        self.clips.push(cover);
    }

    /// Palette entry `index` at `alpha`, premultiplied.
    fn colour(&self, index: u16, alpha: f32) -> [f32; 4] {
        let c = if index == 0xFFFF {
            self.foreground
        } else {
            match self.palette.get(usize::from(index)) {
                Some(c) => *c,
                None => return [0.0; 4],
            }
        };
        let a = (c[3] * alpha).clamp(0.0, 1.0);
        [c[0] * a, c[1] * a, c[2] * a, a]
    }

    /// The colour line `stops` at `t` (already extended), premultiplied.
    fn line(&self, stops: &[ColorStop], t: f32) -> [f32; 4] {
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
            return [0.0; 4];
        };
        if t <= first.offset {
            return self.colour(first.palette_index, first.alpha);
        }
        if t >= last.offset {
            return self.colour(last.palette_index, last.alpha);
        }
        for w in stops.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if t >= a.offset && t <= b.offset {
                let (ca, cb) = (
                    self.colour(a.palette_index, a.alpha),
                    self.colour(b.palette_index, b.alpha),
                );
                let span = b.offset - a.offset;
                if span <= 0.0 {
                    return cb;
                }
                let u = (t - a.offset) / span;
                return [0, 1, 2, 3].map(|k| ca[k] + (cb[k] - ca[k]) * u);
            }
        }
        self.colour(last.palette_index, last.alpha)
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
/// radius ≥ 0 holds the point.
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
    let ok = |t: f32| t.is_finite() && r0 + t * dr >= 0.0;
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

impl ColorPainter for Painter<'_, '_> {
    fn push_transform(&mut self, t: Transform) {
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
            self.used = self.used.saturating_sub(4 * self.width * self.height);
        }
    }
    fn fill(&mut self, brush: Brush<'_>) {
        if self.failed {
            return;
        }
        let Some(inv) = self.m().inverse() else {
            return;
        };
        let (w, h) = (self.width, self.height);
        let clip = self.clips.last().filter(|c| c.len() == w * h).cloned();
        if self.clips.last().is_some_and(|c| c.is_empty()) {
            return;
        }
        let mut layer = std::mem::take(&mut self.layers.last_mut().expect("the base layer").0);
        for py in 0..h {
            for px in 0..w {
                let i = py * w + px;
                let cover = clip.as_ref().map_or(1.0, |c| c[i]);
                if cover <= 0.0 {
                    continue;
                }
                let (x, y) = inv.apply(px as f32 + 0.5, py as f32 + 0.5);
                let src = match &brush {
                    Brush::Solid {
                        palette_index,
                        alpha,
                    } => self.colour(*palette_index, *alpha),
                    Brush::LinearGradient {
                        p0,
                        p1,
                        color_stops,
                        extend: e,
                    } => {
                        let (dx, dy) = (p1.x - p0.x, p1.y - p0.y);
                        let len2 = dx * dx + dy * dy;
                        if len2 == 0.0 {
                            continue;
                        }
                        let t = ((x - p0.x) * dx + (y - p0.y) * dy) / len2;
                        self.line(color_stops, extend(t, *e))
                    }
                    Brush::RadialGradient {
                        c0,
                        r0,
                        c1,
                        r1,
                        color_stops,
                        extend: e,
                    } => match radial_t(x, y, (c0.x, c0.y), *r0, (c1.x, c1.y), *r1) {
                        Some(t) => self.line(color_stops, extend(t, *e)),
                        None => continue,
                    },
                    Brush::SweepGradient {
                        c0,
                        start_angle,
                        end_angle,
                        color_stops,
                        extend: e,
                    } => {
                        // skrifa hands sweep angles clockwise (360° − the font's
                        // counter-clockwise angle): measure the pixel's the same way.
                        let mut deg = -libm::atan2f(y - c0.y, x - c0.x).to_degrees();
                        if deg < 0.0 {
                            deg += 360.0;
                        }
                        let span = end_angle - start_angle;
                        let t = if span == 0.0 {
                            if deg < *start_angle { 0.0 } else { 1.0 }
                        } else {
                            (deg - start_angle) / span
                        };
                        self.line(color_stops, extend(t, *e))
                    }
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
        let n = self.width * self.height;
        if !self.take(16 * n) {
            return;
        }
        self.layers.push((vec![[0.0; 4]; n], mode));
    }
    fn pop_layer(&mut self) {
        if self.failed || self.layers.len() < 2 {
            return;
        }
        let (src, mode) = self.layers.pop().expect("an open layer");
        self.used = self.used.saturating_sub(16 * src.len());
        let dst = &mut self.layers.last_mut().expect("the base layer").0;
        for (d, s) in dst.iter_mut().zip(&src) {
            *d = composite(*s, *d, mode);
        }
    }
}
