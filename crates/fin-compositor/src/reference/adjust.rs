//! Adjustment layers in the reference (6D Decision 10, [`crate::adjust`]): the effect chain on
//! a copy of the accumulation (premultiplied `f32`, at the target's size), each pixel then
//! mixed with the one below by the layer's weight in display-encoded values. A chain that ends
//! below the target's size is sampled back bilinearly at the pixel centre; otherwise each
//! pixel reads its own texel.

use fin_media::Size;

use super::mipchain::Image;
use crate::adjust::{Adjustment, mix};

pub(crate) fn draw(acc: &mut [[f32; 4]], target: Size, a: &Adjustment) {
    let (w, h) = (target.width as usize, target.height as usize);
    let below = Image {
        width: w,
        height: h,
        px: acc.to_vec(),
    };
    let (adjusted, delta) = super::stages::apply(&a.chain, below);
    debug_assert!(delta > 0 || (adjusted.width, adjusted.height) == (w, h));
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let s = if delta == 0 {
                adjusted.px[i]
            } else {
                let u = (x as f64 + 0.5) / w as f64;
                let v = (y as f64 + 0.5) / h as f64;
                adjusted.sample(u, v)
            };
            acc[i] = mix(acc[i], s, a.weight);
        }
    }
}
