//! Audio-only containers (6C plan Decision 14): AIFF/AIFC, CAF, FLAC, Ogg (Vorbis, Opus, FLAC)
//! and MP3, read with symphonia's format readers only: no decoder is opened here, so the probe
//! never decodes audio. WAV keeps its own parser (`wav.rs`). The sample rate and channel count
//! come from the track's parameters; the duration is the playable frames (delay and padding
//! excluded) over the rate:
//!
//! - AIFF, CAF, FLAC: the length the container states (symphonia's `num_frames`);
//! - Ogg: the last page's granule position (for Opus, less the pre-skip it counts); the
//!   file must end on a complete end-of-stream page (RFC 3533; as `fin-codecs`' reader rules, a
//!   cut file is corrupt, not short);
//! - MP3: the Xing/Info or VBRI frame count (less the LAME tag's delay and padding) when the
//!   first frame has one; otherwise the frames are counted ([`mp3_frames`]: every frame header
//!   walked, bounded by the file, stopping at the first byte that is not one).
//!
//! The reader borrows the probe's handle, which bounds every read by the file's length; a
//! panic in a reader is caught by the caller (`MEDIA_CORRUPT`, as for MP4).

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use fin_core::{AssetKind, AudioInfo, CoreError, Rational};
use serde_json::json;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::{Probe, io_error, unsupported};

/// The audio containers this module reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AudioKind {
    Aiff,
    Caf,
    Flac,
    Ogg,
    Mp3,
}

impl AudioKind {
    fn name(self) -> &'static str {
        match self {
            AudioKind::Aiff => "aiff",
            AudioKind::Caf => "caf",
            AudioKind::Flac => "flac",
            AudioKind::Ogg => "ogg",
            AudioKind::Mp3 => "mp3",
        }
    }
}

/// An MPEG-1/2/2.5 Layer III frame header at `b[0..4]`: (frame bytes, samples a frame,
/// sample rate, channels). Free-format (bitrate index 0) and reserved values are not headers.
pub(crate) fn mp3_header(b: &[u8]) -> Option<(usize, u32, u32, u16)> {
    let [b0, b1, b2, b3] = *b.get(..4)? else {
        return None;
    };
    if b0 != 0xFF || b1 & 0xE0 != 0xE0 {
        return None;
    }
    let version = (b1 >> 3) & 3; // 0: 2.5, 2: 2, 3: 1
    let layer = (b1 >> 1) & 3; // 1: Layer III
    let bitrate = usize::from(b2 >> 4);
    let rate = usize::from((b2 >> 2) & 3);
    if version == 1 || layer != 1 || bitrate == 0 || bitrate == 15 || rate == 3 {
        return None;
    }
    const V1: [u32; 15] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ];
    const V2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let base = [44_100, 48_000, 32_000][rate];
    let (kbps, hz, spf, k) = match version {
        3 => (V1[bitrate], base, 1152, 144),
        2 => (V2[bitrate], base / 2, 576, 72),
        _ => (V2[bitrate], base / 4, 576, 72),
    };
    let pad = usize::from((b2 >> 1) & 1);
    let len = (k * kbps * 1000 / hz) as usize + pad;
    let channels = if b3 >> 6 == 3 { 1 } else { 2 };
    Some((len, spf, hz, channels))
}

/// What a file's first bytes say, when it is one of these containers. MP3 needs an ID3v2 tag or
/// a Layer III frame header (a UTF-16 byte-order mark `FF FE` is neither).
pub(crate) fn sniff(head: &[u8]) -> Option<AudioKind> {
    let at = |i: usize, m: &[u8]| head.get(i..i + m.len()) == Some(m);
    if at(0, b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")) {
        Some(AudioKind::Aiff)
    } else if at(0, b"caff") {
        Some(AudioKind::Caf)
    } else if at(0, b"fLaC") {
        Some(AudioKind::Flac)
    } else if at(0, b"OggS") {
        Some(AudioKind::Ogg)
    } else if at(0, b"ID3") || mp3_header(head).is_some() {
        Some(AudioKind::Mp3)
    } else {
        None
    }
}

/// The probe's handle as symphonia's source: every read goes to the borrowed handle, bounded by
/// its length.
struct Src<'a, R> {
    r: &'a mut R,
    len: u64,
}

impl<R: Read> Read for Src<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.r.read(buf)
    }
}

impl<R: Seek> Seek for Src<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.r.seek(to)
    }
}

impl<R: Read + Seek + Send + Sync> MediaSource for Src<'_, R> {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

fn corrupt(path: &Path, kind: AudioKind, what: &str) -> CoreError {
    CoreError::new(
        "MEDIA_CORRUPT",
        format!("the {} file is malformed: {what}", kind.name()),
    )
    .with_details(json!({
        "path": crate::absolute(path).to_string_lossy(), "format": kind.name(),
        "reason": what,
    }))
}

fn sym_error(e: SymError, path: &Path, kind: AudioKind) -> CoreError {
    match e {
        SymError::IoError(io) if io.kind() == io::ErrorKind::UnexpectedEof => {
            corrupt(path, kind, "truncated")
        }
        SymError::IoError(io) => io_error(path, &io),
        SymError::LimitError(what) => CoreError::new(
            "MEDIA_LIMIT",
            format!("the {} file exceeds a reader limit: {what}", kind.name()),
        )
        .with_details(json!({ "path": crate::absolute(path).to_string_lossy(), "limit": what })),
        // The magic named a container its reader does not take (a codec it has no mapping for,
        // an unknown AIFC compression): not a file this build reads.
        SymError::Unsupported(what) => unsupported(path, &format!("{} file: {what}", kind.name())),
        other => corrupt(path, kind, &other.to_string()),
    }
}

pub(crate) fn probe<R: Read + Seek + Send + Sync>(
    file: &mut R,
    size: u64,
    path: &Path,
    kind: AudioKind,
) -> Result<Probe, CoreError> {
    if kind == AudioKind::Ogg && !ogg_ends_on_eos(file, size, path)? {
        return Err(corrupt(
            path,
            kind,
            "the stream does not end on a complete last page",
        ));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|e| io_error(path, &e))?;
    let src = Src {
        r: &mut *file,
        len: size,
    };
    let mss = MediaSourceStream::new(Box::new(src), MediaSourceStreamOptions::default());
    let format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| sym_error(e, path, kind))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| unsupported(path, "no audio track"))?;
    let Some(CodecParameters::Audio(params)) = &track.codec_params else {
        return Err(corrupt(path, kind, "the audio track has no parameters"));
    };
    let rate = params.sample_rate.unwrap_or(0);
    let channels = params.channels.as_ref().map_or(0, |c| c.count());
    if rate == 0 || channels == 0 {
        return Err(corrupt(path, kind, "no sample rate or channels"));
    }
    let channels = u16::try_from(channels).map_err(|_| corrupt(path, kind, "channels"))?;
    let stated = track.num_frames;
    let delay = u64::from(track.delay.unwrap_or(0));
    let opus = params.codec == CODEC_ID_OPUS;
    drop(format);
    let frames = match kind {
        // An Ogg Opus stream's last granule counts the pre-skip (RFC 7845 §4), which the reader
        // trims; a Vorbis or FLAC one's is already the playable length.
        AudioKind::Ogg if opus => stated.map(|n| n.saturating_sub(delay)),
        AudioKind::Mp3 => match mp3_frames(file, size, path)? {
            Mp3Length::Stated => stated,
            Mp3Length::Counted(n) => Some(n),
        },
        _ => stated,
    };
    let duration = frames
        .and_then(|n| i64::try_from(n).ok())
        .filter(|n| *n > 0)
        .and_then(|n| Rational::new(n, i64::from(rate)).ok())
        .ok_or_else(|| {
            unsupported(
                path,
                &format!("the {} file has no audio frames", kind.name()),
            )
        })?;
    Ok(Probe {
        duration: Some(duration),
        audio: Some(AudioInfo {
            sample_rate: rate,
            channels,
        }),
        ..Probe::of(AssetKind::Media)
    })
}

/// Whether an Ogg file's last 64 KiB hold a complete page carrying the end-of-stream flag that
/// ends exactly at the end of the file.
fn ogg_ends_on_eos<R: Read + Seek>(
    file: &mut R,
    size: u64,
    path: &Path,
) -> Result<bool, CoreError> {
    let from = size.saturating_sub(64 * 1024);
    let mut tail = Vec::new();
    file.seek(SeekFrom::Start(from))
        .and_then(|_| file.take(64 * 1024).read_to_end(&mut tail))
        .map_err(|e| io_error(path, &e))?;
    // The last `OggS` whose header and body end at the end of the file.
    Ok((0..tail.len().saturating_sub(27)).rev().any(|i| {
        let h = &tail[i..];
        if &h[..4] != b"OggS" {
            return false;
        }
        let n = usize::from(h[26]);
        let Some(lacing) = h.get(27..27 + n) else {
            return false;
        };
        let body: usize = lacing.iter().map(|&l| usize::from(l)).sum();
        i + 27 + n + body == tail.len() && h[5] & 0x04 != 0
    }))
}

/// How an MP3's length is known.
enum Mp3Length {
    /// Its first frame is a Xing/Info (with a frame count) or VBRI frame: symphonia's count.
    Stated,
    /// Counted here, in samples.
    Counted(u64),
}

/// Leading ID3v2 tags skipped at most.
const MAX_ID3: usize = 16;
/// Bytes searched at most for the next frame when the stream loses sync (junk after a tag, a
/// damaged frame), as symphonia's reader re-syncs.
const RESYNC: u64 = 64 * 1024;

/// A 64 KiB window over the file, refilled where a read needs it.
struct Window<'a, R> {
    r: &'a mut R,
    size: u64,
    at: u64,
    buf: Vec<u8>,
}

impl<R: Read + Seek> Window<'_, R> {
    /// `n` bytes at `pos` (fewer at the end of the file).
    fn get(&mut self, pos: u64, n: usize) -> io::Result<&[u8]> {
        let end = (pos + n as u64).min(self.size);
        if pos < self.at || end > self.at + self.buf.len() as u64 {
            self.buf.clear();
            self.r.seek(SeekFrom::Start(pos))?;
            self.r.by_ref().take(64 * 1024).read_to_end(&mut self.buf)?;
            self.at = pos;
        }
        let from = (pos - self.at) as usize;
        let to = ((end - self.at) as usize).max(from);
        Ok(&self.buf[from..to.min(self.buf.len())])
    }

    /// The frame header at `pos`, if it is one whose successor (or the end of the file) follows.
    fn frame(&mut self, pos: u64) -> io::Result<Option<(usize, u32, u16)>> {
        let Some((len, spf, _, ch)) = mp3_header(self.get(pos, 4)?) else {
            return Ok(None);
        };
        let next = pos + len as u64;
        let follows = next >= self.size || mp3_header(self.get(next, 4)?).is_some();
        Ok(follows.then_some((len, spf, ch)))
    }

    /// The first confirmed frame at or after `from`, within [`RESYNC`] bytes.
    fn sync(&mut self, from: u64) -> io::Result<Option<u64>> {
        let mut pos = from;
        while pos + 4 <= self.size && pos < from + RESYNC {
            if self.get(pos, 1)?.first() == Some(&0xFF) && self.frame(pos)?.is_some() {
                return Ok(Some(pos));
            }
            pos += 1;
        }
        Ok(None)
    }
}

/// An MP3's length: the first frame's Xing/Info/VBRI count, else every frame counted. Frames
/// are walked from the first one after any leading ID3v2 tags; where the stream loses sync
/// (junk, a damaged frame) the walk re-syncs within 64 KiB on two consecutive headers, and it
/// ends where none follows (an ID3v1 or APE tag, the end), so it never reads past the file.
fn mp3_frames<R: Read + Seek>(
    file: &mut R,
    size: u64,
    path: &Path,
) -> Result<Mp3Length, CoreError> {
    let io = |e: io::Error| io_error(path, &e);
    let mut at = 0u64;
    for _ in 0..MAX_ID3 {
        let mut id3 = [0u8; 10];
        file.seek(SeekFrom::Start(at)).map_err(io)?;
        if file.read_exact(&mut id3).is_err() || &id3[..3] != b"ID3" {
            break;
        }
        let len = id3[6..10]
            .iter()
            .fold(0u64, |n, &b| n << 7 | u64::from(b & 0x7f));
        let footer = if id3[5] & 0x10 != 0 { 10 } else { 0 };
        at += 10 + len + footer;
    }
    let mut w = Window {
        r: file,
        size,
        at: u64::MAX,
        buf: Vec::new(),
    };
    let none = || {
        CoreError::new("MEDIA_CORRUPT", "the mp3 file has no MPEG audio frame").with_details(
            json!({ "path": crate::absolute(path).to_string_lossy(), "format": "mp3" }),
        )
    };
    let first = w.sync(at).map_err(io)?.ok_or_else(none)?;
    // The tag sits after the side information (Xing/Info), or at byte 36 (VBRI).
    let head = w.get(first, 64).map_err(io)?.to_vec();
    let (v1, mono) = (head[1] >> 3 & 3 == 3, head[3] >> 6 == 3);
    let side = match (v1, mono) {
        (true, true) | (false, false) => 17,
        (true, false) => 32,
        (false, true) => 9,
    };
    let tag = |o: usize| head.get(o..o + 4);
    let xing = matches!(tag(4 + side), Some(b"Xing" | b"Info"));
    let counted = head.get(4 + side + 7).is_some_and(|f| f & 1 != 0);
    if (xing && counted) || tag(36) == Some(b"VBRI") {
        return Ok(Mp3Length::Stated);
    }
    let (mut pos, mut samples) = (first, 0u64);
    while pos + 4 <= size {
        // In sync, a header where the last frame ended is a frame (one cut by the end of the
        // file is not); only a re-sync needs a second header to confirm it.
        let here = mp3_header(w.get(pos, 4).map_err(io)?).filter(|h| pos + h.0 as u64 <= size);
        match here {
            Some((len, spf, ..)) => {
                samples += u64::from(spf);
                pos += len as u64;
            }
            None => match w.sync(pos + 1).map_err(io)? {
                Some(next) => pos = next,
                None => break,
            },
        }
    }
    Ok(Mp3Length::Counted(samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_by_magic_only() {
        assert_eq!(sniff(b"FORM\0\0\0\x10AIFFCOMM"), Some(AudioKind::Aiff));
        assert_eq!(sniff(b"FORM\0\0\0\x10AIFC"), Some(AudioKind::Aiff));
        assert_eq!(sniff(b"FORM\0\0\0\x10ILBM"), None);
        assert_eq!(sniff(b"caff\0\x01\0\0"), Some(AudioKind::Caf));
        assert_eq!(sniff(b"fLaC\0\0\0\x22"), Some(AudioKind::Flac));
        assert_eq!(sniff(b"OggS\0\x02"), Some(AudioKind::Ogg));
        assert_eq!(sniff(b"ID3\x04\0\0\0\0\0\0"), Some(AudioKind::Mp3));
        // MPEG-1 Layer III, 128 kb/s, 44.1 kHz, joint stereo.
        assert_eq!(sniff(&[0xFF, 0xFB, 0x90, 0x44]), Some(AudioKind::Mp3));
        // A UTF-16 BOM is not a frame (Layer I bits), nor is a Layer II frame.
        assert_eq!(sniff(&[0xFF, 0xFE, 0x41, 0x00]), None);
        assert_eq!(sniff(&[0xFF, 0xFD, 0x90, 0x44]), None);
    }

    #[test]
    fn frame_lengths() {
        // 128 kb/s at 44.1 kHz: 417 bytes (418 padded), 1,152 samples.
        assert_eq!(
            mp3_header(&[0xFF, 0xFB, 0x90, 0x44]),
            Some((417, 1152, 44_100, 2))
        );
        assert_eq!(
            mp3_header(&[0xFF, 0xFB, 0x92, 0xC4]),
            Some((418, 1152, 44_100, 1))
        );
        // MPEG-2, 64 kb/s at 24 kHz: 192 bytes, 576 samples.
        assert_eq!(
            mp3_header(&[0xFF, 0xF3, 0x84, 0x44]),
            Some((192, 576, 24_000, 2))
        );
    }
}
