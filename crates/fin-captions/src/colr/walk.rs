//! The `COLR` paint graph walked here, not by skrifa (#203 review B1, S2, D1): read through
//! `skrifa::raw` (read-fonts) and handed to a [`Canvas`] as clips, transforms, fills and layers.
//!
//! - **Budget.** Every paint visited (a layer of a `PaintColrLayers` is visited as its paint;
//!   a version 0 layer counts as one) counts one operation; past [`MAX_OPS`] the glyph is
//!   refused. The pixel work the visits ask for is bounded per caption separately
//!   (`paint::MAX_WORK`, reckoned by the bounds pass). A shared sub-graph (a `PaintColrLayers` fan-out, a
//!   `PaintComposite` whose source and backdrop are one paint) is walked again at each use, so a
//!   tiny font could otherwise ask for 2^60 fills; skrifa bounds only the depth. Depth is bounded
//!   by [`MAX_DEPTH`], and a glyph or layer that reaches itself again is a cycle: refused.
//! - **Transforms** are built here with `libm` (`sinf`, `cosf`, `tanf`), so rotations and skews
//!   are the same bits whatever float maths the rest of the build links (skrifa's `std` feature
//!   uses the platform's).
//! - **Gradients** follow the spec as skrifa does (the linear gradient's `p2` projected, the color
//!   line's stops normalised to 0…1, a one-offset line padded), except that a **degenerate linear
//!   gradient** (`p1 = p0`, `p2 = p0`, or `p0p1` parallel to `p0p2`) draws nothing, as the spec
//!   says, where skrifa fills its first stop. Sweep angles stay counter-clockwise on the design
//!   grid (the spec's direction).
//! - **Variations** are not applied: a `PaintVar*` is drawn at its default values (the font's
//!   default instance of the paint graph; outlines still take the glyph's `wght`).

use skrifa::GlyphId;
use skrifa::raw::ReadError;
use skrifa::raw::tables::colr::{ClipBox, Colr, CompositeMode, Extend, Paint};
use skrifa::raw::types::BoundingBox;

use super::Affine;
use super::brush::{linear, radial, rotate, scale, skew, stops_of, sweep, var_stops_of};

/// The most paint operations one glyph may take (module docs).
pub(crate) const MAX_OPS: usize = 10_000;
/// The deepest the paint graph may nest.
pub(crate) const MAX_DEPTH: usize = 64;

/// One stop of a normalised color line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stop {
    pub(super) offset: f32,
    pub(super) index: u16,
    pub(super) alpha: f32,
}

/// What a fill lays down, in the space of the transform current at the fill.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Brush {
    Solid {
        index: u16,
        alpha: f32,
    },
    Linear {
        p0: (f32, f32),
        p1: (f32, f32),
        stops: Vec<Stop>,
        extend: Extend,
    },
    Radial {
        c0: (f32, f32),
        r0: f32,
        c1: (f32, f32),
        r1: f32,
        stops: Vec<Stop>,
        extend: Extend,
    },
    /// Angles in degrees, counter-clockwise on the design grid.
    Sweep {
        c: (f32, f32),
        start: f32,
        end: f32,
        stops: Vec<Stop>,
        extend: Extend,
    },
}

/// What a walk draws on (the bounds pass and the raster painter).
pub(super) trait Canvas {
    fn push_transform(&mut self, t: Affine);
    fn pop_transform(&mut self);
    fn push_clip_glyph(&mut self, gid: GlyphId);
    fn push_clip_box(&mut self, b: BoundingBox<f32>);
    fn pop_clip(&mut self);
    fn fill(&mut self, brush: &Brush);
    fn push_layer(&mut self, mode: CompositeMode);
    fn pop_layer(&mut self);
}

/// Why a glyph was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refused {
    Budget,
    Depth,
    Cycle,
    Read,
}

impl From<ReadError> for Refused {
    fn from(_: ReadError) -> Self {
        Refused::Read
    }
}

/// Whether `gid` has a `COLR` paint (version 1, or version 0 layers).
pub(super) fn has_glyph(colr: &Colr<'_>, gid: GlyphId) -> bool {
    matches!(colr.v1_base_glyph(gid), Ok(Some(_))) || matches!(colr.v0_base_glyph(gid), Ok(Some(_)))
}

/// Walks glyph `gid`'s paint onto `canvas` (module docs).
pub(super) fn paint(
    colr: &Colr<'_>,
    gid: GlyphId,
    canvas: &mut impl Canvas,
) -> Result<(), Refused> {
    let mut walk = Walk {
        colr,
        ops: 0,
        stack: Vec::new(),
    };
    if let Some((root, id)) = colr.v1_base_glyph(gid)? {
        let clip = clip_box(colr, gid)?;
        if let Some(b) = clip {
            canvas.push_clip_box(b);
        }
        walk.stack.push(id);
        walk.walk(&root, 0, canvas)?;
        if clip.is_some() {
            canvas.pop_clip();
        }
        return Ok(());
    }
    let Some(range) = colr.v0_base_glyph(gid)? else {
        return Err(Refused::Read);
    };
    for i in range {
        walk.tick()?;
        let (g, index) = colr.v0_layer(i)?;
        canvas.push_clip_glyph(GlyphId::from(g));
        canvas.fill(&Brush::Solid { index, alpha: 1.0 });
        canvas.pop_clip();
    }
    Ok(())
}

fn clip_box(colr: &Colr<'_>, gid: GlyphId) -> Result<Option<BoundingBox<f32>>, Refused> {
    let b = match colr.v1_clip_box(gid) {
        Ok(Some(b)) => b,
        Ok(None) | Err(ReadError::NullOffset) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let f = |v: skrifa::raw::types::FWord| f32::from(v.to_i16());
    Ok(Some(match b {
        ClipBox::Format1(c) => BoundingBox {
            x_min: f(c.x_min()),
            y_min: f(c.y_min()),
            x_max: f(c.x_max()),
            y_max: f(c.y_max()),
        },
        ClipBox::Format2(c) => BoundingBox {
            x_min: f(c.x_min()),
            y_min: f(c.y_min()),
            x_max: f(c.x_max()),
            y_max: f(c.y_max()),
        },
    }))
}

struct Walk<'c, 'a> {
    colr: &'c Colr<'a>,
    ops: usize,
    /// The glyphs' and layers' paints being walked (a cycle meets one again).
    stack: Vec<usize>,
}

impl Walk<'_, '_> {
    fn tick(&mut self) -> Result<(), Refused> {
        self.ops += 1;
        if self.ops > MAX_OPS {
            return Err(Refused::Budget);
        }
        Ok(())
    }

    fn enter(&mut self, id: usize) -> Result<(), Refused> {
        if self.stack.contains(&id) {
            return Err(Refused::Cycle);
        }
        self.stack.push(id);
        Ok(())
    }

    fn transformed(
        &mut self,
        t: Affine,
        child: Result<Paint<'_>, ReadError>,
        depth: usize,
        c: &mut impl Canvas,
    ) -> Result<(), Refused> {
        let child = child?;
        c.push_transform(t);
        self.walk(&child, depth + 1, c)?;
        c.pop_transform();
        Ok(())
    }

    fn walk(&mut self, p: &Paint<'_>, depth: usize, c: &mut impl Canvas) -> Result<(), Refused> {
        self.tick()?;
        if depth > MAX_DEPTH {
            return Err(Refused::Depth);
        }
        let w = |v: skrifa::raw::types::FWord| f32::from(v.to_i16());
        let fill = |c: &mut dyn FnMut(&Brush), b: Option<Brush>| {
            if let Some(b) = b {
                c(&b);
            }
        };
        match p {
            Paint::ColrLayers(l) => {
                // `first + num` past `usize` (wasm32: u32::MAX + n) is no layer list: refused.
                let first = usize::try_from(l.first_layer_index()).map_err(|_| Refused::Read)?;
                let end = first
                    .checked_add(usize::from(l.num_layers()))
                    .ok_or(Refused::Read)?;
                for i in first..end {
                    let (child, id) = self.colr.v1_layer(i)?;
                    self.enter(id)?;
                    self.walk(&child, depth + 1, c)?;
                    self.stack.pop();
                }
            }
            Paint::Solid(s) => c.fill(&Brush::Solid {
                index: s.palette_index(),
                alpha: s.alpha().to_f32(),
            }),
            Paint::VarSolid(s) => c.fill(&Brush::Solid {
                index: s.palette_index(),
                alpha: s.alpha().to_f32(),
            }),
            Paint::LinearGradient(g) => {
                let (stops, e) = stops_of(&g.color_line()?);
                let pts = [
                    w(g.x0()),
                    w(g.y0()),
                    w(g.x1()),
                    w(g.y1()),
                    w(g.x2()),
                    w(g.y2()),
                ];
                fill(&mut |b| c.fill(b), linear(pts, stops, e));
            }
            Paint::VarLinearGradient(g) => {
                let (stops, e) = var_stops_of(&g.color_line()?);
                let pts = [
                    w(g.x0()),
                    w(g.y0()),
                    w(g.x1()),
                    w(g.y1()),
                    w(g.x2()),
                    w(g.y2()),
                ];
                fill(&mut |b| c.fill(b), linear(pts, stops, e));
            }
            Paint::RadialGradient(g) => {
                let (stops, e) = stops_of(&g.color_line()?);
                let (r0, r1) = (
                    f32::from(g.radius0().to_u16()),
                    f32::from(g.radius1().to_u16()),
                );
                fill(
                    &mut |b| c.fill(b),
                    radial(
                        (w(g.x0()), w(g.y0())),
                        r0,
                        (w(g.x1()), w(g.y1())),
                        r1,
                        stops,
                        e,
                    ),
                );
            }
            Paint::VarRadialGradient(g) => {
                let (stops, e) = var_stops_of(&g.color_line()?);
                let (r0, r1) = (
                    f32::from(g.radius0().to_u16()),
                    f32::from(g.radius1().to_u16()),
                );
                fill(
                    &mut |b| c.fill(b),
                    radial(
                        (w(g.x0()), w(g.y0())),
                        r0,
                        (w(g.x1()), w(g.y1())),
                        r1,
                        stops,
                        e,
                    ),
                );
            }
            Paint::SweepGradient(g) => {
                let (stops, e) = stops_of(&g.color_line()?);
                let b = sweep(
                    (w(g.center_x()), w(g.center_y())),
                    g.start_angle().to_f32(),
                    g.end_angle().to_f32(),
                    stops,
                    e,
                );
                fill(&mut |b| c.fill(b), b);
            }
            Paint::VarSweepGradient(g) => {
                let (stops, e) = var_stops_of(&g.color_line()?);
                let b = sweep(
                    (w(g.center_x()), w(g.center_y())),
                    g.start_angle().to_f32(),
                    g.end_angle().to_f32(),
                    stops,
                    e,
                );
                fill(&mut |b| c.fill(b), b);
            }
            Paint::Glyph(g) => {
                let child = g.paint()?;
                c.push_clip_glyph(GlyphId::from(g.glyph_id()));
                self.walk(&child, depth + 1, c)?;
                c.pop_clip();
            }
            Paint::ColrGlyph(g) => {
                let gid = GlyphId::from(g.glyph_id());
                let Some((root, id)) = self.colr.v1_base_glyph(gid)? else {
                    return Err(Refused::Read);
                };
                self.enter(id)?;
                let clip = clip_box(self.colr, gid)?;
                if let Some(b) = clip {
                    c.push_clip_box(b);
                }
                self.walk(&root, depth + 1, c)?;
                if clip.is_some() {
                    c.pop_clip();
                }
                self.stack.pop();
            }
            Paint::Transform(t) => {
                let m = t.transform()?;
                let a =
                    Affine([m.xx(), m.yx(), m.xy(), m.yy(), m.dx(), m.dy()].map(|v| v.to_f32()));
                self.transformed(a, t.paint(), depth, c)?;
            }
            Paint::VarTransform(t) => {
                let m = t.transform()?;
                let a =
                    Affine([m.xx(), m.yx(), m.xy(), m.yy(), m.dx(), m.dy()].map(|v| v.to_f32()));
                self.transformed(a, t.paint(), depth, c)?;
            }
            Paint::Translate(t) => self.transformed(
                Affine([1.0, 0.0, 0.0, 1.0, w(t.dx()), w(t.dy())]),
                t.paint(),
                depth,
                c,
            )?,
            Paint::VarTranslate(t) => self.transformed(
                Affine([1.0, 0.0, 0.0, 1.0, w(t.dx()), w(t.dy())]),
                t.paint(),
                depth,
                c,
            )?,
            Paint::Scale(t) => self.transformed(
                scale(t.scale_x().to_f32(), t.scale_y().to_f32(), None),
                t.paint(),
                depth,
                c,
            )?,
            Paint::VarScale(t) => self.transformed(
                scale(t.scale_x().to_f32(), t.scale_y().to_f32(), None),
                t.paint(),
                depth,
                c,
            )?,
            Paint::ScaleAroundCenter(t) => {
                let at = Some((w(t.center_x()), w(t.center_y())));
                self.transformed(
                    scale(t.scale_x().to_f32(), t.scale_y().to_f32(), at),
                    t.paint(),
                    depth,
                    c,
                )?;
            }
            Paint::VarScaleAroundCenter(t) => {
                let at = Some((w(t.center_x()), w(t.center_y())));
                self.transformed(
                    scale(t.scale_x().to_f32(), t.scale_y().to_f32(), at),
                    t.paint(),
                    depth,
                    c,
                )?;
            }
            Paint::ScaleUniform(t) => self.transformed(
                scale(t.scale().to_f32(), t.scale().to_f32(), None),
                t.paint(),
                depth,
                c,
            )?,
            Paint::VarScaleUniform(t) => self.transformed(
                scale(t.scale().to_f32(), t.scale().to_f32(), None),
                t.paint(),
                depth,
                c,
            )?,
            Paint::ScaleUniformAroundCenter(t) => {
                let at = Some((w(t.center_x()), w(t.center_y())));
                self.transformed(
                    scale(t.scale().to_f32(), t.scale().to_f32(), at),
                    t.paint(),
                    depth,
                    c,
                )?;
            }
            Paint::VarScaleUniformAroundCenter(t) => {
                let at = Some((w(t.center_x()), w(t.center_y())));
                self.transformed(
                    scale(t.scale().to_f32(), t.scale().to_f32(), at),
                    t.paint(),
                    depth,
                    c,
                )?;
            }
            Paint::Rotate(t) => {
                self.transformed(rotate(t.angle().to_f32(), None), t.paint(), depth, c)?
            }
            Paint::VarRotate(t) => {
                self.transformed(rotate(t.angle().to_f32(), None), t.paint(), depth, c)?
            }
            Paint::RotateAroundCenter(t) => {
                let at = Some((w(t.center_x()), w(t.center_y())));
                self.transformed(rotate(t.angle().to_f32(), at), t.paint(), depth, c)?;
            }
            Paint::VarRotateAroundCenter(t) => {
                let at = Some((w(t.center_x()), w(t.center_y())));
                self.transformed(rotate(t.angle().to_f32(), at), t.paint(), depth, c)?;
            }
            Paint::Skew(t) => self.transformed(
                skew(t.x_skew_angle().to_f32(), t.y_skew_angle().to_f32(), None),
                t.paint(),
                depth,
                c,
            )?,
            Paint::VarSkew(t) => self.transformed(
                skew(t.x_skew_angle().to_f32(), t.y_skew_angle().to_f32(), None),
                t.paint(),
                depth,
                c,
            )?,
            Paint::SkewAroundCenter(t) => {
                let at = Some((w(t.center_x()), w(t.center_y())));
                self.transformed(
                    skew(t.x_skew_angle().to_f32(), t.y_skew_angle().to_f32(), at),
                    t.paint(),
                    depth,
                    c,
                )?;
            }
            Paint::VarSkewAroundCenter(t) => {
                let at = Some((w(t.center_x()), w(t.center_y())));
                self.transformed(
                    skew(t.x_skew_angle().to_f32(), t.y_skew_angle().to_f32(), at),
                    t.paint(),
                    depth,
                    c,
                )?;
            }
            Paint::Composite(k) => {
                let (backdrop, source) = (k.backdrop_paint()?, k.source_paint()?);
                c.push_layer(CompositeMode::SrcOver);
                self.walk(&backdrop, depth + 1, c)?;
                c.push_layer(k.composite_mode());
                self.walk(&source, depth + 1, c)?;
                c.pop_layer();
                c.pop_layer();
            }
        }
        Ok(())
    }
}
