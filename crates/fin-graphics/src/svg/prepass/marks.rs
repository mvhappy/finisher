//! Where usvg draws a shape's markers (#130 review, 1): usvg 0.49 converts a marker's content
//! again at each place it draws it (`parser/marker.rs`: a group per placement, kept), so the
//! reference graph charges a marker's text once per placement (`graph/walk.rs`). A shape (`path`,
//! `line`, `polyline`, `polygon`, `rect`, `circle`, `ellipse`) draws `marker-start` and
//! `marker-end` once each, and `marker-mid` at each segment of its path but the first and last
//! that is no close (`draw_markers`). Mid placements are counted only for the shapes a
//! `marker-mid` can be drawn on (`walk::under_mid`; #130 re-review, R1), at least as many as
//! usvg draws:
//! - a `path`'s `d` as usvg reads it (svgtypes' `SimplifyingPathParser` into tiny-skia's path
//!   builder), stopping where usvg stops (the first error), and counted without building it:
//!   the builder's verbs (a move after a move replaces it, a close after a close is dropped,
//!   and svgtypes adds a move after a close that a line or curve follows), each arc
//!   the cubics kurbo makes of it, counted one by one within [`MAX_ARC_CUBICS`] for the whole
//!   document (svgtypes builds every cubic of an arc before it yields the first, and a huge
//!   radius makes millions): past it, the path's placements are [`UNCOUNTED`];
//! - a `polyline`'s or `polygon`'s `points` by their numbers (at least svgtypes' count), and a
//!   `line` two;
//! - a `rect`, `circle` or `ellipse` [`UNCOUNTED`]: their arcs' subdivision depends on radii in
//!   resolved lengths (units, percentages, font sizes), which the pre-pass does not resolve, so a
//!   `marker-mid` there with any text is refused (markers without text cost nothing here).

use svgtypes::PathSegment as S;

use super::text::{MAX_TEXT_CHARS, numbers};

/// The `marker-mid` placements charged where they are not counted: past any bound once
/// multiplied by a character, and never overflowing (the walk saturates).
pub(crate) const UNCOUNTED: u64 = 1 << 32;

/// The arc cubics a document's paths are counted through: more placements than this of a
/// marker with any text is past [`MAX_TEXT_CHARS`] anyway.
pub(crate) const MAX_ARC_CUBICS: u64 = MAX_TEXT_CHARS;

/// The tolerance usvg's path parser subdivides arcs with (svgtypes 0.16, `path.rs`).
const ARC_TOLERANCE: f64 = 0.1;

/// The placements of a shape's markers: `(shapes, mids)`, its start and end markers once each and
/// its mid markers `mids` times (counted only when `mid`, a `marker-mid` can be drawn on it, with
/// `budget` arc cubics left); `(0, 0)` for an element that is no shape.
pub(crate) fn placements(e: usvg::roxmltree::Node, mid: bool, budget: &mut u64) -> (u64, u64) {
    let shape = matches!(
        e.tag_name().name(),
        "path" | "line" | "polyline" | "polygon" | "rect" | "circle" | "ellipse"
    );
    if !shape || !mid {
        return (u64::from(shape), 0);
    }
    // The most any attribute of that local name gives (whatever its namespace).
    let most = |name: &str, count: &mut dyn FnMut(&str) -> u64| {
        e.attributes()
            .filter(|a| a.name() == name)
            .map(|a| count(a.value()))
            .max()
            .unwrap_or(0)
    };
    let mids = match e.tag_name().name() {
        "path" => most("d", &mut |d| path_mids(d, budget)),
        "line" => 0,
        "polyline" => most("points", &mut |p| numbers(p).div_ceil(2)).saturating_sub(2),
        "polygon" => most("points", &mut |p| numbers(p).div_ceil(2) + 1).saturating_sub(2),
        _ => UNCOUNTED,
    };
    (1, mids)
}

/// tiny-skia's path verbs, as far as `draw_markers` tells them apart.
#[derive(Clone, Copy, PartialEq)]
enum Verb {
    Move,
    Draw,
    Close,
}

/// The verbs tiny-skia's path builder keeps (`path_builder.rs`), counted.
#[derive(Default)]
struct Verbs {
    len: u64,
    /// Verbs that are no close: the ones a mid marker is drawn at.
    open: u64,
    last: Option<Verb>,
}

impl Verbs {
    fn push(&mut self, v: Verb, times: u64) {
        let kept = match (self.last, v) {
            (Some(Verb::Move), Verb::Move) | (None | Some(Verb::Close), Verb::Close) => false,
            _ => times > 0,
        };
        if !kept {
            return;
        }
        self.len = self.len.saturating_add(times);
        if v != Verb::Close {
            self.open = self.open.saturating_add(times);
        }
        self.last = Some(v);
    }

    /// The mid placements: the open verbs but the first (a move) and the last.
    fn mids(&self) -> u64 {
        if self.len < 2 {
            return 0;
        }
        let last = u64::from(self.last != Some(Verb::Close));
        self.open.saturating_sub(1 + last)
    }
}

/// The mid marker placements usvg draws on path data `d` (see the module doc).
fn path_mids(d: &str, budget: &mut u64) -> u64 {
    let mut v = Verbs::default();
    // svgtypes' `SimplifyingPathParser` state: the current point, the subpath's start, and
    // whether the last segment it yielded is a close.
    let (mut x0, mut y0, mut mx, mut my, mut closed) = (0.0, 0.0, 0.0, 0.0, false);
    for segment in svgtypes::PathParser::from(d) {
        let Ok(segment) = segment else { break };
        if closed && !matches!(segment, S::MoveTo { .. } | S::ClosePath { .. }) {
            v.push(Verb::Move, 1);
            closed = false;
        }
        let at = |abs: bool, x: f64, y: f64| if abs { (x, y) } else { (x + x0, y + y0) };
        let to = match segment {
            S::MoveTo { abs, x, y } => {
                // A relative move after a close is from the subpath's start (where it ends).
                let (x, y) = match (abs, closed) {
                    (true, _) => (x, y),
                    (false, true) => (x + mx, y + my),
                    (false, false) => (x + x0, y + y0),
                };
                v.push(Verb::Move, 1);
                (mx, my, closed) = (x, y, false);
                Some((x, y))
            }
            S::LineTo { abs, x, y }
            | S::CurveTo { abs, x, y, .. }
            | S::SmoothCurveTo { abs, x, y, .. }
            | S::Quadratic { abs, x, y, .. }
            | S::SmoothQuadratic { abs, x, y } => {
                v.push(Verb::Draw, 1);
                Some(at(abs, x, y))
            }
            S::HorizontalLineTo { abs, x } => {
                v.push(Verb::Draw, 1);
                Some((if abs { x } else { x + x0 }, y0))
            }
            S::VerticalLineTo { abs, y } => {
                v.push(Verb::Draw, 1);
                Some((x0, if abs { y } else { y + y0 }))
            }
            S::EllipticalArc {
                abs,
                rx,
                ry,
                x_axis_rotation,
                large_arc,
                sweep,
                x,
                y,
            } => {
                let (x, y) = at(abs, x, y);
                let arc = kurbo::SvgArc {
                    from: kurbo::Point::new(x0, y0),
                    to: kurbo::Point::new(x, y),
                    radii: kurbo::Vec2::new(rx, ry),
                    x_rotation: x_axis_rotation.to_radians(),
                    large_arc,
                    sweep,
                };
                match kurbo::Arc::from_svg_arc(&arc) {
                    None => {
                        v.push(Verb::Draw, 1);
                        Some((x, y))
                    }
                    Some(arc) => {
                        // Counted one by one: where the last ends is where the next starts. The
                        // public `Shape` iterator (a move, then the cubics svgtypes' own
                        // `to_cubic_beziers` makes: kurbo's `append_iter`, whose type is hidden).
                        let (mut n, mut end) = (0u64, None);
                        for el in kurbo::Shape::path_elements(&arc, ARC_TOLERANCE).skip(1) {
                            if *budget == 0 {
                                return UNCOUNTED;
                            }
                            (n, *budget) = (n + 1, *budget - 1);
                            if let kurbo::PathEl::CurveTo(_, _, p) = el {
                                end = Some((p.x, p.y));
                            }
                        }
                        v.push(Verb::Draw, n);
                        end
                    }
                }
            }
            S::ClosePath { .. } => {
                if !closed {
                    v.push(Verb::Close, 1);
                    closed = true;
                    Some((mx, my))
                } else {
                    None
                }
            }
        };
        if let Some((x, y)) = to {
            (x0, y0) = (x, y);
        }
    }
    v.mids()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An arc's mid placements are its cubics as usvg's own path parser makes them (svgtypes'
    /// `SimplifyingPathParser`, kurbo's `to_cubic_beziers` at its tolerance), one per segment
    /// but the last: counted through kurbo's public `Shape` iterator, the count fails here if
    /// kurbo's subdivision or svgtypes' tolerance drift apart (#584).
    #[test]
    fn arc_cubics_are_svgtypes_own() {
        for d in [
            "M0 0 A10 10 0 0 1 20 0",
            "M0 0 A10 10 0 1 1 20 0",
            "M0 0 A100 50 30 1 0 150 80",
            "M5 5 a1e4 1e4 0 1 1 1 1",
            "M0 0 A1e6 3 45 1 1 2e6 0",
            "M0 0 A0.01 0.01 0 0 1 0.02 0",
            "M0 0 A0 10 0 0 1 20 0",
        ] {
            use svgtypes::SimplePathSegment as P;
            let (mut drawn, mut cubics) = (0u64, 0u64);
            for s in svgtypes::SimplifyingPathParser::from(d) {
                match s.unwrap() {
                    P::MoveTo { .. } => {}
                    P::CurveTo { .. } => (drawn, cubics) = (drawn + 1, cubics + 1),
                    _ => drawn += 1,
                }
            }
            let mut budget = MAX_ARC_CUBICS;
            assert_eq!(path_mids(d, &mut budget), drawn.saturating_sub(1), "{d}");
            assert_eq!(MAX_ARC_CUBICS - budget, cubics, "{d}");
        }
    }
}
