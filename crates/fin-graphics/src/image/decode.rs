//! The three decoders behind [`super::decode`]: each counts its working set from the header
//! ([`check_limits`]), then decodes into straight RGBA8 and hands back the ICC profile (or a
//! PNG's other colour chunks' answer, [`super::png_colour`]) and EXIF orientation it found.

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
    /// A PNG's `cICP`, `sRGB` or `gAMA`/`cHRM` answer (`Err((reason, chunk))`), when one
    /// decides its colour instead of `icc` ([`super::png_colour`]).
    pub chunk_colour: Option<Result<super::ImageColour, (&'static str, &'static str)>>,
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
    // A `cICP` `png` would refuse the whole file for is left out of a copy (one file's size more
    // held while decoding), and the image drawn as sRGB with the warning.
    let refused = super::png_colour::refused_cicp(bytes);
    let without: Vec<u8>;
    let bytes = match &refused {
        Some((r, _)) => {
            without = [&bytes[..r.start], &bytes[r.end..]].concat();
            &without[..]
        }
        None => bytes,
    };
    let budget = usize::try_from(limits.max_bytes).unwrap_or(usize::MAX);
    let mut d = png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: budget });
    d.set_transformations(png::Transformations::EXPAND);
    // `png` checks chunk CRCs but, by default, not the zlib stream's Adler-32: check both.
    d.ignore_checksums(false);
    let mut reader = d.read_info().map_err(png_error)?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    // `cICP`, then `iCCP`, then `sRGB`, then `gAMA`/`cHRM` (#128).
    let (icc, chunk_colour) = match (&refused, super::png_colour::choose(info)) {
        // A `cICP` was there: it decides, and what it said is not drawn.
        (Some((_, why)), _) => (None, Some(Err((*why, "cICP")))),
        (None, super::png_colour::Chosen::None) => (None, None),
        (None, super::png_colour::Chosen::Icc(p)) => (Some(p), None),
        (None, super::png_colour::Chosen::Chunk(c)) => (None, Some(c)),
    };
    let orientation = orientation(info.exif_metadata.as_deref());
    let (color, depth) = reader.output_color_type();
    let wide = depth == png::BitDepth::Sixteen;
    let channels = match color {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => {
            return Err(corrupt("png", "format", "palette not expanded".into()));
        }
    };
    let interlaced = info.interlaced;
    // One RGBA8 picture, filled row by row as the decoder hands them over (an interlaced
    // image's Adam7 passes put in place), and the decoder's own buffers.
    let row = 1
        + (u64::from(width) * info.color_type.samples() as u64 * u64::from(info.bit_depth as u8))
            .div_ceil(8);
    let picture = Some(4 * area(width, height));
    let working = picture.map(|p| p + png_buffers(row, height));
    check_limits(width, height, working, picture, orientation, limits)?;
    let (w, h) = (width as usize, height as usize);
    let bpp = channels * if wide { 2 } else { 1 };
    let px = |row: &[u8], i: usize| -> [u8; 4] {
        let s = |c: usize| {
            let at = i * bpp + c * (bpp / channels);
            if wide {
                reduce16(u16::from_be_bytes([row[at], row[at + 1]]))
            } else {
                row[at]
            }
        };
        match channels {
            1 => [s(0), s(0), s(0), 255],
            2 => [s(0), s(0), s(0), s(1)],
            3 => [s(0), s(1), s(2), 255],
            _ => [s(0), s(1), s(2), s(3)],
        }
    };
    let mut rgba = vec![0u8; 4 * w * h];
    let passes: &[(usize, usize, usize, usize)] = if interlaced { &ADAM7 } else { &[(0, 1, 0, 1)] };
    for &(x0, dx, y0, dy) in passes {
        if x0 >= w || y0 >= h {
            continue; // an empty pass has no rows
        }
        let count = (w - x0).div_ceil(dx);
        for y in (y0..h).step_by(dy) {
            let row = reader
                .next_row()
                .map_err(png_error)?
                .ok_or_else(|| corrupt("png", "truncated", "the file ends early".into()))?;
            let data = row.data();
            if data.len() < count * bpp {
                return Err(corrupt("png", "format", "a short row".into()));
            }
            for i in 0..count {
                let at = 4 * (y * w + x0 + i * dx);
                rgba[at..at + 4].copy_from_slice(&px(data, i));
            }
        }
    }
    // Drain to the end of the image data: only then are the last `IDAT`'s CRC and the zlib
    // checksum checked (`png` 0.18 `finish_decoding`), and a cut trailer seen.
    if reader.next_row().map_err(png_error)?.is_some() {
        return Err(corrupt("png", "format", "extra rows".into()));
    }
    Ok(Raw {
        width,
        height,
        rgba,
        icc,
        chunk_colour,
        orientation,
        format: "png",
    })
}

/// What `png` 0.18 holds while decoding (`decoder/unfiltering_buffer.rs`, `decoder/zlib.rs`):
/// inflate output and unfiltering buffers that grow with the raw (filtered) data up to a
/// limit, plus a few rows. Measured under 3.5× the raw data and 420 KiB plus 4 rows; counted
/// as 5× up to 448 KiB, plus 8 rows.
fn png_buffers(row: u64, height: u32) -> u64 {
    (5 * row * u64::from(height)).min(448 * 1024) + 8 * row
}

/// Adam7's passes: first column and row, and their steps (`x0`, `dx`, `y0`, `dy`).
const ADAM7: [(usize, usize, usize, usize); 7] = [
    (0, 8, 0, 8),
    (4, 8, 0, 8),
    (0, 4, 4, 8),
    (2, 4, 0, 4),
    (0, 2, 2, 4),
    (1, 2, 0, 2),
    (0, 1, 1, 2),
];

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
    // blocks), so the file's markers are walked first: it must not end before its last scan.
    let layout = layout::jpeg(bytes).ok_or_else(truncated)?;
    if layout.scans == 0 {
        return Err(corrupt("jpeg", "format", "no scan".into()));
    }
    if !layout.open {
        return jpeg_decode(bytes, &layout, 0, limits);
    }
    if !layout.covered {
        // Cut before scans it still needs (a progressive file between two scans).
        return Err(truncated());
    }
    // It ends inside its last scan, without `EOI`, every coefficient of every component coded
    // by the scans begun: whole but for the marker (some writers leave it out), or cut in its
    // last scan. It is decoded four times, padded with zero bits, one bits (stuffed `FF 00`),
    // and alternating bits both ways (`55`, `AA`), and accepted only when all four agree:
    // evidence (not proof) that the decoder needed nothing past the end. A cut whose few
    // missing bits happen to decode alike under the plain paddings has been seen; the
    // alternating ones tell it apart. Each picture but the last is hashed and dropped, so only
    // one picture and the padded copy add to the working set; the CPU is four decodes'.
    let refuse = |e: CoreError| {
        if e.code == "MEDIA_CORRUPT" {
            truncated()
        } else {
            e
        }
    };
    let mut padded = Vec::with_capacity(bytes.len() + 18);
    let extra = padded.capacity() as u64;
    let mut hash = None;
    for pad in [[0x00, 0x00], [0xff, 0x00], [0x55, 0x55], [0xaa, 0xaa]] {
        padded.clear();
        padded.extend_from_slice(bytes);
        for _ in 0..8 {
            padded.extend(pad);
        }
        padded.extend([0xff, 0xd9]);
        let raw = jpeg_decode(&padded, &layout, extra, limits).map_err(refuse)?;
        let h = fnv1a(&raw.rgba);
        if hash.is_some_and(|first| first != h) {
            return Err(truncated());
        }
        hash = Some(h);
        if pad == [0xaa, 0xaa] {
            return Ok(raw);
        }
    }
    unreachable!("the last padding returns")
}

/// FNV-1a, 64 bits.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The fewest 8×8 blocks `sampling` codes a `width × height` frame in: each component's own
/// (its size scaled by its sampling factors over the largest).
fn jpeg_blocks(width: u32, height: u32, sampling: &[(u8, u8)]) -> u64 {
    let h_max = u64::from(sampling.iter().map(|s| s.0).max().unwrap_or(1).max(1));
    let v_max = u64::from(sampling.iter().map(|s| s.1).max().unwrap_or(1).max(1));
    sampling
        .iter()
        .map(|&(h, v)| {
            let cw = (u64::from(width) * u64::from(h)).div_ceil(h_max);
            let ch = (u64::from(height) * u64::from(v)).div_ceil(v_max);
            cw.div_ceil(8) * ch.div_ceil(8)
        })
        .sum()
}

/// Decodes a walked JPEG, `extra` bytes besides counted in its working set.
fn jpeg_decode(
    bytes: &[u8],
    layout: &layout::Jpeg,
    extra: u64,
    limits: &ImageLimits,
) -> Result<Raw, CoreError> {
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
    // Every 8×8 block of every component costs at least one bit of the component's first DC
    // scan: a header claiming more blocks than the scans have bits is a cut (or forged) file,
    // refused before the picture is allocated.
    let blocks = jpeg_blocks(width, height, &layout.sampling);
    if (layout.entropy as u64).saturating_mul(8) < blocks {
        return Err(corrupt("jpeg", "truncated", "the file ends early".into()));
    }
    let picture = d.output_buffer_size().map(|s| s as u64);
    let working = picture.map(|p| p + jpeg_working(width, height, layout) + extra);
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
        chunk_colour: None,
        orientation,
        format: "jpeg",
    })
}

/// What `zune-jpeg` 0.5 holds besides the picture (bytes, i16 samples), with
/// `ws = mcu_x × 8 × h` a component's row stride (`misc.rs`, `components.rs`, `mcu.rs`,
/// `mcu_prog.rs`):
/// - each component's row of blocks, `ws × v × 8`, and the upsampler's scratch row of the
///   widest, `8 × ws`;
/// - when subsampled, each component's upsampling rows: `row` and `row_up` (`ws × v` each),
///   the first row's output (`ws × v × s`) and the output (`ws × s × 8`, twice that for a
///   subsampled chroma component of a 2× luma), `s` its upsampling factor;
/// - when it cannot convert row by row (progressive, or a first scan without every component),
///   every component's coefficients.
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
    let subsampled = h_max > 1 || v_max > 1;
    let mut samples = 0u64;
    let mut widest = 0u64;
    for (i, &(h, v)) in l.sampling.iter().enumerate() {
        let (h, v) = (u64::from(h.max(1)), u64::from(v.max(1)));
        let ws = u64::from(mcu_x) * 8 * h;
        widest = widest.max(ws);
        samples += ws * v * 8;
        if subsampled {
            let s = (u64::from(h_max) / h).max(1) * (u64::from(v_max) / v).max(1);
            let fix = if i > 0 && (h, v) != (1, 1) { 2 } else { 1 };
            samples += 2 * ws * v + ws * v * s + ws * s * 8 * fix;
        }
    }
    samples += 8 * widest;
    let units: u64 = l
        .sampling
        .iter()
        .map(|&(h, v)| u64::from(h) * u64::from(v))
        .sum();
    let all = l.progressive || l.first_scan < l.sampling.len();
    if all {
        samples += units * area(mcu_x, mcu_y) * 64;
    }
    2 * samples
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
/// `lossless.rs`, `vp8.rs`, `extended.rs`):
/// - lossless: its transform images (predictor, colour, entropy; a quarter of the picture each
///   at their finest, 4×4 blocks) `P`, and, without alpha, an RGBA copy `4P`;
/// - lossy: its Y, U and V planes (macroblock-padded, `1.5P`) and its macroblocks (a `Vec`
///   grown by doubling, about `0.27P` filled) `P`;
/// - a separate alpha plane: decoded through RGBA, with a grey copy, `6P`;
/// - an animation: a `4P` canvas, and its first frame in its own buffer.
fn webp_working(width: u32, height: u32, alpha: bool, l: &layout::Webp) -> u64 {
    let p = area(width, height);
    let planes = area(width.div_ceil(16) * 16, height.div_ceil(16) * 16) * 3 / 2;
    let frame = match (l.lossy, l.alpha_plane) {
        (false, _) if l.animated || !alpha => 5 * p,
        (false, _) => p,
        (true, false) => planes + p + if l.animated { 3 * p } else { 0 },
        (true, true) => planes + 7 * p + if l.animated { 4 * p } else { 0 },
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
        chunk_colour: None,
        orientation,
        format: "webp",
    })
}

#[cfg(test)]
mod tests {
    use super::jpeg_blocks;

    /// Each component's own blocks: 4:2:0 codes 1.5 blocks a full-resolution block, and an odd
    /// legal layout (Y 4×1, Cb 1×4, Cr 1×1) fewer than its full-resolution blocks.
    #[test]
    fn jpeg_blocks_per_component() {
        assert_eq!(jpeg_blocks(64, 32, &[(1, 1); 3]), 3 * 32);
        assert_eq!(jpeg_blocks(64, 32, &[(2, 2), (1, 1), (1, 1)]), 32 + 2 * 8);
        assert_eq!(jpeg_blocks(65, 33, &[(2, 2), (1, 1), (1, 1)]), 45 + 2 * 15);
        // 64×64: Y (64 wide, 16 tall) 8×2 blocks, Cb (16×64) 2×8, Cr (16×16) 2×2: 36, under
        // the 64 full-resolution blocks a bound on those alone would want.
        assert_eq!(jpeg_blocks(64, 64, &[(4, 1), (1, 4), (1, 1)]), 16 + 16 + 4);
        assert_eq!(jpeg_blocks(13, 7, &[(1, 1)]), 2);
    }
}
