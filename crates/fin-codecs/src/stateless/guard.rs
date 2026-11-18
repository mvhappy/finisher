//! Limits and framing checks before any parser call (6B-2 Global Constraints: untrusted
//! bitstreams; revision 4). The trimmed parsers run on hostile input inside the worker; a
//! spike's mutation pass made them panic on about 7 % of VP9 packets and 23 % of AV1 temporal
//! units, mostly through framing (an AV1 OBU size running past its unit, a VP9 superframe index
//! past its chunk). These checks refuse such units with `MEDIA_CORRUPT {reason: bitstream,
//! check}` before a parser sees them; [`super::StatelessDecoder`]'s `catch_unwind` takes what
//! is left.
//!
//! - **VP9:** a chunk is not empty; when its last byte is a superframe marker (`0b110xxxxx`),
//!   the index it announces lies inside the chunk, and when the index's first byte repeats the
//!   marker (a superframe, as libvpx reads it), every frame size is non-zero and the frames fit
//!   before the index. A marker whose index does not fit is refused: the parser would index
//!   before the chunk, and no VP9 frame's first byte (a one-byte frame's last) is a marker.
//! - **AV1:** low-overhead OBUs only (an MP4 or WebM track is never Annex B): forbidden and
//!   reserved bits 0, `obu_has_size_field` 1, an extension header's byte present, each leb128
//!   size (at most 8 bytes) inside the temporal unit, at most `max_obus` OBUs.
//! - both: at most `max_unit_bytes`.

use fin_core::CoreError;
use serde_json::json;

use super::Codec;

/// What a packet may be before a parser sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes of one packet (a VP9 chunk, an AV1 temporal unit).
    pub max_unit_bytes: usize,
    /// The most OBUs in one AV1 temporal unit.
    pub max_obus: usize,
    /// Pictures of more pixels are `DECODE_FAILED {reason: size}` before any allocation.
    pub max_pixels: u32,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_unit_bytes: 32 << 20,
            max_obus: 1024,
            max_pixels: crate::av1::MAX_PIXELS,
        }
    }
}

/// `MEDIA_CORRUPT {reason: bitstream, check}`.
pub(super) fn corrupt(check: &str) -> CoreError {
    CoreError::new("MEDIA_CORRUPT", "the video bitstream is malformed")
        .with_details(json!({ "reason": "bitstream", "check": check }))
}

/// Checks `data`'s framing for `codec` and the size limit.
pub fn check_unit(codec: Codec, data: &[u8], limits: &Limits) -> Result<(), CoreError> {
    if data.is_empty() {
        return Err(corrupt("empty"));
    }
    if data.len() > limits.max_unit_bytes {
        let mut e = corrupt("unitSize");
        e.details["bytes"] = json!(data.len());
        e.details["max"] = json!(limits.max_unit_bytes);
        return Err(e);
    }
    match codec {
        Codec::Vp9 => vp9(data),
        Codec::Av1 => av1(data, limits.max_obus),
    }
}

fn vp9(data: &[u8]) -> Result<(), CoreError> {
    let last = data[data.len() - 1];
    if last & 0xe0 != 0xc0 {
        return Ok(());
    }
    let frames = usize::from(last & 7) + 1;
    let mag = usize::from((last >> 3) & 3) + 1;
    let index = 2 + mag * frames;
    if index > data.len() {
        return Err(corrupt("superframeIndex"));
    }
    let at = data.len() - index;
    if data[at] != last {
        return Ok(());
    }
    let mut total = 0usize;
    for f in 0..frames {
        let bytes = &data[at + 1 + f * mag..at + 1 + (f + 1) * mag];
        let size =
            (bytes.iter().enumerate()).fold(0usize, |s, (j, &b)| s | usize::from(b) << (8 * j));
        if size == 0 {
            return Err(corrupt("superframeSizes"));
        }
        total += size;
    }
    if total > at {
        return Err(corrupt("superframeSizes"));
    }
    Ok(())
}

/// A leb128 value (at most 8 bytes) and its length, or `None` when it does not end in `data`.
fn leb128(data: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for (i, &b) in data.iter().take(8).enumerate() {
        v |= u64::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

fn av1(data: &[u8], max_obus: usize) -> Result<(), CoreError> {
    let (mut at, mut obus) = (0usize, 0usize);
    while at < data.len() {
        obus += 1;
        if obus > max_obus {
            return Err(corrupt("obuCount"));
        }
        let h = data[at];
        if h & 0x80 != 0 {
            return Err(corrupt("forbiddenBit"));
        }
        if h & 0x02 == 0 {
            return Err(corrupt("sizeField"));
        }
        if h & 0x01 != 0 {
            return Err(corrupt("reservedBit"));
        }
        at += 1 + usize::from(h & 0x04 != 0);
        if at > data.len() {
            return Err(corrupt("obuHeader"));
        }
        let (size, n) = leb128(&data[at..]).ok_or_else(|| corrupt("obuSize"))?;
        at += n;
        let left = (data.len() - at) as u64;
        if size > left {
            return Err(corrupt("obuSize"));
        }
        at += size as usize;
    }
    Ok(())
}
