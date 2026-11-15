//! The reference's `colorAdjust` pass (6D Decision 6): the arithmetic of `colour_adjust.wgsl`
//! in scalar `f32`, in the same order, from the uniforms `stages/colour_adjust.rs` built:
//! `[2^exposure, gain r, gain g, gain b, saturation, 1 + contrast, …]`. Each texel is
//! un-premultiplied (`a > 0 ? c / a : 0`), adjusted on straight colour and re-premultiplied by
//! its unchanged alpha. Contrast's result is clamped at 0 (values above 1 kept).

use fin_media::colour::convert::{from_linear, to_linear};

use super::mipchain::Image;
use super::stages::Pass;

pub(crate) fn pass(step: &Pass<'_>) -> Image {
    let u = &step.pass.uniforms;
    let (k, gain, sat, con) = (u[0], [u[1], u[2], u[3]], u[4], u[5]);
    let px = step
        .src
        .px
        .iter()
        .map(|p| {
            let a = p[3];
            let mut l = [0.0f32; 3];
            for c in 0..3 {
                let s = if a > 0.0 { p[c] / a } else { 0.0 };
                l[c] = to_linear(s) * k * gain[c];
            }
            let y = 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
            let mut out = [0.0f32, 0.0, 0.0, a];
            for c in 0..3 {
                let v = (y + (l[c] - y) * sat).max(0.0);
                out[c] = ((from_linear(v) - 0.5) * con + 0.5).max(0.0) * a;
            }
            out
        })
        .collect();
    Image {
        width: step.src.width,
        height: step.src.height,
        px,
    }
}
