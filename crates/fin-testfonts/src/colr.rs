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

fn advance(c: char) -> u16 {
    if c == COLR_V1 || c == COLR_V0 {
        1000
    } else {
        500
    }
}

const SPEC: Spec = Spec {
    family: "TestColr",
    weight: 400,
    italic: false,
    chars: "abc \u{1F600}\u{1F601}",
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
    let layers = vec![radial, multiplied, rotated, ring];
    let mut table = Colr::new(
        1,
        Some(vec![BaseGlyph::new(gid(COLR_V0), 0, 2)]),
        Some(vec![Layer::new(gid('a'), 1), Layer::new(gid('c'), 0xFFFF)]),
        2,
    );
    let n = layers.len();
    table.layer_list = Some(LayerList::new(n as u32, layers)).into();
    table.base_glyph_list = Some(BaseGlyphList::new(
        1,
        vec![BaseGlyphPaint::new(
            gid(COLR_V1),
            Paint::colr_layers(n as u8, 0),
        )],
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
