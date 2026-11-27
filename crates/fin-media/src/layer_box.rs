//! Where a picture lands and the scale it is rasterised at: the one definition of the base box
//! (spec §5.1), a nested group's target size (6D Decision 11) and a raster layer's effective
//! scale (6D Decision 13), shared by both compositors (`fin-compositor` re-exports them), the
//! worker's SVG and Lottie modules, and the export preflight's bound on a template's raster
//! (6E Task 19), so the size a preflight checks and the size a worker draws come from the same
//! arithmetic.

use fin_core::{Fit, Resolution};

use crate::info::Size;

/// A rectangle in frame pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF64 {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Spec §5.1: the source's display size fitted to the frame, centred, by `fit` (6D Decision
/// 21): `contain` with the smaller scale, `cover` with the larger, `none` unscaled.
pub fn base_box(display: Size, frame: Resolution, fit: Fit) -> RectF64 {
    let (dw, dh) = (display.width.max(1) as f64, display.height.max(1) as f64);
    let (fw, fh) = (frame.width as f64, frame.height as f64);
    let s = match fit {
        Fit::Contain => (fw / dw).min(fh / dh),
        Fit::Cover => (fw / dw).max(fh / dh),
        Fit::None => 1.0,
    };
    let (w, h) = (dw * s, dh * s);
    RectF64 {
        x: (fw - w) / 2.0,
        y: (fh - h) / 2.0,
        width: w,
        height: h,
    }
}

/// The longest side of a nested group's target.
pub const MAX_GROUP_SIDE: u32 = 8192;

/// The size a nested timeline of `nested` resolution is drawn at in a top-level plan of
/// `frame` resolution rendered at `out`: `⌈nested × k⌉` per axis, `k = out.width /
/// frame.width` (the same at every depth), each axis at least 1; a target past
/// [`MAX_GROUP_SIDE`] on an axis is scaled down, its aspect kept, so its longer side is
/// `MAX_GROUP_SIDE`. Exact integer arithmetic.
pub fn target_size(nested: Resolution, frame: Resolution, out: Size) -> Size {
    let (nw, nh) = (
        u64::from(nested.width.max(1)),
        u64::from(nested.height.max(1)),
    );
    let (num, den) = (u64::from(out.width), u64::from(frame.width.max(1)));
    let side = |n: u64| (n * num).div_ceil(den).max(1);
    let (w, h) = (side(nw), side(nh));
    let max = u64::from(MAX_GROUP_SIDE);
    if w <= max && h <= max {
        return Size::new(w as u32, h as u32);
    }
    // `k` lowered to `MAX_GROUP_SIDE / max(nw, nh)`: the longer side is exactly the maximum.
    let longer = nw.max(nh);
    let clamped = |n: u64| (n * max).div_ceil(longer).clamp(1, max) as u32;
    Size::new(clamped(nw), clamped(nh))
}

/// The base box's scale of a picture of `intrinsic` size in a frame of `frame` resolution by
/// `fit`: frame pixels per intrinsic pixel.
pub fn fit_scale(intrinsic: Size, frame: Resolution, fit: Fit) -> f64 {
    base_box(intrinsic, frame, fit).width / f64::from(intrinsic.width.max(1))
}

/// The output's scale of a frame of `frame` resolution drawn at `out`: the larger of the two
/// axes' (`out / frame`).
pub fn out_scale(frame: Resolution, out: Size) -> f64 {
    (f64::from(out.width) / f64::from(frame.width.max(1)))
        .max(f64::from(out.height) / f64::from(frame.height.max(1)))
}

/// The scale an SVG or Lottie layer of `intrinsic` size is rasterised at (6D Decision 13):
/// its base box's scale, times its transform's larger `|scale|`, times the output's scale
/// ([`out_scale`]). The raster is `raster::ladder_size(intrinsic, this, max)`.
pub fn effective_scale(
    intrinsic: Size,
    frame: Resolution,
    fit: Fit,
    scale: [f64; 2],
    out: Size,
) -> f64 {
    fit_scale(intrinsic, frame, fit) * scale[0].abs().max(scale[1].abs()) * out_scale(frame, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_scale_is_fit_times_scale_times_out() {
        let frame = Resolution {
            width: 1920,
            height: 1080,
        };
        // 960 × 540 contained in 1080p: ×2; scale 1.5 (the larger |axis|); out 960 × 540: ×½.
        let s = effective_scale(
            Size::new(960, 540),
            frame,
            Fit::Contain,
            [-1.5, 1.0],
            Size::new(960, 540),
        );
        assert_eq!(s, 1.5);
        assert_eq!(
            target_size(frame, frame, Size::new(20_000, 11_250)),
            Size::new(8192, 4608)
        );
    }
}
