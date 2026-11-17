//! A part picture's matte domain (`super`'s module docs, **Parts**, 6D Task 20): where its
//! alpha, choke and feather passes run so they filter the matte as the whole display box
//! would.

use fin_media::Size;

/// The longest axis a part picture's matte domain extends to ([`Domain`]; WebGPU's default
/// `maxTextureDimension2D`).
pub const MAX_DOMAIN: u32 = 8192;

/// A part picture's matte domain (`super`'s module docs, **Parts**): the input's texel grid extended
/// by `before` texels before it on each axis (x, y), `size` texels in all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Domain {
    pub before: [u32; 2],
    pub size: Size,
}

/// The texels of `input`'s grid (centres inside) before and after it on each axis, out to the
/// edge of the display box that `affine` (texel centre → matte px) maps onto the matte's
/// `[0, w] × [0, h]`; `None` for a singular map. At most [`MAX_DOMAIN`] each.
pub(super) fn box_texels(affine: &[f64; 6], matte: Size, input: Size) -> Option<[[u64; 2]; 2]> {
    let [a, b, c, d, e, f] = *affine;
    let det = a * e - b * d;
    if !(det.is_finite() && det != 0.0) {
        return None;
    }
    let (mw, mh) = (
        f64::from(matte.width.max(1)),
        f64::from(matte.height.max(1)),
    );
    let back = |mx: f64, my: f64| {
        let (u, v) = (mx - c, my - f);
        [(e * u - b * v) / det, (a * v - d * u) / det]
    };
    let corners = [back(0.0, 0.0), back(mw, 0.0), back(0.0, mh), back(mw, mh)];
    let texels = |v: f64| {
        let n = (v + 0.5).floor();
        if n.is_nan() || n <= 0.0 {
            0
        } else {
            (n as u64).min(u64::from(MAX_DOMAIN))
        }
    };
    let len = [input.width, input.height].map(f64::from);
    Some([0, 1].map(|k| {
        let lo = corners.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
        let hi = corners
            .iter()
            .map(|p| p[k])
            .fold(f64::NEG_INFINITY, f64::max);
        [texels(-lo), texels(hi - len[k])]
    }))
}

/// The domain reaching `reach` texels either side of `input` on each axis within the box's
/// `room` ([`box_texels`]), the texels before it a multiple of `step` from the box's first
/// when the box is not reached, at most [`MAX_DOMAIN`] long (or the input's length).
pub(super) fn domain(input: Size, room: [[u64; 2]; 2], reach: [u64; 2], step: u64) -> Domain {
    let [x, y] = [0, 1].map(|k| {
        let len = u64::from([input.width, input.height][k]);
        let [avail, after] = room[k];
        let mut before = if reach[k] >= avail {
            avail
        } else {
            reach[k] + (avail - reach[k]) % step
        };
        let mut after = reach[k].min(after);
        let cap = u64::from(MAX_DOMAIN).max(len);
        after = after.min(cap.saturating_sub(len + before));
        before = before.min(cap - len - after);
        (before as u32, (len + before + after) as u32)
    });
    Domain {
        before: [x.0, y.0],
        size: Size::new(x.1, y.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::RectF64;
    use crate::placement::{matte_mapping, part_in_display};
    use fin_media::Rotation;

    /// The box texels around a 1:1 part at frame px `(x, y, w, h)` of a 200 × 100 frame, its
    /// coded picture turned by `rotation` (`w × h` coded texels shown `h × w` at 90°).
    fn room(x: f64, y: f64, w: u32, h: u32, rotation: Rotation) -> [[u64; 2]; 2] {
        let frame = Size::new(200, 100);
        let input = Size::new(w, h);
        let shown = match rotation {
            Rotation::R90 | Rotation::R270 => (h, w),
            _ => (w, h),
        };
        let r = RectF64 {
            x,
            y,
            width: f64::from(shown.0),
            height: f64::from(shown.1),
        };
        let a = matte_mapping(rotation, input, frame, Some(part_in_display(r, frame)));
        box_texels(&a, frame, input).unwrap()
    }

    /// Out to the box's edges: texels whose centres lie in it, none past it, along the coded
    /// picture's axes.
    #[test]
    fn box_texels_reach_the_box_edges() {
        assert_eq!(
            room(90.0, 40.0, 10, 10, Rotation::R0),
            [[90, 100], [40, 50]]
        );
        assert_eq!(room(0.0, 0.0, 200, 100, Rotation::R0), [[0, 0], [0, 0]]);
        // A part half a texel off the grid: the half-texel at each edge has its centre on it.
        assert_eq!(room(10.5, 0.0, 20, 100, Rotation::R0)[0], [11, 170]);
        assert_eq!(room(10.4, 0.0, 20, 100, Rotation::R0)[0], [10, 170]);
        // At 90° coded x runs down the display (from its top) and coded y leftwards along it
        // (from its right): a 20 × 10 coded part shown at (90, 40)–(100, 60).
        assert_eq!(
            room(90.0, 40.0, 20, 10, Rotation::R90),
            [[40, 40], [100, 90]]
        );
        let singular = [0.0; 6];
        assert_eq!(
            box_texels(&singular, Size::new(4, 4), Size::new(2, 2)),
            None
        );
    }

    /// The reach either side, cut at the box; the texels before a multiple of the mip step
    /// from the box's first when the box is not reached; at most `MAX_DOMAIN` long.
    #[test]
    fn domain_reach_alignment_and_cap() {
        let input = Size::new(10, 10);
        let room = [[90, 100], [40, 50]];
        let d = domain(input, room, [3, 3], 1);
        assert_eq!((d.before, d.size), ([3, 3], Size::new(16, 16)));
        // Past the box on both sides: the box itself.
        let d = domain(input, room, [500, 500], 8);
        assert_eq!((d.before, d.size), ([90, 40], Size::new(200, 100)));
        // Step 8: 90 − before and 40 − before are multiples of 8.
        let d = domain(input, room, [20, 20], 8);
        assert_eq!(d.before, [26, 24]);
        assert_eq!(d.size, Size::new(26 + 10 + 20, 24 + 10 + 20));
        // The cap.
        let d = domain(input, [[9000, 9000], [0, 0]], [9000, 0], 1);
        assert_eq!(d.size.width, MAX_DOMAIN);
        assert_eq!(d.before[0], MAX_DOMAIN - 10);
        let wide = Size::new(MAX_DOMAIN + 5, 1);
        let d = domain(wide, [[3, 3], [0, 0]], [3, 0], 1);
        assert_eq!((d.before, d.size), ([0, 0], wide));
    }
}
