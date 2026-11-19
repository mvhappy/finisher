//! The analysis frame feed's pixels (plan 6B-2 Task 15, Decision 13): `Compositor::scale_feed`,
//! beside `scale_nv12` and `scale_rgba8` on the same colour path (ingest with the source's
//! matrix, range, gamut and HDR tone mapping; the box levels; bilinear to the size), then
//! `fs_feed_rgb` or `fs_feed_gray` (`scale.wgsl`) quantise the scaled R′G′B′ in the shader:
//!
//! - `rgb8`: each channel clamped to 0…1, scaled to 255, rounded half to even (as
//!   `scale_rgba8`'s readback does on the CPU), stored in an `rgba8unorm` target; the readback
//!   drops the alpha byte, so rows are tight `R G B`;
//! - `gray8`: `0.2126 R′ + 0.7152 G′ + 0.0722 B′` of the clamped R′G′B′ (`nv12::luma`), full
//!   range, rounded half to even, in an `r8unorm` target.
//!
//! The scale runs in the coded orientation (the size `out` turned back when the rotation swaps
//! the sides), and the rotation is applied to the read-back bytes on the CPU, a permutation, so
//! the pass's bytes are a function of the coded picture alone (as thumbnails do). The CPU twin
//! is `reference::feed::scale_feed`; the two agree within T1 (spec §13.2), and a feed is
//! byte-repeatable on one adapter and driver.

use fin_media::jobs::FeedFormat;
use fin_media::{Rotation, Size};

/// The coded-orientation size whose turn by `rotation` is `out`.
pub(crate) fn coded_size(out: Size, rotation: Rotation) -> Size {
    if rotation.swaps() {
        Size::new(out.height, out.width)
    } else {
        out
    }
}

/// The bytes a pixel of `format` takes.
pub(crate) fn bpp(format: FeedFormat) -> usize {
    format.bytes_per_pixel() as usize
}

/// `bytes` (a `coded`-size picture of `bpp`-byte pixels, row-major) turned clockwise by
/// `rotation` (the display rotation, as `pixels::rotate` turns thumbnails).
pub(crate) fn rotate(bytes: &[u8], coded: Size, bpp: usize, rotation: Rotation) -> Vec<u8> {
    if rotation == Rotation::R0 {
        return bytes.to_vec();
    }
    let (w, h) = (coded.width as usize, coded.height as usize);
    debug_assert_eq!(bytes.len(), w * h * bpp);
    let mut out = vec![0u8; bytes.len()];
    for y in 0..h {
        for x in 0..w {
            // Where pixel (x, y) lands, in a picture `ow` wide.
            let (dx, dy, ow) = match rotation {
                Rotation::R0 => (x, y, w),
                Rotation::R90 => (h - 1 - y, x, h),
                Rotation::R180 => (w - 1 - x, h - 1 - y, w),
                Rotation::R270 => (y, w - 1 - x, h),
            };
            let (s, d) = ((y * w + x) * bpp, (dy * ow + dx) * bpp);
            out[d..d + bpp].copy_from_slice(&bytes[s..s + bpp]);
        }
    }
    out
}

#[cfg(not(target_os = "wasi"))]
mod gpu {
    use fin_core::CoreError;
    use fin_media::Size;
    use fin_media::frames::gpu::os_build;
    use fin_media::jobs::{FeedFormat, FeedGpu};

    use super::{bpp, coded_size, rotate};
    use crate::device::Gpu;
    use crate::gpu::Compositor;
    use crate::source::SourceFrame;

    impl Compositor {
        /// `src` as a frame feed of `out` (upright: the source's rotation applied) in
        /// `format`, tight rows (module docs). The same errors as `scale_nv12`:
        /// `UNSUPPORTED_PIXEL_FORMAT`, `INVALID_OP` under 2 × 2, `MEDIA_LIMIT` past the GPU's
        /// texture size, and the GPU's errors.
        pub fn scale_feed(
            &mut self,
            gpu: &Gpu,
            src: &SourceFrame<'_>,
            out: Size,
            format: FeedFormat,
        ) -> Result<Vec<u8>, CoreError> {
            let coded = coded_size(out, src.rotation);
            let bytes = self.scale_feed_coded(gpu, src, coded, format)?;
            Ok(rotate(&bytes, coded, bpp(format), src.rotation))
        }
    }

    impl Gpu {
        /// The identity a frame feed made on this device is keyed by (6B-2 plan Decision 14):
        /// the adapter's backend, name, PCI ids, whether it is a CPU adapter, and the driver's
        /// identity digest ([`crate::driver_id`]), as the capability report's `GpuAdapter`
        /// carries them; an adapter without driver strings (Metal) is identified by its
        /// backend, name and the OS build instead (`fin_media::frames::gpu`).
        pub fn feed_gpu(&self) -> FeedGpu {
            let a = self.info();
            FeedGpu::identify(
                &a.backend,
                &a.name,
                a.vendor,
                a.device,
                a.software,
                &a.driver_id,
                os_build().as_deref(),
            )
        }
    }
}
