//! The paint graph's transforms and gradient brushes, as the `COLR` spec builds them (module
//! docs of [`super::walk`]): `libm` trigonometry, the linear gradient's `p2` projected, stops
//! normalised, the degenerate cases drawing nothing.

use skrifa::raw::tables::colr::{ColorLine, Extend, VarColorLine};

use super::Affine;
use super::walk::{Brush, Stop};

/// A half-turn count (F2Dot14 × 180°) in radians.
pub(super) fn turns(v: f32) -> f32 {
    v * core::f32::consts::PI
}

pub(super) fn rotate(angle: f32, c: Option<(f32, f32)>) -> Affine {
    let (s, k) = (libm::sinf(turns(angle)), libm::cosf(turns(angle)));
    let (dx, dy) = c.map_or((0.0, 0.0), |(x, y)| {
        (s * y + (1.0 - k) * x, -s * x + (1.0 - k) * y)
    });
    Affine([k, s, -s, k, dx, dy])
}

pub(super) fn scale(sx: f32, sy: f32, c: Option<(f32, f32)>) -> Affine {
    let (dx, dy) = c.map_or((0.0, 0.0), |(x, y)| (x - sx * x, y - sy * y));
    Affine([sx, 0.0, 0.0, sy, dx, dy])
}

pub(super) fn skew(ax: f32, ay: f32, c: Option<(f32, f32)>) -> Affine {
    let (tx, ty) = (libm::tanf(turns(ax)), libm::tanf(turns(ay)));
    let (dx, dy) = c.map_or((0.0, 0.0), |(x, y)| (tx * y, -ty * x));
    Affine([1.0, ty, -tx, 1.0, dx, dy])
}

/// A color line's stops sorted by offset (`None`: no stops, nothing to draw).
pub(super) fn stops_of(line: &ColorLine<'_>) -> (Vec<Stop>, Extend) {
    let mut s: Vec<Stop> = line
        .color_stops()
        .iter()
        .map(|c| Stop {
            offset: c.stop_offset().to_f32(),
            index: c.palette_index(),
            alpha: c.alpha().to_f32(),
        })
        .collect();
    s.sort_by(|a, b| {
        a.offset
            .partial_cmp(&b.offset)
            .unwrap_or(core::cmp::Ordering::Equal)
    });
    (s, line.extend())
}

pub(super) fn var_stops_of(line: &VarColorLine<'_>) -> (Vec<Stop>, Extend) {
    let mut s: Vec<Stop> = line
        .color_stops()
        .iter()
        .map(|c| Stop {
            offset: c.stop_offset().to_f32(),
            index: c.palette_index(),
            alpha: c.alpha().to_f32(),
        })
        .collect();
    s.sort_by(|a, b| {
        a.offset
            .partial_cmp(&b.offset)
            .unwrap_or(core::cmp::Ordering::Equal)
    });
    (s, line.extend())
}

/// Normalises `stops` to 0…1 (as skrifa does): `(first, last)` offsets, the stops rescaled; a
/// one-offset line is padded with a stop one further (pad) or draws nothing (repeat, reflect).
pub(super) fn normalise(stops: &mut Vec<Stop>, extend: Extend) -> Option<(f32, f32)> {
    let (first, last) = (stops.first()?.offset, stops.last()?.offset);
    let mut range = last - first;
    if range == 0.0 {
        if extend != Extend::Pad {
            return None;
        }
        let mut extra = *stops.last()?;
        extra.offset += 1.0;
        stops.push(extra);
        range = 1.0;
    }
    if !range.is_finite() {
        return None;
    }
    for s in stops.iter_mut() {
        s.offset = (s.offset - first) / range;
    }
    Some((first, first + range))
}

pub(super) fn lerp(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// The linear brush (module docs): `None` when degenerate or without stops.
pub(super) fn linear(p: [f32; 6], mut stops: Vec<Stop>, extend: Extend) -> Option<Brush> {
    let (p0, p1, p2) = ((p[0], p[1]), (p[2], p[3]), (p[4], p[5]));
    let (v1, v2) = ((p1.0 - p0.0, p1.1 - p0.1), (p2.0 - p0.0, p2.1 - p0.1));
    if p1 == p0 || p2 == p0 || v1.0 * v2.1 - v1.1 * v2.0 == 0.0 {
        return None;
    }
    // p3: p0p1 projected onto the perpendicular to p0p2 through p0 (nanoemoji's note).
    let perp = (v2.1, -v2.0);
    let len2 = perp.0 * perp.0 + perp.1 * perp.1;
    let k = (v1.0 * perp.0 + v1.1 * perp.1) / len2;
    let p3 = (p0.0 + perp.0 * k, p0.1 + perp.1 * k);
    let (a, b) = normalise(&mut stops, extend)?;
    Some(Brush::Linear {
        p0: lerp(p0, p3, a),
        p1: lerp(p0, p3, b),
        stops,
        extend,
    })
}

pub(super) fn radial(
    c0: (f32, f32),
    r0: f32,
    c1: (f32, f32),
    r1: f32,
    mut stops: Vec<Stop>,
    extend: Extend,
) -> Option<Brush> {
    let (a, b) = normalise(&mut stops, extend)?;
    Some(Brush::Radial {
        c0: lerp(c0, c1, a),
        r0: r0 + (r1 - r0) * a,
        c1: lerp(c0, c1, b),
        r1: r0 + (r1 - r0) * b,
        stops,
        extend,
    })
}

pub(super) fn sweep(
    c: (f32, f32),
    start: f32,
    end: f32,
    mut stops: Vec<Stop>,
    extend: Extend,
) -> Option<Brush> {
    // OpenType 1.9.1: the angle values are half-turns shifted by 180°.
    let (s, e) = (start * 180.0 + 180.0, end * 180.0 + 180.0);
    if s == e && extend != Extend::Pad {
        return None;
    }
    let (a, b) = normalise(&mut stops, extend)?;
    Some(Brush::Sweep {
        c,
        start: s + (e - s) * a,
        end: s + (e - s) * b,
        stops,
        extend,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degenerate_linear_gradients_draw_nothing() {
        let stops = vec![
            Stop {
                offset: 0.0,
                index: 0,
                alpha: 1.0,
            },
            Stop {
                offset: 1.0,
                index: 1,
                alpha: 1.0,
            },
        ];
        // p1 = p0, p2 = p0, p0p1 parallel to p0p2.
        for p in [
            [0.0, 0.0, 0.0, 0.0, 0.0, 10.0],
            [0.0, 0.0, 10.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 10.0, 0.0, 20.0, 0.0],
        ] {
            assert_eq!(linear(p, stops.clone(), Extend::Pad), None, "{p:?}");
        }
        // p2 perpendicular: p1 kept.
        let Some(Brush::Linear { p0, p1, .. }) =
            linear([0.0, 0.0, 10.0, 0.0, 0.0, 10.0], stops, Extend::Pad)
        else {
            panic!("a gradient")
        };
        assert_eq!((p0, p1), ((0.0, 0.0), (10.0, 0.0)));
    }

    #[test]
    fn stops_normalise_as_the_spec_says() {
        let mut s = vec![
            Stop {
                offset: 0.25,
                index: 0,
                alpha: 1.0,
            },
            Stop {
                offset: 0.75,
                index: 1,
                alpha: 1.0,
            },
        ];
        assert_eq!(normalise(&mut s, Extend::Repeat), Some((0.25, 0.75)));
        assert_eq!((s[0].offset, s[1].offset), (0.0, 1.0));
        let mut one = vec![Stop {
            offset: 0.5,
            index: 0,
            alpha: 1.0,
        }];
        assert_eq!(normalise(&mut one.clone(), Extend::Reflect), None);
        assert_eq!(normalise(&mut one, Extend::Pad), Some((0.5, 1.5)));
    }

    #[test]
    fn rotations_and_skews_use_libm() {
        let r = rotate(0.5, None); // 90°
        assert!((r.0[0]).abs() < 1e-6 && (r.0[1] - 1.0).abs() < 1e-6);
        let (x, y) = rotate(0.5, Some((10.0, 0.0))).apply(10.0, 0.0);
        assert!(
            (x - 10.0).abs() < 1e-4 && y.abs() < 1e-4,
            "the centre stays"
        );
        let k = skew(0.25, 0.0, None); // 45° in x
        assert!((k.0[2] + 1.0).abs() < 1e-6);
    }
}
