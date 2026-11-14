//! PNG, JPEG and WebP decoding (6D Decision 12, Task 13): premultiplied RGBA8 with EXIF
//! orientation applied and the colour profile classified. Task 3 adds only the limits the
//! decoder is called with.

/// The most a decode may produce (`MEDIA_LIMIT {limit: imagePixels}` beyond it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageLimits {
    /// Decoded pixels (width × height): at most 64 Mpx, and at most the probe's
    /// `MAX_DIMENSION²`.
    pub max_pixels: u64,
    /// Decoded bytes: at most 256 MiB.
    pub max_bytes: u64,
}

impl Default for ImageLimits {
    fn default() -> Self {
        ImageLimits {
            max_pixels: 64_000_000,
            max_bytes: 256 * 1024 * 1024,
        }
    }
}
