//! `TestColr`: a vector colour-emoji test font (#203), generated, so it carries no third-party
//! data. `TestSans`-like metrics (1000 units per em) with three shape glyphs (`a` a square,
//! `b` a triangle, `c` a circle), the space, and two emoji whose glyphs keep a rectangle outline
//! for renderers without `COLR`:
//! - [`COLR_V1`] (U+1F600) paints a `COLR` version 1 graph over a clip box: a radial gradient
//!   in the square; a dark circle **multiplied** (`PaintComposite`) over the same circle filled
//!   with a reflected linear gradient from half-transparent blue to the foreground colour; a sweep gradient in the triangle rotated 22.5° about the
//!   centre; a half-transparent circle translated.
//! - [`COLR_V0`] (U+1F601) is a version 0 layer list: the square in orange, then the circle in
//!   the foreground colour (palette index `0xFFFF`).
//! - [`COLR_LINES`] (U+1F602), version 1: the square with a padded linear gradient from yellow
//!   to the foreground colour, then the circle with a **repeated** radial gradient.
//!
//! [`test_colr_hostile`] swaps the `COLR` (and `CPAL`) for one of the [`Hostile`] cases: what a
//! renderer must refuse or draw by the spec's edge rules.
//!
//! One `CPAL` palette: 0 yellow, 1 orange, 2 dark brown, 3 blue at half alpha.

use kurbo::{BezPath, Rect, Shape};
use write_fonts::tables::colr::{
    Affine2x3, BaseGlyph, BaseGlyphList, BaseGlyphPaint, Clip, ClipBox, ClipList, ColorLine,
    ColorStop, Colr, CompositeMode, Extend, Layer, LayerList, Paint,
};
use write_fonts::tables::cpal::{ColorRecord, Cpal};
use write_fonts::types::{F2Dot14, FWord, Fixed, GlyphId16, UfWord};

use super::{Spec, assemble_with, glyph_id};

/// The code point painted by `COLR` version 1.
pub const COLR_V1: char = '\u{1F600}';
/// The code point painted by `COLR` version 0 layers.
pub const COLR_V0: char = '\u{1F601}';
/// The code point painted by a linear and a repeated radial gradient.
pub const COLR_LINES: char = '\u{1F602}';

fn advance(c: char) -> u16 {
    if c == COLR_V1 || c == COLR_V0 || c == COLR_LINES {
        1000
    } else {
        500
    }
}

const SPEC: Spec = Spec {
    family: "TestColr",
    weight: 400,
    italic: false,
    chars: "abc \u{1F600}\u{1F601}\u{1F602}",
    advance,
    ink: Some(ink),
};

/// The outlines' real `(xMin, xMax)`, so `hmtx` bearings match them (a renderer places a
/// TrueType outline by its left side bearing).
fn ink(c: char) -> Option<(i16, i16)> {
    match c {
        'a' => Some((100, 900)),
        'b' => Some((200, 800)),
        'c' => Some((250, 750)),
        ' ' => None,
        _ => Some((50, 950)),
    }
}

/// A circle as eight quadratic arcs (`glyf` holds no cubics), control points on the tangents.
fn circle(cx: f64, cy: f64, r: f64) -> BezPath {
    let step = std::f64::consts::FRAC_PI_4;
    let reach = r / (step / 2.0).cos();
    let at = |a: f64, d: f64| (cx + d * a.cos(), cy + d * a.sin());
    let mut p = BezPath::new();
    p.move_to(at(0.0, r));
    for i in 0..8 {
        let a = f64::from(i) * step;
        p.quad_to(at(a + step / 2.0, reach), at(a + step, r));
    }
    p.close_path();
    p
}

fn shape(c: char) -> Option<BezPath> {
    match c {
        'a' => Some(Rect::new(100.0, 0.0, 900.0, 800.0).to_path(0.1)),
        'b' => {
            let mut p = BezPath::new();
            p.move_to((200.0, 100.0));
            p.line_to((800.0, 100.0));
            p.line_to((500.0, 700.0));
            p.close_path();
            Some(p)
        }
        'c' => Some(circle(500.0, 400.0, 250.0)),
        _ => None,
    }
}

/// The glyph id of `c` in [`test_colr`].
pub fn colr_glyph_id(c: char) -> u16 {
    glyph_id(&SPEC, c).expect("a TestColr character")
}

fn gid(c: char) -> GlyphId16 {
    GlyphId16::new(colr_glyph_id(c))
}

fn f2(v: f32) -> F2Dot14 {
    F2Dot14::from_f32(v)
}

fn w(v: i16) -> FWord {
    FWord::new(v)
}

fn line(extend: Extend, stops: &[(f32, u16, f32)]) -> ColorLine {
    let stops: Vec<ColorStop> = stops
        .iter()
        .map(|&(at, index, alpha)| ColorStop::new(f2(at), index, f2(alpha)))
        .collect();
    ColorLine::new(extend, stops.len() as u16, stops)
}

fn glyph(c: char, paint: Paint) -> Paint {
    Paint::glyph(paint, gid(c))
}

/// The `COLR` table (module docs).
fn colr() -> Vec<u8> {
    let radial = glyph(
        'a',
        Paint::radial_gradient(
            line(Extend::Pad, &[(0.0, 0, 1.0), (1.0, 1, 1.0)]),
            w(500),
            w(400),
            UfWord::new(0),
            w(500),
            w(400),
            UfWord::new(500),
        ),
    );
    let linear = glyph(
        'c',
        Paint::linear_gradient(
            line(Extend::Reflect, &[(0.0, 3, 1.0), (1.0, 0xFFFF, 1.0)]),
            w(100),
            w(0),
            w(500),
            w(0),
            w(100),
            w(100),
        ),
    );
    let multiplied = Paint::composite(
        glyph('c', Paint::solid(2, f2(1.0))),
        CompositeMode::Multiply,
        linear,
    );
    // Sweep from 180° to 270° (font values 0 and 0.5), padded.
    let sweep = glyph(
        'b',
        Paint::sweep_gradient(
            line(Extend::Pad, &[(0.0, 0, 1.0), (0.5, 3, 1.0), (1.0, 1, 1.0)]),
            w(500),
            w(400),
            f2(0.0),
            f2(0.5),
        ),
    );
    let rotated = Paint::rotate_around_center(sweep, f2(0.125), w(500), w(400));
    let ring = Paint::transform(
        glyph('c', Paint::solid(3, f2(1.0))),
        Affine2x3::new(
            Fixed::from_f64(0.5),
            Fixed::from_f64(0.0),
            Fixed::from_f64(0.0),
            Fixed::from_f64(0.5),
            Fixed::from_f64(450.0),
            Fixed::from_f64(350.0),
        ),
    );
    let lines_linear = glyph(
        'a',
        Paint::linear_gradient(
            line(Extend::Pad, &[(0.0, 0, 1.0), (1.0, 0xFFFF, 1.0)]),
            w(100),
            w(0),
            w(900),
            w(0),
            w(100),
            w(100),
        ),
    );
    let lines_radial = glyph(
        'c',
        Paint::radial_gradient(
            line(Extend::Repeat, &[(0.0, 1, 1.0), (0.5, 3, 1.0)]),
            w(500),
            w(400),
            UfWord::new(0),
            w(500),
            w(400),
            UfWord::new(100),
        ),
    );
    let layers = vec![
        radial,
        multiplied,
        rotated,
        ring,
        lines_linear,
        lines_radial,
    ];
    let mut table = Colr::new(
        1,
        Some(vec![BaseGlyph::new(gid(COLR_V0), 0, 2)]),
        Some(vec![Layer::new(gid('a'), 1), Layer::new(gid('c'), 0xFFFF)]),
        2,
    );
    let n = layers.len();
    table.layer_list = Some(LayerList::new(n as u32, layers)).into();
    table.base_glyph_list = Some(BaseGlyphList::new(
        2,
        vec![
            BaseGlyphPaint::new(gid(COLR_V1), Paint::colr_layers(4, 0)),
            BaseGlyphPaint::new(gid(COLR_LINES), Paint::colr_layers(2, 4)),
        ],
    ))
    .into();
    let clip = ClipBox::format_1(w(50), w(-50), w(950), w(850));
    table.clip_list = Some(ClipList::new(
        1,
        1,
        vec![Clip::new(gid(COLR_V1), gid(COLR_V1), clip)],
    ))
    .into();
    write_fonts::dump_table(&table).expect("a valid COLR table")
}

/// The `CPAL` table: one palette (module docs).
fn cpal() -> Vec<u8> {
    let colours = vec![
        ColorRecord::new(0, 204, 255, 255),
        ColorRecord::new(0, 102, 255, 255),
        ColorRecord::new(0, 32, 64, 255),
        ColorRecord::new(255, 102, 0, 128),
    ];
    let n = colours.len() as u16;
    write_fonts::dump_table(&Cpal::new(n, 1, n, Some(colours), vec![0]))
        .expect("a valid CPAL table")
}

/// `TestColr` (module docs).
pub fn test_colr() -> Vec<u8> {
    let (colr, cpal) = (colr(), cpal());
    assemble_with(
        &SPEC,
        None,
        None,
        Some(shape),
        &[(b"COLR", &colr), (b"CPAL", &cpal)],
    )
}

/// A `COLR` a renderer must refuse, or draw by the spec's edge rules ([`test_colr_hostile`]);
/// each paints [`COLR_V1`] (with a clip box from 50 to 950, −50 to 850).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hostile {
    /// The glyph's paint is `PaintColrGlyph` of itself.
    Cycle,
    /// Eight levels of `PaintColrLayers`, each of ten layers that are all the next level: 10⁸
    /// fills from 80 layer records.
    LayerFanOut,
    /// Forty nested `PaintComposite`s whose source and backdrop are one paint: 2⁴⁰ fills from
    /// a few hundred bytes.
    NestedComposite,
    /// The square under a ×30000 `PaintTransform`, inside a small clip box (100…300).
    HugeTransform,
    /// The usual `COLR` with no `CPAL`: the spec ignores `COLR` then.
    NoCpal,
    /// The square in palette orange, then the circle with a linear gradient whose `p0p1` is
    /// parallel to `p0p2` (degenerate: draws nothing).
    DegenerateLinear,
    /// The square filled with a solid yellow under a singular (all-zero) transform.
    SingularSolid,
    /// The square in orange, then a `PaintColrLayers(2, u32::MAX)`: its last index past every
    /// index (wraps on a 32-bit `usize`).
    LayerOverflow,
    /// 39 `PaintColrLayers` of 250 layers each, all one shared sweep gradient filling the clip
    /// box: 9,750 fills, under the operation budget, past the pixel-work budget at large sizes.
    SweepWork,
    /// The clip box in orange, then 200 radial fills each inside two nested clips (the square
    /// translated) whose intersection is empty: the inner square starts 3 units (0.3 px at
    /// 100 px) right of the outer's right edge, the pairs stepping 3 units along 100…700.
    /// Exactly nothing; snapped to pixels, most pairs are a one-pixel sliver.
    Straddle,
}

fn with_clip(mut table: Colr, clip: ClipBox) -> Vec<u8> {
    table.clip_list = Some(ClipList::new(
        1,
        1,
        vec![Clip::new(gid(COLR_V1), gid(COLR_V1), clip)],
    ))
    .into();
    write_fonts::dump_table(&table).expect("a valid COLR table")
}

fn v1_only(paint: Paint, layers: Vec<Paint>) -> Colr {
    let mut table = Colr::new(0, None, None, 0);
    if !layers.is_empty() {
        table.layer_list = Some(LayerList::new(layers.len() as u32, layers)).into();
    }
    table.base_glyph_list = Some(BaseGlyphList::new(
        1,
        vec![BaseGlyphPaint::new(gid(COLR_V1), paint)],
    ))
    .into();
    table
}

/// Forty nested `PaintComposite`s, written by hand: write-fonts would hold the 2⁴⁰ tree.
fn nested_composite() -> Vec<u8> {
    let mut out = Vec::new();
    // COLR version 1: no version 0 records; the BaseGlyphList right after the 34-byte header.
    out.extend(1u16.to_be_bytes());
    out.extend(0u16.to_be_bytes());
    out.extend(0u32.to_be_bytes());
    out.extend(0u32.to_be_bytes());
    out.extend(0u16.to_be_bytes());
    out.extend(34u32.to_be_bytes());
    out.extend([0u8; 16]);
    // BaseGlyphList: one record, its paint right after it (offset 10 from the list).
    out.extend(1u32.to_be_bytes());
    out.extend(colr_glyph_id(COLR_V1).to_be_bytes());
    out.extend(10u32.to_be_bytes());
    for _ in 0..40 {
        // PaintComposite: source and backdrop both the next paint (8 bytes on), source-over.
        out.extend([32, 0, 0, 8, 3, 0, 0, 8]);
    }
    // PaintGlyph of the square over a PaintSolid of palette entry 0.
    out.extend([10, 0, 0, 6]);
    out.extend(colr_glyph_id('a').to_be_bytes());
    out.extend([2, 0, 0, 0x40, 0x00]);
    out
}

/// `TestColr` with the `COLR` (and `CPAL`) of `case` (see [`Hostile`]).
pub fn test_colr_hostile(case: Hostile) -> Vec<u8> {
    let clip = || ClipBox::format_1(w(50), w(-50), w(950), w(850));
    let colr = match case {
        Hostile::Cycle => with_clip(v1_only(Paint::colr_glyph(gid(COLR_V1)), vec![]), clip()),
        Hostile::LayerFanOut => {
            let mut layers = Vec::new();
            for level in 0..8u32 {
                for _ in 0..10 {
                    layers.push(if level < 7 {
                        Paint::colr_layers(10, 10 * (level + 1))
                    } else {
                        glyph('a', Paint::solid(0, f2(1.0)))
                    });
                }
            }
            with_clip(v1_only(Paint::colr_layers(10, 0), layers), clip())
        }
        Hostile::NestedComposite => nested_composite(),
        Hostile::HugeTransform => {
            let big = Fixed::from_f64(30000.0);
            let zero = Fixed::from_f64(0.0);
            let paint = Paint::transform(
                glyph('a', Paint::solid(0, f2(1.0))),
                Affine2x3::new(big, zero, zero, big, zero, zero),
            );
            with_clip(
                v1_only(paint, vec![]),
                ClipBox::format_1(w(100), w(100), w(300), w(300)),
            )
        }
        Hostile::NoCpal => colr(),
        Hostile::DegenerateLinear => {
            let degenerate = glyph(
                'c',
                Paint::linear_gradient(
                    line(Extend::Pad, &[(0.0, 0, 1.0), (1.0, 3, 1.0)]),
                    w(100),
                    w(0),
                    w(500),
                    w(0),
                    w(900),
                    w(0),
                ),
            );
            let layers = vec![glyph('a', Paint::solid(1, f2(1.0))), degenerate];
            with_clip(v1_only(Paint::colr_layers(2, 0), layers), clip())
        }
        Hostile::LayerOverflow => {
            let layers = vec![
                glyph('a', Paint::solid(1, f2(1.0))),
                Paint::colr_layers(2, u32::MAX),
            ];
            with_clip(v1_only(Paint::colr_layers(2, 0), layers), clip())
        }
        Hostile::SweepWork => {
            let sweep = Paint::sweep_gradient(
                line(
                    Extend::Repeat,
                    &[(0.0, 0, 1.0), (0.5, 3, 1.0), (1.0, 1, 1.0)],
                ),
                w(500),
                w(400),
                f2(0.0),
                f2(1.0),
            );
            let mut layers: Vec<Paint> = (0..39).map(|_| Paint::colr_layers(250, 39)).collect();
            layers.extend((0..250).map(|_| sweep.clone()));
            with_clip(v1_only(Paint::colr_layers(39, 0), layers), clip())
        }
        Hostile::Straddle => {
            let radial = Paint::radial_gradient(
                line(Extend::Pad, &[(0.0, 0, 1.0), (1.0, 1, 1.0)]),
                w(500),
                w(400),
                UfWord::new(0),
                w(500),
                w(400),
                UfWord::new(400),
            );
            let mut layers = vec![Paint::solid(1, f2(1.0))];
            layers.extend((0..200i16).map(|k| {
                let inner = Paint::translate(glyph('a', radial.clone()), w(803), w(0));
                Paint::translate(glyph('a', inner), w(3 * k - 800), w(0))
            }));
            with_clip(v1_only(Paint::colr_layers(201, 0), layers), clip())
        }
        Hostile::SingularSolid => {
            let zero = Fixed::from_f64(0.0);
            let solid = Paint::transform(
                Paint::solid(0, f2(1.0)),
                Affine2x3::new(zero, zero, zero, zero, zero, zero),
            );
            with_clip(v1_only(glyph('a', solid), vec![]), clip())
        }
    };
    let cpal = cpal();
    let tables: Vec<(&[u8; 4], &[u8])> = if case == Hostile::NoCpal {
        vec![(b"COLR", &colr)]
    } else {
        vec![(b"COLR", &colr), (b"CPAL", &cpal)]
    };
    assemble_with(&SPEC, None, None, Some(shape), &tables)
}

/// The paint [`test_colr_work`] repeats: one kind of work of the painter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// A solid fill of the clip box.
    Solid,
    /// A padded linear gradient over the clip box.
    Linear,
    /// A padded radial gradient over the clip box.
    Radial,
    /// A sweep gradient over the clip box.
    Sweep,
    /// The square as a glyph clip, filled solid.
    Clip,
    /// A source-over `PaintComposite` of two solid fills (two layers).
    Composite,
}

/// `TestColr` whose [`COLR_V1`] paints `n` times (`n` ≤ 255) the paint of `kind` inside its
/// clip box (50…950, −50…850): to measure the painter's cost per pixel of each kind of work.
pub fn test_colr_work(kind: Work, n: u8) -> Vec<u8> {
    let stops = || line(Extend::Pad, &[(0.0, 0, 1.0), (0.5, 3, 1.0), (1.0, 1, 1.0)]);
    let paint = match kind {
        Work::Solid => Paint::solid(0, f2(1.0)),
        Work::Linear => Paint::linear_gradient(stops(), w(100), w(0), w(900), w(0), w(100), w(100)),
        Work::Radial => Paint::radial_gradient(
            stops(),
            w(500),
            w(400),
            UfWord::new(0),
            w(500),
            w(400),
            UfWord::new(500),
        ),
        Work::Sweep => Paint::sweep_gradient(stops(), w(500), w(400), f2(0.0), f2(1.0)),
        Work::Clip => glyph('a', Paint::solid(0, f2(1.0))),
        Work::Composite => Paint::composite(
            Paint::solid(0, f2(1.0)),
            CompositeMode::SrcOver,
            Paint::solid(1, f2(1.0)),
        ),
    };
    let layers = vec![paint; usize::from(n)];
    let colr = with_clip(
        v1_only(Paint::colr_layers(n, 0), layers),
        ClipBox::format_1(w(50), w(-50), w(950), w(850)),
    );
    let cpal = cpal();
    assemble_with(
        &SPEC,
        None,
        None,
        Some(shape),
        &[(b"COLR", &colr), (b"CPAL", &cpal)],
    )
}
