//! The three decoders behind [`super::decode`]: each counts its working set from the header
//! ([`check_limits`]), then decodes into straight RGBA8 and hands back the ICC profile and EXIF
//! orientation it found.

use std::io::{Cursor, ErrorKind};

use fin_core::CoreError;
use serde_json::json;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::{ImageLimits, check_limits, corrupt, exif, layout, reduce16};
use fin_core::MAX_IMAGE_DIMENSION;

/// A decoded picture before premultiplying and orienting.
pub(super) struct Raw {
    pub width: u32,
    pub height: u32,
    /// Straight RGBA8.
    pub rgba: Vec<u8>,
    pub icc: Option<Vec<u8>>,
    /// The EXIF orientation (1 to 8).
    pub orientation: u8,
    pub format: &'static str,
}

fn orientation(data: Option<&[u8]>) -> u8 {
    data.map_or(1, exif::orientation)
}

/// `w × h`, in u64 (no overflow).
fn area(w: u32, h: u32) -> u64 {
    u64::from(w) * u64::from(h)
}

pub(super) fn raw(bytes: &[u8], limits: &ImageLimits) -> Result<Raw, CoreError> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(bytes, limits)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg(bytes, limits)
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        webp(bytes, limits)
    } else {
        Err(CoreError::new(
            "UNSUPPORTED_CONTAINER",
            "the file is not a PNG, JPEG or WebP image",
        )
        .with_details(json!({ "kind": "image" })))
    }
}

fn png_error(e: png::DecodingError) -> CoreError {
    match e {
        png::DecodingError::IoError(io) if io.kind() == ErrorKind::UnexpectedEof => {
            corrupt("png", "truncated", "the file ends early".into())
        }
        png::DecodingError::LimitsExceeded => CoreError::new(
            "MEDIA_LIMIT",
            "the PNG needs more memory than the decode limit",
        )
        .with_details(json!({ "limit": "imagePixels" })),
        other => corrupt("png", "format", other.to_string()),
    }
}

fn png(bytes: &[u8], limits: &ImageLimits) -> Result<Raw, CoreError> {
    let budget = usize::try_from(limits.max_bytes).unwrap_or(usize::MAX);
    let mut d = png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: budget });
    d.set_transformations(png::Transformations::EXPAND);
    let mut reader = d.read_info().map_err(png_error)?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    // An `sRGB` chunk says sRGB whatever profile is beside it.
    let icc = match info.srgb {
        Some(_) => None,
        None => info.icc_profile.as_ref().map(|p| p.to_vec()),
    };
    let orientation = orientation(info.exif_metadata.as_deref());
    // One buffer: the decoder's output, expanded to RGBA8 in place.
    let size = reader.output_buffer_size();
    let picture = size.map(|s| (s as u64).max(4 * area(width, height)));
    check_limits(width, height, picture, picture, orientation, limits)?;
    let size = size.ok_or_else(|| corrupt("png", "format", "no output size".into()))?;
    let mut buf = Vec::with_capacity(picture.unwrap_or(0) as usize);
    buf.resize(size, 0);
    let out = reader.next_frame(&mut buf).map_err(png_error)?;
    let (w, n) = (out.width as usize, out.width as usize * out.height as usize);
    let wide = out.bit_depth == png::BitDepth::Sixteen;
    let channels = match out.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => {
            return Err(corrupt("png", "format", "palette not expanded".into()));
        }
    };
    let bpp = channels * if wide { 2 } else { 1 };
    let line = out.line_size;
    if line != w * bpp {
        return Err(corrupt("png", "format", "unexpected row layout".into()));
    }
    // Pixel `i` is read at `i × bpp` and written at `4 × i`: front to back when that does not
    // overtake the reads (`bpp ≥ 4`), else back to front in the buffer grown to `4 × n`.
    let px = |buf: &[u8], i: usize| -> [u8; 4] {
        let s = |c: usize| {
            let at = i * bpp + c * (bpp / channels);
            if wide {
                reduce16(u16::from_be_bytes([buf[at], buf[at + 1]]))
            } else {
                buf[at]
            }
        };
        match channels {
            1 => [s(0), s(0), s(0), 255],
            2 => [s(0), s(0), s(0), s(1)],
            3 => [s(0), s(1), s(2), 255],
            _ => [s(0), s(1), s(2), s(3)],
        }
    };
    if bpp >= 4 {
        for i in 0..n {
            let p = px(&buf, i);
            buf[4 * i..4 * i + 4].copy_from_slice(&p);
        }
        buf.truncate(4 * n);
    } else {
        buf.resize(4 * n, 0);
        for i in (0..n).rev() {
            let p = px(&buf, i);
            buf[4 * i..4 * i + 4].copy_from_slice(&p);
        }
    }
    Ok(Raw {
        width: out.width,
        height: out.height,
        rgba: buf,
        icc,
        orientation,
        format: "png",
    })
}

fn jpeg_error(e: zune_jpeg::errors::DecodeErrors) -> CoreError {
    use zune_jpeg::errors::DecodeErrors as E;
    match e {
        E::ExhaustedData | E::IoErrors(_) => {
            corrupt("jpeg", "truncated", "the file ends early".into())
        }
        E::FormatStatic(m) if m.starts_with("Premature") => {
            corrupt("jpeg", "truncated", "the file ends early".into())
        }
        E::LargeDimensions(_) => {
            CoreError::new("MEDIA_LIMIT", format!("the JPEG is too large: {e}"))
                .with_details(json!({ "limit": "imagePixels" }))
        }
        E::Unsupported(_) => CoreError::new(
            "UNSUPPORTED_PIXEL_FORMAT",
            format!("this JPEG coding is not supported: {e}"),
        )
        .with_details(json!({ "format": "jpeg", "reason": e.to_string() })),
        other => corrupt("jpeg", "format", other.to_string()),
    }
}

fn jpeg(bytes: &[u8], limits: &ImageLimits) -> Result<Raw, CoreError> {
    let truncated = || corrupt("jpeg", "truncated", "the file ends early".into());
    // The decoder fills what a short file lacks and carries on (even strict, in its last row of
    // blocks), so the file must reach its `EOI` marker first.
    let layout = layout::jpeg(bytes).ok_or_else(truncated)?;
    let side = MAX_IMAGE_DIMENSION as usize;
    let options = DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(side)
        .set_max_height(side)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut d = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    d.decode_headers().map_err(jpeg_error)?;
    let input = d.input_colorspace();
    if matches!(input, Some(ColorSpace::CMYK | ColorSpace::YCCK)) {
        let space = if input == Some(ColorSpace::CMYK) {
            "cmyk"
        } else {
            "ycck"
        };
        return Err(CoreError::new(
            "UNSUPPORTED_PIXEL_FORMAT",
            format!("{space} JPEGs are not supported; save it as RGB"),
        )
        .with_details(json!({ "format": "jpeg", "colourSpace": space })));
    }
    let (w, h) = d
        .dimensions()
        .ok_or_else(|| corrupt("jpeg", "format", "no frame header".into()))?;
    let (width, height) = (w as u32, h as u32);
    // Every 8×8 block of a full-resolution component costs at least one bit of its first DC
    // scan: a header claiming more blocks than the scans have bits is a cut (or forged) file,
    // refused before the picture is allocated.
    let blocks = area(width.div_ceil(8), height.div_ceil(8));
    if (layout.entropy as u64).saturating_mul(8) < blocks {
        return Err(truncated());
    }
    let picture = d.output_buffer_size().map(|s| s as u64);
    let working = picture.map(|p| p.saturating_add(jpeg_working(width, height, &layout)));
    let icc = d.icc_profile();
    let orientation = orientation(d.exif().map(Vec::as_slice));
    check_limits(width, height, working, picture, orientation, limits)?;
    let rgba = d.decode().map_err(jpeg_error)?;
    if rgba.len() != w * h * 4 {
        return Err(corrupt("jpeg", "format", "short output".into()));
    }
    Ok(Raw {
        width,
        height,
        rgba,
        icc,
        orientation,
        format: "jpeg",
    })
}

/// What `zune-jpeg` holds besides the picture (bytes): a row of blocks per component (and as
/// much again for upsampling), and, when it cannot convert row by row (progressive, or a first
/// scan without every component), every component's i16 coefficients (`zune-jpeg` 0.5
/// `mcu.rs`, `mcu_prog.rs`).
fn jpeg_working(width: u32, height: u32, l: &layout::Jpeg) -> u64 {
    let h_max = l.sampling.iter().map(|s| s.0).max().unwrap_or(1).max(1);
    let v_max = l.sampling.iter().map(|s| s.1).max().unwrap_or(1).max(1);
    let (mcu_x, mcu_y) = if l.sampling.len() <= 1 {
        (width.div_ceil(8), height.div_ceil(8))
    } else {
        (
            width.div_ceil(8 * u32::from(h_max)),
            height.div_ceil(8 * u32::from(v_max)),
        )
    };
    // 8×8 samples a block, 2 bytes a sample.
    let units: u64 = l
        .sampling
        .iter()
        .map(|&(h, v)| u64::from(h) * u64::from(v))
        .sum();
    let rows = 2 * units * u64::from(mcu_x) * 64 * 2;
    let all = l.progressive || l.first_scan < l.sampling.len();
    let coefficients = if all {
        units * area(mcu_x, mcu_y) * 64 * 2
    } else {
        0
    };
    rows + coefficients
}

fn webp_error(e: image_webp::DecodingError) -> CoreError {
    use image_webp::DecodingError as E;
    match e {
        E::IoError(io) if io.kind() == ErrorKind::UnexpectedEof => {
            corrupt("webp", "truncated", "the file ends early".into())
        }
        E::MemoryLimitExceeded => CoreError::new(
            "MEDIA_LIMIT",
            "the WebP needs more memory than the decode limit",
        )
        .with_details(json!({ "limit": "imagePixels" })),
        other => corrupt("webp", "format", other.to_string()),
    }
}

/// What `image-webp` holds besides the picture (bytes, `image-webp` 0.2 `decoder.rs`,
/// `vp8.rs`, `extended.rs`): a lossless picture without alpha is decoded to RGBA and then
/// copied out; a lossy one keeps its Y, U and V planes (macroblock-padded); a separate alpha
/// plane is decoded through RGBA and a grey copy; an animation keeps an RGBA canvas besides its
/// first frame, decoded to its own buffer.
fn webp_working(width: u32, height: u32, alpha: bool, l: &layout::Webp) -> u64 {
    let p = area(width, height);
    let planes = area(width.div_ceil(16) * 16, height.div_ceil(16) * 16) * 3 / 2;
    let frame = match (l.lossy, l.alpha_plane) {
        (false, _) if l.animated || !alpha => 4 * p,
        (false, _) => 0,
        (true, false) => planes + if l.animated { 3 * p } else { 0 },
        (true, true) => planes + 6 * p + if l.animated { 4 * p } else { 0 },
    };
    frame + if l.animated { 4 * p } else { 0 }
}

fn webp(bytes: &[u8], limits: &ImageLimits) -> Result<Raw, CoreError> {
    let layout = layout::webp(bytes);
    let error = |e: image_webp::DecodingError| match webp_error(e) {
        e if layout.truncated && e.code == "MEDIA_CORRUPT" => {
            corrupt("webp", "truncated", "the file ends early".into())
        }
        e => e,
    };
    let mut d = image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(error)?;
    d.set_memory_limit(usize::try_from(limits.max_bytes).unwrap_or(usize::MAX));
    let (width, height) = d.dimensions();
    let alpha = d.has_alpha();
    let icc = d.icc_profile().map_err(error)?;
    let orientation = orientation(d.exif_metadata().map_err(error)?.as_deref());
    // One buffer: the decoder's output (RGB or RGBA), expanded to RGBA8 in place.
    let n = area(width, height);
    let size = d.output_buffer_size();
    let picture = size.map(|_| 4 * n);
    let working = picture.map(|p| p + webp_working(width, height, alpha, &layout));
    check_limits(width, height, working, picture, orientation, limits)?;
    let size = size.ok_or_else(|| corrupt("webp", "format", "no output size".into()))?;
    let n = n as usize;
    let mut buf = Vec::with_capacity(4 * n);
    buf.resize(size, 0);
    d.read_image(&mut buf).map_err(error)?;
    if !alpha {
        // Back to front: pixel `i` moves from `3 × i` to `4 × i`, never over one not yet moved.
        buf.resize(4 * n, 0);
        for i in (0..n).rev() {
            let [r, g, b] = [buf[3 * i], buf[3 * i + 1], buf[3 * i + 2]];
            buf[4 * i..4 * i + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    Ok(Raw {
        width,
        height,
        rgba: buf,
        icc,
        orientation,
        format: "webp",
    })
}
