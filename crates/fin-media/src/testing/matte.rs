//! A moving circle's alpha (6D Task 17): the frames `media.testMatteProducer` writes and the
//! matte tests compare a decoded matte against. Full range: 255 inside, 0 outside, a one-pixel
//! ramp at the edge.

use crate::info::Size;

/// The circle at frame `i`: centre `(x, y)` and radius in pixels. It moves 3 px a frame from a
/// quarter of the width across half of it, and back, on the middle line; the radius is a
/// quarter of the shorter side.
pub fn circle(size: Size, i: u32) -> (f64, f64, f64) {
    let (w, h) = (f64::from(size.width), f64::from(size.height));
    let span = (size.width / 2).max(1);
    let step = (i * 3) % (2 * span);
    let along = if step < span { step } else { 2 * span - step };
    (w / 4.0 + f64::from(along), h / 2.0, w.min(h) / 4.0)
}

/// How far pixel `(x, y)`'s centre is from frame `i`'s circle edge, in pixels.
pub fn circle_edge_distance(size: Size, i: u32, x: u32, y: u32) -> f64 {
    let (cx, cy, r) = circle(size, i);
    let (dx, dy) = (f64::from(x) + 0.5 - cx, f64::from(y) + 0.5 - cy);
    ((dx * dx + dy * dy).sqrt() - r).abs()
}

/// Frame `i`'s alpha, `gray8`, row-major and tight.
pub fn moving_circle(size: Size, i: u32) -> Vec<u8> {
    let (cx, cy, r) = circle(size, i);
    let mut out = Vec::with_capacity(size.width as usize * size.height as usize);
    for y in 0..size.height {
        for x in 0..size.width {
            let (dx, dy) = (f64::from(x) + 0.5 - cx, f64::from(y) + 0.5 - cy);
            let a = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            out.push((a * 255.0).round() as u8);
        }
    }
    out
}
