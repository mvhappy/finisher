//! Where usvg draws a shape's markers (#130 review, 1): usvg 0.49 converts a marker's content
//! again at each place it draws it (`parser/marker.rs`: a group per placement, kept), so the
//! reference graph charges a marker's text once per placement (`graph/walk.rs`). A shape (`path`,
//! `line`, `polyline`, `polygon`, `rect`, `circle`, `ellipse`) draws `marker-start` and
//! `marker-end` once each, and `marker-mid` at each segment of its path but the first and last
//! (`draw_markers`); this counts at least as many segments as usvg's path has:
//! - a `path`'s `d` read by the parser usvg reads it with (svgtypes' `SimplifyingPathParser`,
//!   which turns each arc into the cubics kurbo makes of it), stopping where usvg stops (the first
//!   error; its first segment is a move), plus one more for each `Z` (tiny-skia's path builder
//!   adds a move after a close that a line or curve follows);
//! - a `polyline`'s or `polygon`'s `points` by their numbers (at least svgtypes' count), and a
//!   `line` two;
//! - a `rect`, `circle` or `ellipse` [`UNCOUNTED`]: their arcs' subdivision depends on radii in
//!   resolved lengths (units, percentages, font sizes), which the pre-pass does not resolve, so a
//!   `marker-mid` there with any text is refused (markers without text cost nothing here).

use super::text::numbers;

/// The `marker-mid` placements charged where they are not counted: past any bound once
/// multiplied by a character, and never overflowing (the walk saturates).
pub(crate) const UNCOUNTED: u64 = 1 << 32;

/// The placements of a shape's markers: `(shapes, mids)`, its start and end markers once each and
/// its mid markers `mids` times; `(0, 0)` for an element that is no shape.
pub(crate) fn placements(e: usvg::roxmltree::Node) -> (u64, u64) {
    // The most any attribute of that local name gives (whatever its namespace).
    let most = |name: &str, count: &dyn Fn(&str) -> u64| {
        e.attributes()
            .filter(|a| a.name() == name)
            .map(|a| count(a.value()))
            .max()
            .unwrap_or(0)
    };
    let segments = match e.tag_name().name() {
        "path" => most("d", &path_segments),
        "line" => 2,
        "polyline" => most("points", &|p| numbers(p).div_ceil(2)),
        "polygon" => most("points", &|p| numbers(p).div_ceil(2) + 1),
        "rect" | "circle" | "ellipse" => return (1, UNCOUNTED),
        _ => return (0, 0),
    };
    (1, segments.saturating_sub(2))
}

/// The segments of path data `d` as usvg's path has them, or more (see the module doc).
fn path_segments(d: &str) -> u64 {
    let mut n = 0u64;
    for segment in usvg_path_parser(d) {
        match segment {
            Ok(svgtypes::SimplePathSegment::ClosePath) => n = n.saturating_add(2),
            Ok(_) => n = n.saturating_add(1),
            Err(_) => break,
        }
    }
    n
}

/// The parser usvg 0.49 reads `d` with (`parser/shapes.rs`).
fn usvg_path_parser(d: &str) -> svgtypes::SimplifyingPathParser<'_> {
    svgtypes::SimplifyingPathParser::from(d)
}
