//! A static texture's PNG, read whole and strictly (pl §10.4; plan 8H Task 3): its chunk
//! structure and every CRC, its IHDR, its decoded size against the entry's budget before the
//! image buffers are allocated (the walk keeps only each IDAT's byte range), its zlib stream
//! inflated in place to exactly the image's filtered bytes with its Adler-32, and the image
//! decoded by `png`.

use std::ops::Range;

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

use super::passes::MAX_TEXTURE_SIDE;

/// A PNG's size and bit depth, from its IHDR chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PngInfo {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
}

impl PngInfo {
    /// Its bytes decoded to RGBA at its bit depth (`None`: more than a `u64` holds).
    pub fn decoded_bytes(&self) -> Option<u64> {
        u64::from(self.width)
            .checked_mul(u64::from(self.height))?
            .checked_mul(4)?
            .checked_mul(u64::from(self.bit_depth / 8))
    }
}

/// Why a static texture is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PngProblem {
    /// Not a well-formed 8- or 16-bit, non-indexed, still PNG of at most 4,096² texels.
    Invalid(String),
    /// Well-formed, but it decodes to this many bytes, over what the entry has left.
    OverBudget(u64),
}

/// The decoder's own allowance for chunks before the image data (ICC profiles, text).
const PNG_METADATA_BYTES: u64 = 1 << 20;

/// `bytes`' chunk structure (PNG §5): the signature, then chunks of a length up to 2³¹−1, a
/// type of four ASCII letters and a CRC-32 that matches (ancillary chunks too, which `png`
/// skips silently when theirs is bad), IHDR first, IEND last with nothing after it. Returns
/// where each IDAT chunk's data is in `bytes`, in order: the zlib stream's pieces.
fn png_chunks(bytes: &[u8]) -> Result<Vec<Range<usize>>, String> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if !bytes.starts_with(SIGNATURE) {
        return Err("no PNG signature".into());
    }
    let mut at = SIGNATURE.len();
    let mut idats = Vec::new();
    let mut first = true;
    loop {
        let rest = &bytes[at..];
        if rest.len() < 12 {
            return Err("it ends before IEND".into());
        }
        let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]);
        let ty = &rest[4..8];
        if len > 0x7fff_ffff || !ty.iter().all(u8::is_ascii_alphabetic) {
            return Err("a malformed chunk header".into());
        }
        let len = len as usize;
        let Some(crc) = rest.get(8 + len..12 + len) else {
            return Err("it ends inside a chunk".into());
        };
        let name = String::from_utf8_lossy(ty);
        if crc32fast::hash(&rest[4..8 + len]).to_be_bytes() != crc {
            return Err(format!("the {name} chunk's CRC does not match"));
        }
        if first != (ty == b"IHDR") {
            return Err("IHDR is not the first chunk, once".into());
        }
        first = false;
        if ty == b"IDAT" {
            idats.push(at + 8..at + 8 + len);
        }
        at += 12 + len;
        if ty == b"IEND" {
            return if at == bytes.len() {
                Ok(idats)
            } else {
                Err("bytes after IEND".into())
            };
        }
    }
}

/// The bytes a non-indexed image's zlib stream inflates to: per row, a filter byte and the
/// row's samples (`channels` × `depth` bits, rounded up to bytes); with Adam7, the rows of each
/// of its seven passes that has any pixel.
pub fn filtered_bytes(width: u32, height: u32, channels: u64, depth: u64, adam7: bool) -> u64 {
    let rows = |w: u64, h: u64| {
        if w == 0 || h == 0 {
            0
        } else {
            h * (1 + (w * channels * depth).div_ceil(8))
        }
    };
    let (w, h) = (u64::from(width), u64::from(height));
    if !adam7 {
        return rows(w, h);
    }
    const PASSES: [(u64, u64, u64, u64); 7] = [
        (0, 0, 8, 8),
        (4, 0, 8, 8),
        (0, 4, 4, 8),
        (2, 0, 4, 4),
        (0, 2, 2, 4),
        (1, 0, 2, 2),
        (0, 1, 1, 2),
    ];
    PASSES
        .iter()
        .map(|&(x0, y0, dx, dy)| {
            rows(
                w.saturating_sub(x0).div_ceil(dx),
                h.saturating_sub(y0).div_ceil(dy),
            )
        })
        .sum()
}

/// Inflates the zlib stream in `pieces` of `bytes` (the IDAT chunks' data, zero-length ones
/// too) and checks it holds exactly `expected` bytes, its Adler-32 matches, and it ends at
/// the last piece's last byte: no further scanline, no data after its end, no second stream.
fn inflate_exact(bytes: &[u8], pieces: &[Range<usize>], expected: u64) -> Result<(), String> {
    let expected = usize::try_from(expected).map_err(|_| "its image is too large".to_string())?;
    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let mut out = vec![0u8; expected + 1];
    let mut written = 0;
    let mut ended = false;
    for (k, piece) in pieces.iter().enumerate() {
        let mut input = &bytes[piece.clone()];
        let flush = if k + 1 == pieces.len() {
            MZFlush::Finish
        } else {
            MZFlush::None
        };
        while !input.is_empty() || (flush == MZFlush::Finish && !ended) {
            if ended {
                return Err("compressed data after the image data's zlib stream".into());
            }
            let r = inflate(&mut state, input, &mut out[written..], flush);
            written += r.bytes_written;
            input = &input[r.bytes_consumed..];
            match r.status {
                Ok(MZStatus::StreamEnd) => ended = true,
                Ok(_) | Err(MZError::Buf) => {}
                Err(e) => return Err(format!("its image data does not inflate: {e:?}")),
            }
            if written > expected {
                return Err(format!(
                    "its image data holds more than the image's {expected} bytes"
                ));
            }
            if r.bytes_consumed == 0 && r.bytes_written == 0 && !ended {
                break;
            }
        }
    }
    if !ended {
        return Err("its image data's zlib stream does not end (no Adler-32)".into());
    }
    if written != expected {
        return Err(format!(
            "its image data holds {written} bytes, not the image's {expected}"
        ));
    }
    Ok(())
}

/// Reads `bytes` as a PNG whole, within `budget` decoded bytes: its chunks ([`png_chunks`]),
/// its IHDR as the PNG spec has it (length 13, sizes 1 to 2³¹−1, a legal colour type and depth,
/// methods 0) with its size and decoded bytes checked first, then the image data's zlib stream
/// inflated from the chunks in place, end to end with its Adler-32 and to exactly the image's
/// filtered bytes ([`inflate_exact`]; `png` checks neither once it has the pixels), and the
/// image decoded. 8 or 16 bits per channel, not indexed, not animated.
pub fn read_png(bytes: &[u8], budget: u64) -> Result<PngInfo, PngProblem> {
    let invalid = |why: String| PngProblem::Invalid(format!("not a valid PNG: {why}"));
    let idats = png_chunks(bytes).map_err(invalid)?;
    let bad = |e: png::DecodingError| PngProblem::Invalid(format!("not a valid PNG: {e}"));
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.ignore_checksums(false);
    d.set_transformations(png::Transformations::IDENTITY);
    d.set_limits(png::Limits {
        bytes: usize::try_from(budget.saturating_add(PNG_METADATA_BYTES)).unwrap_or(usize::MAX),
    });
    let mut r = d.read_info().map_err(bad)?;
    let i = r.info();
    let info = PngInfo {
        width: i.width,
        height: i.height,
        bit_depth: i.bit_depth as u8,
    };
    if i.animation_control.is_some() {
        return Err(PngProblem::Invalid(
            "an animated PNG: a texture is one image".into(),
        ));
    }
    if !matches!(info.bit_depth, 8 | 16) || i.color_type == png::ColorType::Indexed {
        return Err(PngProblem::Invalid(format!(
            "{}-bit or indexed: a texture is 8 or 16 bits per channel",
            info.bit_depth
        )));
    }
    if info.width.max(info.height) > MAX_TEXTURE_SIDE || info.width.min(info.height) == 0 {
        return Err(PngProblem::Invalid(format!(
            "{}×{}: a texture is 1 to {MAX_TEXTURE_SIDE} texels a side",
            info.width, info.height
        )));
    }
    let decoded = info.decoded_bytes().unwrap_or(u64::MAX);
    if decoded > budget {
        return Err(PngProblem::OverBudget(decoded));
    }
    let channels = i.color_type.samples() as u64;
    let expected = filtered_bytes(
        info.width,
        info.height,
        channels,
        u64::from(info.bit_depth),
        i.interlaced,
    );
    inflate_exact(bytes, &idats, expected).map_err(invalid)?;
    let size = r
        .output_buffer_size()
        .ok_or_else(|| PngProblem::Invalid("not a valid PNG: its size overflows".into()))?;
    let mut buf = vec![0; size];
    r.next_frame(&mut buf).map_err(bad)?;
    r.finish().map_err(bad)?;
    Ok(info)
}
