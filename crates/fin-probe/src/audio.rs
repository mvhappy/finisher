//! Audio-only containers (6C plan Decision 14): AIFF/AIFC, CAF, FLAC, Ogg (Vorbis, Opus, FLAC)
//! and MP3, read with symphonia's format readers only: no decoder is opened here, so the probe
//! never decodes audio. WAV keeps its own parser (`wav.rs`). The sample rate and channel count
//! come from the track's parameters; the duration is the playable frames (delay and padding
//! excluded) over the rate. AAC (in CAF) reports what the decoder outputs and `fin-codecs`'
//! reader presents ([`fin_container::demux::aac::AacOutput::decoded`]): HE-AAC's `desc` states
//! its core, half the SBR rate and, for HE-AAC v2, mono; the duration is the stated one.
//!
//! - AIFF, CAF, FLAC: the length the container states (symphonia's `num_frames`); for AAC in
//!   CAF, the `pakt`'s valid frames as `fin_container::caf` validates them (what `fin-codecs`'
//!   reader presents; a table it refuses is refused here, and a CAF whose `pakt` chunks it
//!   cannot read is refused whatever its codec, as the reader refuses it);
//! - Ogg: the last page's granule position (for Opus, less the pre-skip it counts); the
//!   file must end on a complete end-of-stream page (RFC 3533; as `fin-codecs`' reader rules, a
//!   cut file is corrupt, not short);
//! - MP3: the Xing/Info or VBRI frame count (less the LAME tag's delay and padding) when the
//!   first frame has an accepted one (`mp3_exact`, as `fin-codecs`' reader decides); otherwise
//!   the frames of every packet symphonia's demuxer yields (no decode), so the probe counts what
//!   the reader decodes, re-syncs, consumed tag frames and LAME delay included;
//! - a FLAC, AIFF or CAF file that states no length (STREAMINFO's 0 samples): its packets.
//!
//! Every read goes through the probe's handle, ended at the length captured with the file's
//! metadata (a file that grows meanwhile reads as it was); a panic in a reader is caught by the caller (`MEDIA_CORRUPT`, as for MP4).

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use fin_container::demux::aac;
use fin_core::{AssetKind, AudioInfo, CoreError, Rational};
use serde_json::json;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::well_known::{CODEC_ID_AAC, CODEC_ID_OPUS};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::{Probe, io_error, ogg_opus, unsupported};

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

/// The probe's handle, ended at the length captured with its metadata: a file that grows after
/// the capture reads as it was (its size and fingerprint describe those bytes), so an appended
/// stream neither lengthens the duration nor stretches a scan.
struct Bounded<'a, R> {
    r: &'a mut R,
    len: u64,
    pos: u64,
}

impl<'a, R: Seek> Bounded<'a, R> {
    fn new(r: &'a mut R, len: u64) -> io::Result<Self> {
        r.seek(SeekFrom::Start(0))?;
        Ok(Bounded { r, len, pos: 0 })
    }
}

impl<R: Read> Read for Bounded<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = usize::try_from(self.len.saturating_sub(self.pos)).unwrap_or(usize::MAX);
        let want = buf.len().min(left);
        let n = self.r.read(&mut buf[..want])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Seek> Seek for Bounded<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"))?;
        self.pos = self.r.seek(SeekFrom::Start(target))?;
        Ok(self.pos)
    }
}

/// The bounded handle as symphonia's source.
struct Src<'a, 'b, R>(&'a mut Bounded<'b, R>);

impl<R: Read> Read for Src<'_, '_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl<R: Seek> Seek for Src<'_, '_, R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

impl<R: Read + Seek + Send + Sync> MediaSource for Src<'_, '_, R> {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.0.len)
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
    let file = &mut Bounded::new(file, size).map_err(|e| io_error(path, &e))?;
    if kind == AudioKind::Ogg && !ogg_ends_on_eos(file, size, path)? {
        return Err(corrupt(
            path,
            kind,
            "the stream does not end on a complete last page",
        ));
    }
    // As `fin-codecs`' reader decides it: an MP3 states its length when its first frame is an
    // accepted Xing/Info (with a count) or VBRI frame, or when symphonia found a LAME tag.
    let exact = kind == AudioKind::Mp3 && mp3_exact(file, path)?;
    let pakt = match kind {
        AudioKind::Caf => {
            fin_container::caf::pakt(file, size).map_err(|e| crate::with_path(e, path))?
        }
        _ => None,
    };
    file.seek(SeekFrom::Start(0))
        .map_err(|e| io_error(path, &e))?;
    let src = Src(&mut *file);
    let mss = MediaSourceStream::new(Box::new(src), MediaSourceStreamOptions::default());
    let mut format = symphonia::default::get_probe()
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
    let (id, mut stated) = (track.id, track.num_frames);
    if kind == AudioKind::Caf && params.codec == CODEC_ID_AAC {
        let read_one = track.delay.is_some() || track.padding.is_some() || stated.is_some();
        stated = fin_container::caf::aac_presented(pakt.as_ref(), read_one)
            .map_err(|e| crate::with_path(e, path))?
            .map(|(_, valid, _)| valid);
    }
    let delay = u64::from(track.delay.unwrap_or(0));
    let opus = params.codec == CODEC_ID_OPUS;
    // symphonia's extra data for AAC is the bare AudioSpecificConfig (of a CAF `kuki`).
    let decoded = match params.codec == CODEC_ID_AAC {
        true => params.extra_data.as_deref().and_then(aac::from_asc),
        false => None,
    };
    let estimated =
        kind == AudioKind::Mp3 && !exact && track.delay.is_none() && track.padding.is_none();
    let frames = match (kind, estimated, stated) {
        // symphonia estimates an untagged MP3's length from its first frames: count what its
        // own demuxer yields instead (its re-sync, the tag frame it consumes; no decode), as
        // the reader decodes to the end with no end trim.
        (AudioKind::Mp3, true, _) => Some(count_packets(format.as_mut(), id, path, kind, false)?),
        // No stated length (a LAME tag without a frame count; a FLAC whose STREAMINFO says 0
        // samples, as a non-seekable encoder writes it): its packets, as the decoder trims them.
        (AudioKind::Mp3 | AudioKind::Flac | AudioKind::Aiff | AudioKind::Caf, false, None) => {
            Some(count_packets(format.as_mut(), id, path, kind, true)?)
        }
        _ => stated,
    };
    drop(format);
    let frames = match frames {
        // An Ogg Opus stream presents its last granule less the stream's start offset and the
        // pre-skip (RFC 7845 §4), as the reader trims; a Vorbis or FLAC one's is the length.
        Some(n) if kind == AudioKind::Ogg && opus => {
            let offset = match ogg_opus::start(file, size).map_err(|e| crate::with_path(e, path))? {
                Some(s) if s.serial == id => s.offset,
                Some(_) => {
                    return Err(corrupt(
                        path,
                        kind,
                        "the Opus stream is not the first audio track",
                    ));
                }
                None => 0,
            };
            let first = offset.saturating_add(delay);
            Some(
                n.checked_sub(first).ok_or_else(|| {
                    corrupt(path, kind, "the Opus stream ends before its pre-skip")
                })?,
            )
        }
        other => other,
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
    let (sample_rate, channels) = decoded.map_or((rate, channels), |o| o.decoded(rate, channels));
    Ok(Probe {
        duration: Some(duration),
        audio: Some(AudioInfo {
            sample_rate,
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
    // The last `OggS` whose header and body end at the end of the file (an empty last page is
    // its 27-byte header alone).
    if tail.len() < 27 {
        return Ok(false);
    }
    Ok((0..=tail.len() - 27).rev().any(|i| {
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

/// Leading ID3v2 tags skipped at most before an MP3's first frame.
const MAX_ID3: usize = 16;

/// Whether an MP3 states its length (a **copy of `fin-codecs`' `audio/sniff.rs` `mp3_exact`**,
/// so the probe and the reader agree; keep the two in step): its first frame after any leading
/// ID3v2 tags is a Layer III frame holding a Xing/Info tag with a frame count, or a version 1
/// VBRI tag, and, as symphonia checks, the bytes between the header (and its CRC) and the tag
/// are zero. Otherwise symphonia estimates the length from the bitrate.
fn mp3_exact<R: Read + Seek>(r: &mut R, path: &Path) -> Result<bool, CoreError> {
    let io = |e: io::Error| io_error(path, &e);
    let mut read_at = |at: u64, buf: &mut [u8]| -> Result<bool, CoreError> {
        r.seek(SeekFrom::Start(at)).map_err(io)?;
        match r.read_exact(buf) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
            Err(e) => Err(io(e)),
        }
    };
    let mut at = 0u64;
    for _ in 0..MAX_ID3 {
        let mut id3 = [0u8; 10];
        if !read_at(at, &mut id3)? || &id3[..3] != b"ID3" {
            break;
        }
        let len = id3[6..10]
            .iter()
            .fold(0u64, |n, &b| n << 7 | u64::from(b & 0x7f));
        at += 10 + len + if id3[5] & 0x10 != 0 { 10 } else { 0 };
    }
    let mut f = [0u8; 64];
    if !read_at(at, &mut f)? || f[0] != 0xFF || f[1] & 0xE6 != 0xE2 {
        return Ok(false);
    }
    let mpeg1 = f[1] & 0x18 == 0x18;
    let mono = f[3] >> 6 == 3;
    let side = match (mpeg1, mono) {
        (true, true) => 17,
        (true, false) => 32,
        (false, true) => 9,
        (false, false) => 17,
    };
    let x = 4 + side;
    let crc = if f[1] & 1 == 0 { 2 } else { 0 };
    let zero = |end: usize| f[4 + crc..end].iter().all(|&b| b == 0);
    let xing = (&f[x..x + 4] == b"Xing" || &f[x..x + 4] == b"Info") && f[x + 7] & 1 != 0;
    let vbri = &f[36..40] == b"VBRI" && f[40..42] == [0, 1];
    Ok((xing && zero(x)) || (vbri && zero(36)))
}

/// The frames a file without a stated length decodes to: every packet symphonia's demuxer
/// yields for track `id`, counted without decoding. A packet's whole length is its MP3 frame
/// header's samples (else symphonia's `dur`, which 0.6.1 leaves untrimmed); the decoder drops
/// its `trim_start` (a LAME tag's delay) and, unless the length is estimated (the reader drops
/// symphonia's end trims then, which past its estimate are not even per packet), its
/// `trim_end`.
fn count_packets(
    format: &mut dyn symphonia::core::formats::FormatReader,
    id: u32,
    path: &Path,
    kind: AudioKind,
    end_trims: bool,
) -> Result<u64, CoreError> {
    let mut frames = 0u64;
    loop {
        match format.next_packet() {
            Ok(Some(p)) if p.track_id == id => {
                let whole = match kind {
                    AudioKind::Mp3 => mp3_header(&p.data).map_or(p.dur.get(), |h| u64::from(h.1)),
                    _ => p.dur.get(),
                };
                let end = if end_trims { p.trim_end.get() } else { 0 };
                frames += whole.saturating_sub(p.trim_start.get().saturating_add(end));
            }
            Ok(Some(_)) => {}
            Ok(None) => return Ok(frames),
            Err(e) => return Err(sym_error(e, path, kind)),
        }
    }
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

    /// The bounded handle ends at the captured length: reads clamp there, seeks resolve against
    /// it (from the end, from the current position, past it and back), and a seek before the
    /// start or past `u64::MAX` is refused.
    #[test]
    fn bounded_ends_at_the_captured_length() {
        let mut raw = io::Cursor::new((0u8..20).collect::<Vec<u8>>());
        let mut b = Bounded::new(&mut raw, 10).unwrap();
        let mut buf = [0u8; 8];
        assert_eq!(b.read(&mut buf).unwrap(), 8);
        assert_eq!(b.read(&mut buf).unwrap(), 2);
        assert_eq!(&buf[..2], &[8, 9]);
        assert_eq!(b.read(&mut buf).unwrap(), 0);
        assert_eq!(b.seek(SeekFrom::End(-3)).unwrap(), 7);
        let mut all = Vec::new();
        b.read_to_end(&mut all).unwrap();
        assert_eq!(all, [7, 8, 9]);
        assert_eq!(b.seek(SeekFrom::Start(15)).unwrap(), 15);
        assert_eq!(b.read(&mut buf).unwrap(), 0);
        assert_eq!(b.seek(SeekFrom::Current(-10)).unwrap(), 5);
        assert_eq!(b.read(&mut buf[..1]).unwrap(), 1);
        assert_eq!(buf[0], 5);
        assert!(b.seek(SeekFrom::End(-11)).is_err());
        assert!(b.seek(SeekFrom::Current(-7)).is_err());
        b.seek(SeekFrom::Start(u64::MAX)).unwrap();
        assert!(b.seek(SeekFrom::Current(1)).is_err());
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
