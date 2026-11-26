//! Vector colour emoji (#203, spec 6 §11.4): a glyph a font carries in `COLR` (version 1, or a
//! version 0 layer list) is painted into a premultiplied RGBA8 image at its place in output px,
//! then composited like a bitmap emoji (`emoji::Image`), instead of drawing its outline. The
//! paint graph is walked here (`walk`: read through `skrifa::raw`, with an operation budget,
//! `libm` transforms and the spec's degenerate cases), not by skrifa's painter.
//!
//! **Space.** The paint graph is in font units (y up); the base transform scales by
//! `ppem / unitsPerEm`, flips y and moves to the glyph's pen (unrounded, absolute output px,
//! as outlines are placed), less the image's top-left corner. Each transform is concatenated
//! onto it. Clip outlines take the glyph's `wght`; `COLR` variation deltas are not applied.
//!
//! **Box.** Before anything is drawn, the paint is walked once with a bounds painter: the union,
//! over every fill, of its clip's box (a glyph clip's outline control points, or a clip box's
//! corners, transformed). Its pixel cover (`floor` / `ceil`) is the image, planned like a
//! bitmap emoji (4 B a pixel). A glyph with a fill that no clip bounds (no clip box and no
//! glyph clip around it: the spec draws nothing then), a clip whose coordinates are not
//! finite, or a walk that is refused (`walk`: budget, depth, cycle, unreadable) draws nothing.
//!
//! **Painting**, per pixel centre, all `f32` in a fixed order (`libm` for `atan2`, `sqrt` and
//! `powf`):
//! - a clip is a coverage plane: a glyph's outline or a clip box rasterised by zeno at the
//!   image's size (non-zero, the same 8-bit masks as text), times the enclosing clip;
//! - a fill lays its brush over the current layer, source-over, at the clip's coverage; a
//!   solid colour fills its clip under any transform, a gradient under a singular one draws
//!   nothing;
//! - colours are the default palette's (`CPAL` palette 0; index `0xFFFF` is the word's fill
//!   colour, the "foreground"), straight sRGB 0…1 times the stop's or brush's alpha, so solid
//!   colours go through the same (unmanaged sRGB) path as the text fill; an index past the
//!   palette is transparent. A font with `COLR` but no `CPAL` is not a colour font here: its
//!   outlines are drawn;
//! - gradients evaluate their colour line at the pixel centre mapped back into the brush's
//!   space: linear by projection onto `p0 → p1`, radial as the two-point conical gradient (the
//!   larger `t` whose circle has a radius > 0 holds the point; none: transparent), sweep by the
//!   counter-clockwise angle about its centre on the design grid, over 0…360° only; `pad`,
//!   `repeat` and `reflect` extend the line; stops are interpolated in linear light,
//!   premultiplied (CPAL "Interpolation of colors"), and encoded back to sRGB;
//! - `push_layer` opens a transparent layer; its `pop` composites it onto the one below with
//!   its mode: the Porter-Duff operators on premultiplied colour and the W3C compositing
//!   blend modes (separable and the four non-separable ones), all exact; an unknown mode is
//!   source-over.
//!
//! **Limits.** The image is planned like a bitmap emoji: past the caption's raster limits the
//! caption fails `MEDIA_LIMIT`, as for a bitmap emoji or an outline. The painting itself is
//! bounded: [`walk::MAX_OPS`] paint operations; [`paint::MAX_WORK`] units of work **per
//! caption**, shared by its `COLR` glyphs: each fill and clip counts its box, each layer the
//! image, times the weight of its kind (a sweep, linear or radial pixel about ten of a solid
//! one, [`paint::weight`]), so the budget tracks time, not area. The bounds pass reckons each
//! glyph's work, and which glyphs draw is decided once per caption, at rest (every word at
//! scale 1, faded out or not, no quads), in order while the budget lasts: a glyph past it,
//! or whose reckoned scratch as a quad (2×) is past [`MAX_SCRATCH`], draws nothing in any
//! frame, never blinking as words grow, fade or turn into quads. A
//! caption's painting stays about half a second at worst whatever its fonts ask (a quad, at
//! 2×, up to four times its share, once: its bitmap serves every frame);
//! [`paint::MAX_POINTS`] outline points decoded for its clips;
//! [`MAX_SCRATCH`] bytes held at once (16 B a pixel per layer and for the base, 4 B per clip
//! plane and 1 B for its mask while made, both its box's, and the 4 B output); clip path
//! coordinates within [`paint::MAX_COORD`] px. Past any of them the glyph draws nothing. A
//! gradient's stops are made linear once per fill, and encoding back to sRGB reads a table.

mod blend;
mod bounds;
mod brush;
mod paint;
mod walk;

use skrifa::color::CompositeMode;
use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};
use zeno::{Command, Scratch};

use crate::emoji::Image;
use bounds::Bounds;
use paint::Painter;

pub(crate) use paint::MAX_WORK;

/// The most bytes one glyph's painting may hold at once (module docs, "Limits").
pub(crate) const MAX_SCRATCH: usize = 64 << 20;

/// A face's `COLR` glyphs and default palette.
pub(crate) struct Colr<'a> {
    font: FontRef<'a>,
    upem: f32,
    palette: Vec<[f32; 4]>,
}

impl<'a> Colr<'a> {
    /// `face` of `data`'s colour glyphs; `None` for a font without a `COLR` table, or without a
    /// `CPAL` (the spec: `COLR` is then ignored and the outlines drawn).
    pub(crate) fn new(data: &'a [u8], face: u32) -> Option<Colr<'a>> {
        let font = FontRef::from_index(data, face).ok()?;
        font.colr().ok()?;
        font.cpal().ok()?;
        let upem = f32::from(font.head().ok()?.units_per_em());
        if upem <= 0.0 {
            return None;
        }
        let palette = font
            .color_palettes()
            .get(0)
            .map(|p| {
                p.colors()
                    .iter()
                    .map(|c| {
                        [c.red(), c.green(), c.blue(), c.alpha()].map(|v| f32::from(v) / 255.0)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Colr {
            font,
            upem,
            palette,
        })
    }

    /// Whether glyph `id` has a `COLR` paint (then it is painted, or nothing: never its outline).
    pub(crate) fn has(&self, id: u16) -> bool {
        self.font
            .colr()
            .is_ok_and(|c| walk::has_glyph(&c, GlyphId::new(u32::from(id))))
    }

    /// Glyph `id` as a colour glyph to paint at `ppem` px per em with its pen at `(x, y)`
    /// (baseline, absolute output px), `weight` its `wght`; `foreground` the word's fill
    /// (straight sRGB 0…1). Its `rect` is `None` when it paints nothing (module docs, "Box").
    pub(crate) fn glyph(
        &self,
        id: u16,
        ppem: f32,
        (x, y): (f64, f64),
        weight: u16,
        foreground: [f32; 4],
    ) -> Glyph<'a> {
        let gid = GlyphId::new(u32::from(id));
        let location = self
            .font
            .axes()
            .location([(Tag::new(b"wght"), f32::from(weight))]);
        let s = ppem / self.upem;
        let base = Affine([s, 0.0, 0.0, -s, x as f32, y as f32]);
        let mut bounds = Bounds {
            font: self.font.clone(),
            location: &location,
            transforms: vec![base],
            clips: Vec::new(),
            out: None,
            refused: false,
            work: 0.0,
            layers: 0,
            points: 0,
            open: 0,
            peak_layers: 0,
            clip_bytes: Vec::new(),
            peak_clip: 0.0,
            snapped: Vec::new(),
        };
        let walked = self
            .font
            .colr()
            .is_ok_and(|c| walk::paint(&c, gid, &mut bounds).is_ok());
        let rect = bounds
            .out
            .filter(|_| walked && !bounds.refused)
            .and_then(|[l, t, r, b]| {
                let r = [l.floor(), t.floor(), r.ceil(), b.ceil()].map(f64::from);
                (r.iter().all(|v| v.is_finite()) && r[2] > r[0] && r[3] > r[1]).then_some(r)
            });
        // The work it will do: its fills and clips, and a pass over the image per layer.
        let work = rect.map_or(0.0, |[l, t, r, b]| {
            bounds.work + bounds.layers as f64 * paint::W_LAYER * (r - l) * (b - t)
        });
        // The most bytes its painting can hold: the base and output (20 B a pixel of the
        // image), its deepest layers (16 B each), its clips at their fullest (an upper bound:
        // the two peaks may come at different times, and a clip's box is not cut to the image).
        // The image is padded a pixel each way: a quad's, at 2×, is then at most four times it.
        let scratch = rect.map_or(0.0, |[l, t, r, b]| {
            let n = (r - l + bounds::PAD) * (b - t + bounds::PAD);
            (20.0 + 16.0 * bounds.peak_layers as f64) * n + bounds.peak_clip
        });
        Glyph {
            font: self.font.clone(),
            gid,
            location,
            base,
            palette: self.palette.clone(),
            foreground,
            rect,
            work,
            scratch,
        }
    }
}

/// A colour glyph placed: what to paint and its pixel box.
pub(crate) struct Glyph<'a> {
    font: FontRef<'a>,
    gid: GlyphId,
    location: Location,
    base: Affine,
    palette: Vec<[f32; 4]>,
    foreground: [f32; 4],
    /// `[left, top, right, bottom]` in absolute output px, whole; `None`: paints nothing.
    pub(crate) rect: Option<[f64; 4]>,
    /// The pixel work the bounds pass reckoned for it: what the painting may do.
    work: f64,
    /// The most bytes its painting may hold at once, as the bounds pass reckons it (an upper
    /// bound; [`MAX_SCRATCH`] applies).
    scratch: f64,
}

impl Glyph<'_> {
    /// Its reckoned work in weighted pixels (module docs, "Limits"); `None` when it paints
    /// nothing.
    pub(crate) fn reckoned(&self) -> Option<f64> {
        self.rect.map(|_| self.work)
    }

    /// Its reckoned scratch in bytes, an upper bound of what its painting holds at once;
    /// `None` when it paints nothing.
    pub(crate) fn scratch(&self) -> Option<f64> {
        self.rect.map(|_| self.scratch)
    }

    /// The painted image over its box; `None` when it paints nothing or fails (module docs).
    pub(crate) fn render(&self) -> Option<Image> {
        let [l, t, r, b] = self.rect?;
        let (left, top) = (l as i32, t as i32);
        let (width, height) = ((r - l) as u32, (b - t) as u32);
        let n = (width as usize).checked_mul(height as usize)?;
        // The base layer (16 B a pixel) and the output (4 B), checked before either is made.
        let held = n.checked_mul(20)?;
        if held > MAX_SCRATCH {
            return None;
        }
        let colr = self.font.colr().ok()?;
        let [a, bb, c, d, e, f] = self.base.0;
        let base = Affine([a, bb, c, d, e - l as f32, f - t as f32]);
        let mut p = Painter {
            font: self.font.clone(),
            location: &self.location,
            palette: &self.palette,
            foreground: self.foreground,
            width: width as usize,
            height: height as usize,
            transforms: vec![base],
            clips: Vec::new(),
            layers: vec![(vec![[0.0; 4]; n], CompositeMode::SrcOver)],
            used: held,
            // The painter's boxes are the bounds pass's, snapped to whole pixels: a little slack.
            work: 0.0,
            limit: self.work * 1.05 + (n as f64) * 2.0,
            points: 0,
            failed: false,
            scratch: Scratch::new(),
        };
        if walk::paint(&colr, self.gid, &mut p).is_err() || p.failed {
            return None;
        }
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32 as u8;
        let mut rgba8 = Vec::with_capacity(4 * n);
        for px in &p.layers[0].0 {
            let alpha = q(px[3]);
            rgba8.extend([
                q(px[0]).min(alpha),
                q(px[1]).min(alpha),
                q(px[2]).min(alpha),
                alpha,
            ]);
        }
        Some(Image {
            left,
            top,
            width,
            height,
            rgba8,
        })
    }
}

/// A 2-D affine map `[xx, yx, xy, yy, dx, dy]`: `x' = xx·x + xy·y + dx`, `y' = yx·x + yy·y + dy`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Affine([f32; 6]);

impl Affine {
    fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// `self ∘ t`: `t` first.
    fn then(&self, t: &Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [txx, tyx, txy, tyy, tdx, tdy] = t.0;
        Affine([
            a * txx + c * tyx,
            b * txx + d * tyx,
            a * txy + c * tyy,
            b * txy + d * tyy,
            a * tdx + c * tdy + e,
            b * tdx + d * tdy + f,
        ])
    }

    fn inverse(&self) -> Option<Affine> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
        Some(Affine([
            ia,
            ib,
            ic,
            id,
            -(ia * e + ic * f),
            -(ib * e + id * f),
        ]))
    }
}

/// A glyph's outline as zeno commands, mapped through `m`.
struct PathPen<'m> {
    m: &'m Affine,
    out: Vec<Command>,
}

impl PathPen<'_> {
    fn p(&self, x: f32, y: f32) -> zeno::Point {
        let (x, y) = self.m.apply(x, y);
        zeno::Point::new(x, y)
    }
}

impl OutlinePen for PathPen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.out.push(Command::MoveTo(p));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.out.push(Command::LineTo(p));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (c, p) = (self.p(cx, cy), self.p(x, y));
        self.out.push(Command::QuadTo(c, p));
    }
    fn curve_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        let (c1, c2, p) = (self.p(c1x, c1y), self.p(c2x, c2y), self.p(x, y));
        self.out.push(Command::CurveTo(c1, c2, p));
    }
    fn close(&mut self) {
        self.out.push(Command::Close);
    }
}

/// Glyph `gid`'s outline mapped through `m`; `None` when it has none.
fn outline(
    font: &FontRef<'_>,
    location: &Location,
    gid: GlyphId,
    m: &Affine,
) -> Option<Vec<Command>> {
    let glyph = font.outline_glyphs().get(gid)?;
    let mut pen = PathPen { m, out: Vec::new() };
    glyph
        .draw(DrawSettings::unhinted(Size::unscaled(), location), &mut pen)
        .ok()?;
    Some(pen.out)
}

/// A clip box's corners mapped through `m`, as a closed path.
fn box_path(b: &BoundingBox<f32>, m: &Affine) -> Vec<Command> {
    let corner = |x, y| {
        let (x, y) = m.apply(x, y);
        zeno::Point::new(x, y)
    };
    vec![
        Command::MoveTo(corner(b.x_min, b.y_min)),
        Command::LineTo(corner(b.x_max, b.y_min)),
        Command::LineTo(corner(b.x_max, b.y_max)),
        Command::LineTo(corner(b.x_min, b.y_max)),
        Command::Close,
    ]
}

/// The bounds of a path's points (control points included: a cover of the curve).
fn path_bounds(path: &[Command]) -> Option<[f32; 4]> {
    let mut out: Option<[f32; 4]> = None;
    let mut add = |p: &zeno::Point| {
        let u = out.get_or_insert([p.x, p.y, p.x, p.y]);
        *u = [u[0].min(p.x), u[1].min(p.y), u[2].max(p.x), u[3].max(p.y)];
    };
    for c in path {
        match c {
            Command::MoveTo(p) | Command::LineTo(p) => add(p),
            Command::QuadTo(a, p) => {
                add(a);
                add(p);
            }
            Command::CurveTo(a, b, p) => {
                add(a);
                add(b);
                add(p);
            }
            Command::Close => {}
        }
    }
    out
}

fn intersect(a: Option<[f32; 4]>, b: [f32; 4]) -> [f32; 4] {
    match a {
        None => b,
        Some(a) => [
            a[0].max(b[0]),
            a[1].max(b[1]),
            a[2].min(b[2]),
            a[3].min(b[3]),
        ],
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use blend::composite;
    use paint::{extend, radial_t};
    use skrifa::color::Extend;

    #[test]
    fn porter_duff_and_blends_on_known_values() {
        let s = [0.5, 0.0, 0.0, 0.5];
        let d = [0.0, 0.0, 1.0, 1.0];
        assert_eq!(
            composite(s, d, CompositeMode::SrcOver),
            [0.5, 0.0, 0.5, 1.0]
        );
        assert_eq!(composite(s, d, CompositeMode::DestIn), [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(composite(s, d, CompositeMode::Clear), [0.0; 4]);
        assert_eq!(composite(s, d, CompositeMode::Plus), [0.5, 0.0, 1.0, 1.0]);
        // Multiply of red (straight 1,0,0) at ½ over opaque blue: ½ blue + ½·(0,0,0) + red·0.
        assert_eq!(
            composite(s, d, CompositeMode::Multiply),
            [0.0, 0.0, 0.5, 1.0]
        );
        // Screen of opaque white over anything opaque is white.
        let w = [1.0, 1.0, 1.0, 1.0];
        assert_eq!(composite(w, d, CompositeMode::Screen), [1.0, 1.0, 1.0, 1.0]);
        // Luminosity keeps the backdrop's hue: grey source, blue backdrop.
        let g = [0.5, 0.5, 0.5, 1.0];
        let out = composite(g, d, CompositeMode::HslLuminosity);
        assert!(out[2] > out[0] && out[3] == 1.0, "{out:?}");
    }

    #[test]
    fn extends() {
        assert_eq!(extend(1.25, Extend::Pad), 1.0);
        assert_eq!(extend(1.25, Extend::Repeat), 0.25);
        assert_eq!(extend(1.25, Extend::Reflect), 0.75);
        assert_eq!(extend(-0.25, Extend::Reflect), 0.25);
    }

    #[test]
    fn radial_two_point_conical() {
        // Concentric r 0 → 10 about the origin: t is the distance / 10.
        assert_eq!(
            radial_t(5.0, 0.0, (0.0, 0.0), 0.0, (0.0, 0.0), 10.0),
            Some(0.5)
        );
        // Outside a cone (c0 r 0 at 0, c1 r 1 at 10): no circle holds a point behind c0.
        assert_eq!(radial_t(-5.0, 0.0, (0.0, 0.0), 0.0, (10.0, 0.0), 1.0), None);
    }

    /// `MAX_SCRATCH`: a glyph whose image alone (its base layer and output, 20 B a pixel) would
    /// hold more than 64 MiB is not painted (the version 0 glyph at 2300 px: 1840² px); at
    /// 2000 px (1600² px) it is. Asked directly, past the caption's work budget (which a
    /// caption would apply first).
    #[test]
    fn scratch_is_capped() {
        let data = fin_testfonts::test_colr();
        let colr = Colr::new(&data, 0).unwrap();
        let id = fin_testfonts::colr_glyph_id(fin_testfonts::COLR_V0);
        let at = |size: f32| colr.glyph(id, size, (0.0, 0.0), 400, [1.0; 4]);
        let big = at(2300.0);
        let [l, t, r, b] = big.rect.unwrap();
        assert!((r - l) * (b - t) * 20.0 > MAX_SCRATCH as f64);
        assert!(big.render().is_none());
        let fits = at(2000.0).render().unwrap();
        assert!(fits.width >= 1600, "{}", fits.width);
    }

    /// Final review SF1: 200 radial fills inside nested clips whose exact intersection is empty
    /// but whose snapped boxes are a one-pixel sliver (`Hostile::Straddle`). The bounds pass
    /// reckons boxes as the painter snaps them, so at every sub-pixel phase its work covers
    /// the painter's and the glyph is painted, never refused by the painter's own limit.
    #[test]
    fn snapped_slivers_are_reckoned() {
        let data = fin_testfonts::test_colr_hostile(fin_testfonts::Hostile::Straddle);
        let colr = Colr::new(&data, 0).unwrap();
        let id = fin_testfonts::colr_glyph_id(fin_testfonts::COLR_V1);
        for i in 0..10 {
            let x = 10.0 + f64::from(i) / 10.0;
            let g = colr.glyph(id, 100.0, (x, 100.0), 400, [1.0; 4]);
            assert!(g.render().is_some(), "at x {x}");
        }
    }

    #[test]
    fn affine_inverse_round_trips() {
        let m = Affine([2.0, 0.5, -1.0, 3.0, 10.0, -4.0]);
        let inv = m.inverse().unwrap();
        let (x, y) = m.apply(1.5, -2.0);
        let (u, v) = inv.apply(x, y);
        assert!((u - 1.5).abs() < 1e-5 && (v + 2.0).abs() < 1e-5);
    }
}
