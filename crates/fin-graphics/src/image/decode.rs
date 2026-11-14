//! The three decoders behind [`super::decode`]: each checks the limits from its header, then
//! decodes into straight RGBA8 and hands back the ICC profile and EXIF data it found.

use std::io::{Cursor, ErrorKind};

use fin_core::CoreError;
use serde_json::json;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::{ImageLimits, check_limits, corrupt, reduce16};
use fin_core::MAX_IMAGE_DIMENSION;

/// A decoded picture before premultiplying and orienting.
pub(super) struct Raw {
    pub width: u32,
    pub height: u32,
    /// Straight RGBA8.
    pub rgba: Vec<u8>,
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
    pub format: &'static str,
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
    check_limits(width, height, reader.output_buffer_size(), limits)?;
    // An `sRGB` chunk says sRGB whatever profile is beside it.
    let icc = match info.srgb {
        Some(_) => None,
        None => info.icc_profile.as_ref().map(|p| p.to_vec()),
    };
    let exif = info.exif_metadata.as_ref().map(|e| e.to_vec());
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| corrupt("png", "format", "no output size".into()))?;
    let mut buf = vec![0; size];
    let out = reader.next_frame(&mut buf).map_err(png_error)?;
    let (w, h) = (out.width as usize, out.height as usize);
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
    let sample = |row: &[u8], i: usize| -> u8 {
        if wide {
            reduce16(u16::from_be_bytes([row[2 * i], row[2 * i + 1]]))
        } else {
            row[i]
        }
    };
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &buf[y * out.line_size..(y + 1) * out.line_size];
        for x in 0..w {
            let s = |c: usize| sample(row, x * channels + c);
            rgba.extend(match channels {
                1 => [s(0), s(0), s(0), 255],
                2 => [s(0), s(0), s(0), s(1)],
                3 => [s(0), s(1), s(2), 255],
                _ => [s(0), s(1), s(2), s(3)],
            });
        }
    }
    Ok(Raw {
        width: out.width,
        height: out.height,
        rgba,
        icc,
        exif,
        format: "png",
    })
}

fn jpeg_error(e: zune_jpeg::errors::DecodeErrors) -> CoreError {
    use zune_jpeg::errors::DecodeErrors as E;
    match e {
        E::ExhaustedData => corrupt("jpeg", "truncated", "the file ends early".into()),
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
    let side = MAX_IMAGE_DIMENSION as usize;
    let options = DecoderOptions::default()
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
    check_limits(width, height, d.output_buffer_size(), limits)?;
    let icc = d.icc_profile();
    let exif = d.exif().cloned();
    let rgba = d.decode().map_err(jpeg_error)?;
    if rgba.len() != w * h * 4 {
        return Err(corrupt("jpeg", "format", "short output".into()));
    }
    Ok(Raw {
        width,
        height,
        rgba,
        icc,
        exif,
        format: "jpeg",
    })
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

fn webp(bytes: &[u8], limits: &ImageLimits) -> Result<Raw, CoreError> {
    let mut d = image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(webp_error)?;
    d.set_memory_limit(usize::try_from(limits.max_bytes).unwrap_or(usize::MAX));
    let (width, height) = d.dimensions();
    check_limits(width, height, d.output_buffer_size(), limits)?;
    let icc = d.icc_profile().map_err(webp_error)?;
    let exif = d.exif_metadata().map_err(webp_error)?;
    let size = d
        .output_buffer_size()
        .ok_or_else(|| corrupt("webp", "format", "no output size".into()))?;
    let mut buf = vec![0; size];
    d.read_image(&mut buf).map_err(webp_error)?;
    let rgba = if d.has_alpha() {
        buf
    } else {
        let (px, _) = buf.as_chunks::<3>();
        px.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect()
    };
    Ok(Raw {
        width,
        height,
        rgba,
        icc,
        exif,
        format: "webp",
    })
}
