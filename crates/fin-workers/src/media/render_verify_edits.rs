//! The edit lists of an export's MP4, read from its boxes (6E plan Task 12 review): the
//! verification checks each track's `elst` exactly, so it reads them itself rather than through
//! the demuxer, which applies them (an empty edit before a track keeps every count and moves
//! the track later: A/V sync lost, no count off).
//!
//! `moov` → `mvhd` (the movie timescale) and each `trak` → `edts/elst` (its edits) and
//! `mdia/hdlr` (its handler). Only what the verification needs; every malformed box is the
//! caller's `boxes` mismatch.

use std::io::{Read, Seek, SeekFrom};

/// One `elst` entry: its duration in movie ticks, its media time (`None`: an empty edit) and
/// whether its media rate is exactly 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edit {
    pub duration: u64,
    pub media_time: Option<i64>,
    pub rate_one: bool,
}

/// A track's handler (`vide`, `soun`, …) and edits (empty without an `edts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackEdits {
    pub handler: [u8; 4],
    pub edits: Vec<Edit>,
}

/// The movie timescale and every track's edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovieEdits {
    pub timescale: u32,
    pub tracks: Vec<TrackEdits>,
}

/// The largest `moov` read (an export's is a few MiB at most: two sample tables).
const MOOV_CAP: u64 = 256 << 20;

/// `(type, body)` of each box in `b`; `None` when a size runs past the end.
fn children(mut b: &[u8]) -> Option<Vec<([u8; 4], &[u8])>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let size = u64::from(u32::from_be_bytes(b.get(..4)?.try_into().ok()?));
        let kind: [u8; 4] = b.get(4..8)?.try_into().ok()?;
        let (head, size) = match size {
            1 => (16, u64::from_be_bytes(b.get(8..16)?.try_into().ok()?)),
            0 => (8, b.len() as u64),
            n => (8, n),
        };
        let size = usize::try_from(size).ok()?;
        if size < head || size > b.len() {
            return None;
        }
        out.push((kind, &b[head..size]));
        b = &b[size..];
    }
    Some(out)
}

fn find<'a>(boxes: &[([u8; 4], &'a [u8])], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes.iter().find(|b| &b.0 == kind).map(|b| b.1)
}

fn be(b: &[u8], at: usize, n: usize) -> Option<u64> {
    let s = b.get(at..at + n)?;
    Some(s.iter().fold(0u64, |v, x| v << 8 | u64::from(*x)))
}

/// `mvhd`'s timescale (v0: after two 32-bit times; v1: after two 64-bit times).
fn movie_timescale(mvhd: &[u8]) -> Option<u32> {
    let at = if *mvhd.first()? == 1 { 4 + 16 } else { 4 + 8 };
    u32::try_from(be(mvhd, at, 4)?).ok()
}

fn elst(body: &[u8]) -> Option<Vec<Edit>> {
    let v1 = *body.first()? == 1;
    let count = usize::try_from(be(body, 4, 4)?).ok()?;
    let entry = if v1 { 20 } else { 12 };
    if body.len() < 8 + count.checked_mul(entry)? {
        return None;
    }
    (0..count)
        .map(|k| {
            let at = 8 + k * entry;
            let (duration, media) = if v1 {
                (be(body, at, 8)?, be(body, at + 8, 8)? as i64)
            } else {
                (
                    be(body, at, 4)?,
                    i64::from(be(body, at + 4, 4)? as u32 as i32),
                )
            };
            let rate = be(body, at + entry - 4, 4)?;
            Some(Edit {
                duration,
                media_time: (media != -1).then_some(media),
                rate_one: rate == 0x0001_0000,
            })
        })
        .collect()
}

/// Reads the movie's edits from `f` (its top-level boxes walked to `moov`); `None` when the
/// boxes are malformed or `moov` is missing.
pub fn read<R: Read + Seek>(f: &mut R) -> Option<MovieEdits> {
    let len = f.seek(SeekFrom::End(0)).ok()?;
    let mut at = 0u64;
    let moov = loop {
        if at + 8 > len {
            return None;
        }
        let mut h = [0u8; 16];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut h[..8]).ok()?;
        let (head, size) = match u32::from_be_bytes(h[..4].try_into().ok()?) {
            1 => {
                f.read_exact(&mut h[8..]).ok()?;
                (16, u64::from_be_bytes(h[8..].try_into().ok()?))
            }
            0 => (8, len - at),
            n => (8, u64::from(n)),
        };
        if size < head || at + size > len {
            return None;
        }
        if &h[4..8] == b"moov" {
            if size > MOOV_CAP {
                return None;
            }
            let mut body = vec![0u8; usize::try_from(size - head).ok()?];
            f.read_exact(&mut body).ok()?;
            break body;
        }
        at += size;
    };
    let top = children(&moov)?;
    let timescale = movie_timescale(find(&top, b"mvhd")?)?;
    let mut tracks = Vec::new();
    for (kind, trak) in &top {
        if kind != b"trak" {
            continue;
        }
        let boxes = children(trak)?;
        let mdia = children(find(&boxes, b"mdia")?)?;
        let hdlr = find(&mdia, b"hdlr")?;
        let handler: [u8; 4] = hdlr.get(8..12)?.try_into().ok()?;
        let edits = match find(&boxes, b"edts") {
            Some(edts) => match find(&children(edts)?, b"elst") {
                Some(body) => elst(body)?,
                None => Vec::new(),
            },
            None => Vec::new(),
        };
        tracks.push(TrackEdits { handler, edits });
    }
    Some(MovieEdits { timescale, tracks })
}
