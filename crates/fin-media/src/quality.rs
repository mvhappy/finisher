//! Picture quality measures (sub-project 6E plan Task 1): PSNR and SSIM, shared by the export's
//! own verification in the worker (Decision 15: the first and last frames against the NV12 the
//! encoder was given) and the T5 tests (spec §13.2), so both use one definition. Moved from
//! `fin-workers`' test support (`tests/media_support/mod.rs`), which re-exports them.
//!
//! 6F Task 18 adds T2's measure (6F Decision 20 (2), spec §13.2): [`psnr_rgba8`] over all four
//! channels of two straight RGBA8 images, and [`unpremultiply_rgba8_thorvg`], thorvg's own
//! un-premultiplying rule, which turns native thorvg's premultiplied answer into the straight
//! buffer dotlottie-web hands out, so the two are compared as dotlottie-web gives them.
//!
//! Not a hashed render module: these measure, they never feed a plan or a picture.

use crate::Size;

/// PSNR in dB over the colour channels of two RGBA8 images (infinite when equal).
pub fn psnr_rgb(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let (mut sq, mut n) = (0f64, 0f64);
    // Every fourth byte is alpha.
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if i % 4 != 3 {
            sq += (f64::from(*x) - f64::from(*y)).powi(2);
            n += 1.0;
        }
    }
    psnr_of(sq, n)
}

/// PSNR in dB over every sample, alpha included, of two RGBA8 images (T2: both straight, of one
/// size); infinite when equal. Panics on buffers of different lengths or not whole pixels.
pub fn psnr_rgba8(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len(), "two RGBA8 images of one size");
    assert_eq!(a.len() % 4, 0, "whole RGBA8 pixels");
    let sq: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| (f64::from(*x) - f64::from(*y)).powi(2))
        .sum();
    psnr_of(sq, a.len() as f64)
}

/// Un-premultiplies RGBA8 in place exactly as thorvg's `UNPREMULTIPLY` does
/// (`src/renderer/cpu_engine/tvgSwCommon.h` at v1.1.3, the rule behind dotlottie-web's straight
/// `ABGR8888S` buffer): a pixel of alpha 0 or 255 is kept as it is (colour included); otherwise
/// each colour sample `p` becomes `min(⌊p · 255 / a⌋, 255)`, rounded down. Alpha is kept. Panics
/// on a buffer that is not whole pixels.
pub fn unpremultiply_rgba8_thorvg(rgba: &mut [u8]) {
    assert_eq!(rgba.len() % 4, 0, "whole RGBA8 pixels");
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        if a == 0 || a == 255 {
            continue;
        }
        for c in &mut px[..3] {
            *c = (u32::from(*c) * 255 / a).min(255) as u8;
        }
    }
}

/// PSNR in dB over every sample of two NV12 frames of `size`, luma and chroma pooled (each sample
/// counts once, so 4:2:0 weighs Y, U and V 4:1:1); infinite when equal. The planes are passed as
/// slices because `Nv12Frame` is `fin-compositor`'s: `y` is `width × height` bytes, `uv` is
/// `⌈width/2⌉ × ⌈height/2⌉` interleaved U, V pairs. Panics on a plane of the wrong size.
pub fn psnr_nv12(size: Size, a_y: &[u8], a_uv: &[u8], b_y: &[u8], b_uv: &[u8]) -> f64 {
    let (w, h) = (size.width as usize, size.height as usize);
    let chroma = 2 * w.div_ceil(2) * h.div_ceil(2);
    for (name, plane, want) in [
        ("a luma", a_y, w * h),
        ("b luma", b_y, w * h),
        ("a chroma", a_uv, chroma),
        ("b chroma", b_uv, chroma),
    ] {
        assert_eq!(
            plane.len(),
            want,
            "{name} plane: {} bytes for {w}x{h}, want {want}",
            plane.len()
        );
    }
    let sq = |a: &[u8], b: &[u8]| -> f64 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (f64::from(*x) - f64::from(*y)).powi(2))
            .sum()
    };
    psnr_of(sq(a_y, b_y) + sq(a_uv, b_uv), (w * h + chroma) as f64)
}

fn psnr_of(sq: f64, n: f64) -> f64 {
    if sq == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0 * 255.0 / (sq / n)).log10()
    }
}

/// Mean SSIM over the luma (BT.709 weights) of two RGBA8 images of `width`, in 8×8 windows
/// stepped by 4 (Wang et al. 2004, uniform window, `K1` 0.01, `K2` 0.03, `L` 255).
pub fn ssim_luma(a: &[u8], b: &[u8], width: u32) -> f64 {
    assert_eq!(a.len(), b.len());
    let luma = |p: &[u8]| -> Vec<f64> {
        p.as_chunks::<4>()
            .0
            .iter()
            .map(|px| {
                0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2])
            })
            .collect()
    };
    let (x, y) = (luma(a), luma(b));
    let w = width as usize;
    let h = x.len() / w;
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    const WIN: usize = 8;
    let (mut total, mut windows) = (0f64, 0u32);
    for top in (0..=h - WIN).step_by(4) {
        for left in (0..=w - WIN).step_by(4) {
            let (mut sx, mut sy, mut sxx, mut syy, mut sxy) = (0f64, 0f64, 0f64, 0f64, 0f64);
            for r in top..top + WIN {
                for c in left..left + WIN {
                    let (p, q) = (x[r * w + c], y[r * w + c]);
                    sx += p;
                    sy += q;
                    sxx += p * p;
                    syy += q * q;
                    sxy += p * q;
                }
            }
            let n = (WIN * WIN) as f64;
            let (mx, my) = (sx / n, sy / n);
            let vx = sxx / n - mx * mx;
            let vy = syy / n - my * my;
            let cov = sxy / n - mx * my;
            total += ((2.0 * mx * my + c1) * (2.0 * cov + c2))
                / ((mx * mx + my * my + c1) * (vx + vy + c2));
            windows += 1;
        }
    }
    total / f64::from(windows)
}
