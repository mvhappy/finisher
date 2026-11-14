//! PNG, JPEG and WebP decoding (6D Decision 12, Task 13): premultiplied RGBA8 with EXIF
//! orientation applied and the colour profile classified.
//!
//! - **Decoders** (pure Rust): `png` (palette, grey and low bit depths expanded; 16-bit samples
//!   reduced to 8 by rounding, [`reduce16`]; APNG's default image only), `zune-jpeg` (baseline and
//!   progressive; CMYK and YCCK refused `UNSUPPORTED_PIXEL_FORMAT`), `image-webp` (lossy,
//!   lossless, alpha; an animation's first frame).
//! - **Premultiplication** is pinned: `round(c × a / 255)` in integers, [`premultiply`].
//! - **EXIF orientation** (JPEG `APP1`, PNG `eXIf`, WebP `EXIF`, read by `kamadak-exif`) is
//!   applied to the pixels, all eight ([`exif`]).
//! - **ICC profiles** are classified by their primaries, never interpreted ([`icc`]): sRGB and no
//!   profile are [`ImageColour::Srgb`], Display P3 is [`ImageColour::DisplayP3`] (converted at
//!   the compositors' ingest), anything else is sRGB with the warning
//!   `COLOUR_PROFILE_UNSUPPORTED {reason}`. A PNG `sRGB` chunk is sRGB.
//! - **Limits** are checked from the header, before any pixel is decoded ([`ImageLimits`]):
//!   `MEDIA_LIMIT {limit: imagePixels}`.
//! - **Errors:** a file that is none of the three is `UNSUPPORTED_CONTAINER`; a broken one
//!   `MEDIA_CORRUPT {format, reason}` (`truncated` when it ends early, else `format`).
//!
//! PNG and WebP decoding is scalar integer code (cross-architecture T0); JPEG goes through
//! `zune-jpeg`'s SIMD IDCT, so JPEG rasters are hashed per architecture only (Decision 25).

mod decode;
pub mod exif;
pub mod icc;
#[cfg(feature = "testing")]
pub mod testing;

use fin_core::{CoreError, MAX_IMAGE_DIMENSION};
use serde_json::json;

/// The most a decode may produce (`MEDIA_LIMIT {limit: imagePixels}` beyond it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageLimits {
    /// Decoded pixels (width × height): at most 64 Mpx, and at most the probe's
    /// `MAX_DIMENSION²` (which [`decode`] applies whatever this says).
    pub max_pixels: u64,
    /// Decoded bytes (the RGBA8 picture, and the decoder's own output buffer): at most 256 MiB.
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

/// How a decoded image's colour is encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageColour {
    /// sRGB (no profile, an sRGB profile, or one treated as sRGB with a warning): the
    /// compositors' Rec.709 working encoding.
    Srgb,
    /// Display P3 primaries, display-encoded: converted to Rec.709 at ingest.
    DisplayP3,
}

/// A decoded still image, display-oriented.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA8, row-major, tight (`4 × width` bytes a row).
    pub rgba8_premultiplied: Vec<u8>,
    pub colour: ImageColour,
    /// The EXIF orientation applied (1 to 8; 1 when there is none or it is not valid).
    pub orientation_applied: u8,
    /// What was drawn but not honoured: `COLOUR_PROFILE_UNSUPPORTED {reason, format}`.
    pub warnings: Vec<CoreError>,
}

/// Decodes a PNG, JPEG or WebP file into premultiplied RGBA8, orientation applied.
pub fn decode(bytes: &[u8], limits: &ImageLimits) -> Result<DecodedImage, CoreError> {
    let raw = decode::raw(bytes, limits)?;
    let mut rgba = raw.rgba;
    premultiply(&mut rgba);
    let orientation = raw.exif.as_deref().map_or(1, exif::orientation);
    let (width, height, rgba) = exif::apply(orientation, raw.width, raw.height, rgba);
    let mut warnings = Vec::new();
    let colour = match raw.icc.as_deref().map(icc::classify) {
        None => ImageColour::Srgb,
        Some(Ok(c)) => c,
        Some(Err(reason)) => {
            warnings.push(
                CoreError::new(
                    "COLOUR_PROFILE_UNSUPPORTED",
                    format!(
                        "the image's colour profile is not sRGB or Display P3 ({reason}); it is drawn as sRGB"
                    ),
                )
                .with_details(json!({ "reason": reason, "format": raw.format })),
            );
            ImageColour::Srgb
        }
    };
    Ok(DecodedImage {
        width,
        height,
        rgba8_premultiplied: rgba,
        colour,
        orientation_applied: orientation,
        warnings,
    })
}

/// Straight RGBA8 to premultiplied, in place: each colour `round(c × a / 255)`, computed as
/// `(c × a + 127) / 255` in integers (exact rounding to nearest; 255 is odd, so no ties).
pub fn premultiply(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
}

/// A 16-bit sample reduced to 8 bits: `round(v × 255 / 65535)`, as `(v × 255 + 32767) / 65535`
/// in integers (exact; 65535 is odd, so no ties).
pub fn reduce16(v: u16) -> u8 {
    ((u32::from(v) * 255 + 32_767) / 65_535) as u8
}

/// `MEDIA_LIMIT {limit: imagePixels}` unless a `width × height` picture, and a decoder buffer of
/// `buffer` bytes (`None`: too large to count), fit `limits` and `MAX_IMAGE_DIMENSION²`.
pub(crate) fn check_limits(
    width: u32,
    height: u32,
    buffer: Option<usize>,
    limits: &ImageLimits,
) -> Result<(), CoreError> {
    let side = u64::from(MAX_IMAGE_DIMENSION);
    let max_pixels = limits.max_pixels.min(side * side);
    let pixels = u64::from(width) * u64::from(height);
    let bytes = (pixels * 4).max(buffer.map_or(u64::MAX, |b| b as u64));
    if pixels <= max_pixels && bytes <= limits.max_bytes {
        return Ok(());
    }
    Err(CoreError::new(
        "MEDIA_LIMIT",
        format!(
            "the image is {width}×{height} px; at most {max_pixels} px and {} decoded bytes",
            limits.max_bytes
        ),
    )
    .with_details(json!({
        "limit": "imagePixels",
        "width": width,
        "height": height,
        "maxPixels": max_pixels,
        "maxBytes": limits.max_bytes,
    })))
}

/// `MEDIA_CORRUPT {format, reason}`.
pub(crate) fn corrupt(format: &str, reason: &str, message: String) -> CoreError {
    CoreError::new(
        "MEDIA_CORRUPT",
        format!("the {format} image cannot be read: {message}"),
    )
    .with_details(json!({ "format": format, "reason": reason }))
}
