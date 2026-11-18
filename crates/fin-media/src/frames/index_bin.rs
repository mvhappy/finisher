//! `index.bin` (plan 6B-2 Decision 16): which original frame each feed frame is, when it is
//! shown and where its bytes are. Little-endian, fixed-size records:
//!
//! | bytes | field |
//! |---|---|
//! | 8 | magic `FINFRIX\0` |
//! | 4 | version ([`INDEX_VERSION`]) |
//! | 4 | `n` frames |
//! | 22 × `n` | per feed frame, in feed order: `originalIndex` u32, `ptsNum` i64, `ptsDen` u32 (the pts in seconds, in lowest terms), `chunk` u16, `offset` u32 |
//!
//! [`decode`] reads exactly that many bytes; anything else is `MEDIA_CORRUPT {at: "index.bin"}`.

use fin_core::{CoreError, Rational};
use serde_json::json;

use super::INDEX_FILE;
use crate::media_corrupt;

/// The format version this build writes and reads.
pub const INDEX_VERSION: u32 = 1;
const MAGIC: &[u8; 8] = b"FINFRIX\0";
/// The header's bytes.
pub const HEADER: usize = 16;
/// One record's bytes.
pub const RECORD: usize = 22;

/// One feed frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FeedIndexEntry {
    /// Its index in the original's presented frames (`SampleTable::frames`).
    pub original_index: u32,
    /// Its presentation time in seconds on the original's timeline.
    pub pts: Rational,
    pub chunk: u16,
    /// Its first byte in the chunk.
    pub offset: u32,
}

/// `entries` as `index.bin` bytes. Panics on a pts whose denominator passes `u32` (a pts in
/// seconds of a track's ticks always fits: its denominator divides the timescale).
pub fn encode(entries: &[FeedIndexEntry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + RECORD * entries.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&INDEX_VERSION.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for e in entries {
        let den = u32::try_from(e.pts.den()).expect("a pts denominator within u32");
        out.extend_from_slice(&e.original_index.to_le_bytes());
        out.extend_from_slice(&e.pts.num().to_le_bytes());
        out.extend_from_slice(&den.to_le_bytes());
        out.extend_from_slice(&e.chunk.to_le_bytes());
        out.extend_from_slice(&e.offset.to_le_bytes());
    }
    out
}

fn corrupt(message: &str) -> CoreError {
    media_corrupt(format!("index.bin: {message}"), json!(INDEX_FILE))
}

fn take<const N: usize>(b: &[u8], at: &mut usize) -> [u8; N] {
    let mut out = [0u8; N];
    out.copy_from_slice(&b[*at..*at + N]);
    *at += N;
    out
}

/// The entries `bytes` hold (module docs).
pub fn decode(bytes: &[u8]) -> Result<Vec<FeedIndexEntry>, CoreError> {
    if bytes.len() < HEADER || &bytes[..8] != MAGIC {
        return Err(corrupt("not a frame index"));
    }
    let mut at = 8;
    let version = u32::from_le_bytes(take(bytes, &mut at));
    if version != INDEX_VERSION {
        return Err(corrupt(&format!(
            "version {version}, this build reads {INDEX_VERSION}"
        )));
    }
    let n = u32::from_le_bytes(take(bytes, &mut at)) as usize;
    if Some(bytes.len()) != n.checked_mul(RECORD).and_then(|r| r.checked_add(HEADER)) {
        return Err(corrupt("its length does not match its frame count"));
    }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let original_index = u32::from_le_bytes(take(bytes, &mut at));
        let num = i64::from_le_bytes(take(bytes, &mut at));
        let den = u32::from_le_bytes(take(bytes, &mut at));
        let chunk = u16::from_le_bytes(take(bytes, &mut at));
        let offset = u32::from_le_bytes(take(bytes, &mut at));
        let pts =
            Rational::new(num, den as i64).map_err(|_| corrupt("a pts with denominator 0"))?;
        out.push(FeedIndexEntry {
            original_index,
            pts,
            chunk,
            offset,
        });
    }
    Ok(out)
}
