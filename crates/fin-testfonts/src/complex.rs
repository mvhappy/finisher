//! `TestComplex`: rectangles like `TestSans`'s, but [`COMPLEX_CHAR`] is a star of [`COMPLEX_POINTS`]
//! on-curve points (a many-point glyph, as CJK ones and `☃` in real fonts are), for bounds that
//! depend on a glyph's outline (the SVG text bound, #130).

use crate::{Spec, assemble_with};

/// The many-point glyph's character.
pub const COMPLEX_CHAR: char = '☃';
/// Its outline's points (one closed contour of straight lines).
pub const COMPLEX_POINTS: usize = 1000;

/// `TestComplex` Regular: ASCII letters, digits, a little punctuation and [`COMPLEX_CHAR`].
pub const COMPLEX: Spec = Spec {
    family: "TestComplex",
    weight: 400,
    italic: false,
    chars: concat!(
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 .,!'",
        "☃"
    ),
    advance: |_| 600,
    ink: None,
};

/// A star around (300, 350): every other point on the outer radius.
fn star(c: char) -> Option<kurbo::BezPath> {
    if c != COMPLEX_CHAR {
        return None;
    }
    let mut path = kurbo::BezPath::new();
    for i in 0..COMPLEX_POINTS {
        let a = std::f64::consts::TAU * i as f64 / COMPLEX_POINTS as f64;
        let r = if i % 2 == 0 { 280.0 } else { 200.0 };
        let p = kurbo::Point::new((300.0 + r * a.cos()).round(), (350.0 + r * a.sin()).round());
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close_path();
    Some(path)
}

pub fn test_complex() -> Vec<u8> {
    assemble_with(&COMPLEX, None, None, Some(star), &[])
}
