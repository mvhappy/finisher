//! The reference's `blur` stage (6D Task 11, Decision 8): `blur.wgsl`'s two passes on the
//! premultiplied `f32` picture, from the taps in the pass's uniforms (built once in
//! `stages/blur.rs`): each texel `centre·w₀ + Σᵢ (left_i + right_i)·wᵢ` along the pass's axis,
//! in that order, samples outside the picture clamped to its edge. Render float rules: scalar
//! `f32`, fixed order, no fused multiply-add.

use super::mipchain::Image;
use super::stages::Pass;
use crate::stages::blur::uniform_taps;

pub(crate) fn pass(step: &Pass<'_>) -> Image {
    let src = step.src;
    let (w, h) = (src.width, src.height);
    debug_assert_eq!(
        (w, h),
        (step.size.width as usize, step.size.height as usize)
    );
    let horizontal = match step.pass.shader().expect("a shader pass").entry {
        "fs_blur_h" => true,
        "fs_blur_v" => false,
        other => unreachable!("no blur entry {other}"),
    };
    let taps = uniform_taps(&step.pass.uniforms);
    let at = |x: usize, y: usize, i: usize, ahead: bool| -> [f32; 4] {
        let (x, y) = if horizontal {
            let x = if ahead {
                (x + i).min(w - 1)
            } else {
                x.saturating_sub(i)
            };
            (x, y)
        } else {
            let y = if ahead {
                (y + i).min(h - 1)
            } else {
                y.saturating_sub(i)
            };
            (x, y)
        };
        src.px[y * w + x]
    };
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let c = src.px[y * w + x];
            let mut acc = c.map(|v| v * taps[0]);
            for (i, &t) in taps.iter().enumerate().skip(1) {
                let (a, b) = (at(x, y, i, false), at(x, y, i, true));
                for k in 0..4 {
                    acc[k] += (a[k] + b[k]) * t;
                }
            }
            px.push(acc);
        }
    }
    Image {
        width: w,
        height: h,
        px,
    }
}
