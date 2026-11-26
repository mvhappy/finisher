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
//!   `COLOUR_PROFILE_UNSUPPORTED {reason}`. A PNG's colour chunks are taken in the PNG
//!   specification's order, `cICP`, `iCCP`, `sRGB`, `gAMA`/`cHRM`, and classified alike
//!   ([`png_colour`]; an unsupported one says which `chunk`).
//! - **Limits** are checked from the header, before any pixel is decoded ([`ImageLimits`]):
//!   `MEDIA_LIMIT {limit: imagePixels}`. `max_bytes` bounds the decode's working set, not
//!   only the picture (see [`ImageLimits::max_bytes`]).
//! - **Errors:** a file that is none of the three is `UNSUPPORTED_CONTAINER`; a broken one
//!   `MEDIA_CORRUPT {format, reason}` (`truncated` when it ends early, else `format`). A JPEG's
//!   markers are walked before decoding: it must not end outside its last scan, and its scans
//!   must carry at least a bit for each 8×8 block of each component its header claims (the
//!   decoder, strict, would otherwise fill a cut file's last rows of blocks). A JPEG that ends
//!   inside its last scan without `EOI` is decoded four times, padded with zero, one and
//!   alternating bits, and accepted only when all agree: evidence, not proof, that the decoder
//!   needed nothing past the end. It costs about four decodes' CPU (memory stays bounded by
//!   `max_bytes`), and a crafted file can always cause it. A WebP is `truncated` when a chunk
//!   runs past its end.
//! - **A PNG** is read to the end of its image data: every `IDAT` CRC and the zlib stream's
//!   Adler-32 are checked (`png` skips the Adler-32 by default); chunks after the image data are
//!   not read (`png` stops at the next chunk's header), so damage past it goes unseen, with the
//!   pixels still exact.
//! - **Strict JPEG decoding** (`zune-jpeg` strict mode) refuses `MEDIA_CORRUPT {format}` what
//!   lenient decoding would draw with grey or guessed blocks: corrupt entropy-coded data, stray
//!   bytes between header segments, unexpected markers, and a frame whose component count
//!   does not match its colour space.
//!
//! PNG and WebP decoding is scalar integer code (cross-architecture T0); JPEG goes through
//! `zune-jpeg`'s SIMD IDCT, so JPEG rasters are hashed per architecture only (Decision 25).

mod decode;
pub mod exif;
pub mod icc;
mod layout;
mod png_colour;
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
    /// The decode's working set, in bytes, at most 256 MiB by default: the most it holds at
    /// once, counted from the header for each format (`P` = width × height):
    ///
    /// - **PNG:** the RGBA8 picture `4P`, filled row by row (interlaced passes put in place),
    ///   and the decoder's inflate and unfiltering buffers: 5× the raw data up to 448 KiB, plus
    ///   8 rows. (Very wide 16-bit images can hold about 3 rows more, bounded by the row size:
    ///   some 870 KB at 32 768 px.) A PNG whose `cICP` `png` would refuse is decoded from a copy
    ///   without that chunk: plus the file's size.
    /// - **JPEG:** the RGBA8 picture `4P`; each component's row of blocks and, when subsampled,
    ///   its upsampling rows (about 170 bytes a column at 4:2:0); and, for progressive JPEGs (or
    ///   a first scan without every component), every component's i16 coefficients (`2 × 64`
    ///   bytes a block: `6P` at 4:4:4). A JPEG without `EOI` is decoded four times, one after
    ///   the other, from a padded copy of the file: plus the file's size.
    /// - **WebP:** the picture `4P` (RGB output expanded in place), plus, for lossless, the
    ///   transform images `P` (and `4P` more without alpha); for lossy, the Y/U/V planes
    ///   (`1.5P`, macroblock-padded) and the macroblocks `P`; `6P` for a separate alpha plane;
    ///   and, for an animation, a `4P` canvas and the first frame's own buffer.
    /// - **EXIF orientations 2 to 8** turn the picture into a new `4P` buffer while the old one
    ///   is alive: the working set is at least the picture buffer plus `4P`.
    ///
    /// Not counted: what does not grow with the picture (metadata, a PNG's inflate window and
    /// a few rows, about 400 KiB at most sizes), and what grows with the compressed data rather
    /// than the picture: the decoders' copies of it, and a lossless WebP's Huffman tables (up
    /// to 65 536 groups of five; a file can make them some hundred times its own size, which
    /// cannot be counted without decoding it).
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
    let orientation = raw.orientation;
    let (width, height, rgba) = exif::apply(orientation, raw.width, raw.height, rgba);
    let mut warnings = Vec::new();
    let classified = match raw.chunk_colour {
        Some(c) => Some(c.map_err(|(reason, chunk)| (reason, Some(chunk)))),
        None => (raw.icc.as_deref()).map(|p| icc::classify(p).map_err(|r| (r, None))),
    };
    let colour = match classified {
        None => ImageColour::Srgb,
        Some(Ok(c)) => c,
        Some(Err((reason, chunk))) => {
            let mut details = json!({ "reason": reason, "format": raw.format });
            if let Some(chunk) = chunk {
                details["chunk"] = json!(chunk);
            }
            warnings.push(
                CoreError::new(
                    "COLOUR_PROFILE_UNSUPPORTED",
                    format!(
                        "the image's colour profile is not sRGB or Display P3 ({reason}); it is drawn as sRGB"
                    ),
                )
                .with_details(details),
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

/// `MEDIA_LIMIT {limit: imagePixels}` unless a `width × height` picture fits `limits` and
/// `MAX_IMAGE_DIMENSION²`, and so does its working set ([`ImageLimits::max_bytes`]): `decoding`
/// bytes while decoding (the picture buffer included), and the `picture` buffer plus a new
/// RGBA8 one when `orientation` turns it (`None`: too large to count).
pub(crate) fn check_limits(
    width: u32,
    height: u32,
    decoding: Option<u64>,
    picture: Option<u64>,
    orientation: u8,
    limits: &ImageLimits,
) -> Result<(), CoreError> {
    let side = u64::from(MAX_IMAGE_DIMENSION);
    let max_pixels = limits.max_pixels.min(side * side);
    let pixels = u64::from(width) * u64::from(height);
    let turned = match (orientation, picture) {
        (1, _) => Some(0),
        (_, Some(p)) => p.checked_add(pixels.saturating_mul(4)),
        (_, None) => None,
    };
    let bytes = decoding.zip(turned).map(|(d, t)| d.max(t));
    let fits = bytes.is_some_and(|b| b <= limits.max_bytes && usize::try_from(b).is_ok());
    if pixels <= max_pixels && fits {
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
