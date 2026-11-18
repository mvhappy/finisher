//! The glyph outline's stroke (plan 6D Decision 18): a caption's `stroke.width` is how far the
//! outline reaches **outside** the glyph, in frame px (`eval::layout_width`: "a stroked glyph
//! may reach past the box by the stroke's width"). It is drawn under the fill, so zeno strokes
//! the outline centred at twice that width, with round joins and caps (glyph contours are
//! closed, so caps never show), and the fill covers the inner half.

use zeno::{Cap, Join, Stroke};

/// The zeno stroke of `full_width` output px (twice the outline's reach).
pub(crate) fn style(full_width: f32) -> Stroke<'static> {
    let mut s = Stroke::new(full_width);
    s.join(Join::Round).cap(Cap::Round);
    s
}

#[cfg(test)]
mod tests {
    use zeno::{Command, Fill, PathBuilder, Scratch, Style};

    use crate::raster::Mask;

    /// A 10 px square stroked 3 px out (6 px wide) covers 3 px around it, rounded at the
    /// corners: the corner pixel's coverage is the quarter disc's, not the square's.
    #[test]
    fn stroke_reaches_out_by_half_its_width() {
        let mut path: Vec<Command> = Vec::new();
        path.add_rect((10.0, 10.0), 10.0, 10.0);
        let mut scratch = Scratch::new();
        let m = Mask::render(&path[..], Style::Stroke(super::style(6.0)), &mut scratch);
        assert_eq!((m.left, m.top, m.width, m.height), (7, 7, 16, 16));
        let at = |x: usize, y: usize| m.data[y * 16 + x];
        assert_eq!(at(1, 8), 255, "inside the outline, left of the square");
        assert!(
            at(0, 0) < 64,
            "the round join cuts the corner: {}",
            at(0, 0)
        );
        let fill = Mask::render(&path[..], Style::Fill(Fill::NonZero), &mut scratch);
        assert_eq!(
            (fill.left, fill.top, fill.width, fill.height),
            (10, 10, 10, 10)
        );
    }
}
