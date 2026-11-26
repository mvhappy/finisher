//! Demux from byte ranges (6F Decision 9): the proxy as the browser holds it ([`SparseFile`],
//! the byte ranges fetched so far behind `Read + Seek`), read by `fin-container`'s demuxer
//! unchanged. A read of a missing range fails inside and comes back as [`Step::Need`]; the
//! caller (the render worker's GOP fetcher) fetches the range, inserts it and calls again.
//! The answers are what WebCodecs is configured with: the codec string and `description` of
//! the video track (`av1C`/`avcC`) and of the Opus track (an `OpusHead` from `dOps`, with the
//! edit list's priming and segment, 6C Decision 22), and the samples as chunks.

use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom};

use fin_container::{CodecConfig, Demuxer, Limits};
use fin_core::CoreError;
use fin_media::{ContainerKind, MediaInfo, Size};
use serde_json::json;

pub use super::codec::{opus_head, video_codec};

/// The container limits a proxy is read under in the browser: the container's defaults with the
/// samples a track kept at 10 M, below the workers' 16 Mi (#224). A track at 16 Mi samples peaks
/// near 3.3 GiB while its tables are built, too close to wasm32's 4 GiB of linear memory, which
/// traps rather than failing an allocation; past 10 M the proxy is `MEDIA_LIMIT` here.
pub fn proxy_limits() -> Limits {
    Limits {
        max_samples: 10_000_000,
        ..Limits::default()
    }
}

/// The first fetch of a proxy: its `moov` (proxies are written `moov` first).
pub const FIRST_FETCH: u64 = 256 << 10;

/// The bytes a read needs that are not held: `[from, to)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NeedBytes {
    pub from: u64,
    pub to: u64,
}

/// A demux answer: ready, or the bytes to fetch first.
#[derive(Debug, Clone, PartialEq)]
pub enum Step<T> {
    Ready(T),
    Need(NeedBytes),
}

/// At most this many bytes are held; the least recently used spans go first.
pub const MAX_HELD: u64 = 64 << 20;
/// Adjacent ranges merge into one span up to this size, so eviction stays fine-grained while a
/// playback fetches one GOP after the next.
const MAX_SPAN: u64 = 8 << 20;

struct Held {
    data: Vec<u8>,
    used: u64,
}

/// A file of known length of which some ranges are held: sorted, non-overlapping, adjacent
/// ones merged (up to 8 MiB a span), at most [`MAX_HELD`] bytes, least recently used span out
/// first. A read of a range that is not held fails, and [`SparseFile::missing`] names it.
pub struct SparseFile {
    len: u64,
    cap: u64,
    spans: BTreeMap<u64, Held>,
    held: u64,
    tick: u64,
    pos: u64,
    miss: Option<NeedBytes>,
}

fn invalid(message: &str, details: serde_json::Value) -> CoreError {
    CoreError::new("INVALID_RANGE", message.to_owned()).with_details(details)
}

impl SparseFile {
    /// An empty file of `len` bytes (the length the server's range answers report).
    pub fn new(len: u64) -> SparseFile {
        SparseFile::with_cap(len, MAX_HELD)
    }

    /// As [`SparseFile::new`], holding at most `cap` bytes.
    pub fn with_cap(len: u64, cap: u64) -> SparseFile {
        SparseFile {
            len,
            cap: cap.max(1),
            spans: BTreeMap::new(),
            held: 0,
            tick: 0,
            pos: 0,
            miss: None,
        }
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The most bytes held at once.
    pub fn cap(&self) -> u64 {
        self.cap
    }

    /// The bytes held.
    pub fn held(&self) -> u64 {
        self.held
    }

    /// The held ranges `[from, to)`, sorted.
    pub fn ranges(&self) -> Vec<(u64, u64)> {
        self.spans
            .iter()
            .map(|(&at, h)| (at, at + h.data.len() as u64))
            .collect()
    }

    /// Whether every byte of `[from, to)` is held.
    pub fn covers(&self, from: u64, to: u64) -> bool {
        let mut at = from;
        while at < to {
            match self.span_at(at) {
                Some((start, h)) => at = start + h.data.len() as u64,
                None => return false,
            }
        }
        true
    }

    /// The range the last failed read needed, until the next successful insert.
    pub fn missing(&self) -> Option<NeedBytes> {
        self.miss
    }

    pub(crate) fn take_missing(&mut self) -> Option<NeedBytes> {
        self.miss.take()
    }

    /// Holds `bytes` at `from`. Bytes already held stay (a file's bytes do not change); the
    /// rest is added, merged with adjacent spans, and the least recently used spans are dropped
    /// while more than the cap is held (never one this insert touched). `INVALID_RANGE` for
    /// bytes past the file's end.
    pub fn insert(&mut self, from: u64, bytes: &[u8]) -> Result<(), CoreError> {
        let to = from
            .checked_add(bytes.len() as u64)
            .filter(|&t| t <= self.len);
        let Some(to) = to else {
            return Err(invalid(
                "the bytes reach past the file's end",
                json!({ "from": from, "len": bytes.len(), "fileLen": self.len }),
            ));
        };
        self.tick += 1;
        let now = self.tick;
        let mut at = from;
        while at < to {
            if let Some((start, _)) = self.span_at(at) {
                let h = self.spans.get_mut(&start).expect("found");
                h.used = now;
                at = start + h.data.len() as u64;
                continue;
            }
            // Up to the next held span, or the end of these bytes.
            let end = self
                .spans
                .range(at..)
                .next()
                .map_or(to, |(&s, _)| s.min(to));
            let piece = &bytes[(at - from) as usize..(end - from) as usize];
            self.add(at, piece, now);
            at = end;
        }
        self.miss = None;
        self.evict(now);
        Ok(())
    }

    /// The span holding byte `at`.
    fn span_at(&self, at: u64) -> Option<(u64, &Held)> {
        let (&start, h) = self.spans.range(..=at).next_back()?;
        (at < start + h.data.len() as u64).then_some((start, h))
    }

    /// Adds a piece no span holds, merged into its neighbours where the result stays within
    /// `MAX_SPAN`.
    fn add(&mut self, at: u64, piece: &[u8], now: u64) {
        self.held += piece.len() as u64;
        let end = at + piece.len() as u64;
        let left = self
            .spans
            .range(..at)
            .next_back()
            .filter(|&(&s, h)| {
                s + h.data.len() as u64 == at && h.data.len() + piece.len() <= MAX_SPAN as usize
            })
            .map(|(&s, _)| s);
        let (start, mut data) = match left {
            Some(s) => {
                let mut h = self.spans.remove(&s).expect("found");
                h.data.extend_from_slice(piece);
                (s, h.data)
            }
            None => (at, piece.to_vec()),
        };
        if let Some(right) = self.spans.get(&end)
            && data.len() + right.data.len() <= MAX_SPAN as usize
        {
            let r = self.spans.remove(&end).expect("found");
            data.extend_from_slice(&r.data);
        }
        self.spans.insert(start, Held { data, used: now });
    }

    fn evict(&mut self, now: u64) {
        while self.held > self.cap {
            let Some((&start, _)) = self
                .spans
                .iter()
                .filter(|(_, h)| h.used != now)
                .min_by_key(|(_, h)| h.used)
            else {
                return;
            };
            let h = self.spans.remove(&start).expect("found");
            self.held -= h.data.len() as u64;
        }
    }
}

impl Read for SparseFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.pos >= self.len {
            return Ok(0);
        }
        self.tick += 1;
        let (now, pos) = (self.tick, self.pos);
        let Some((start, _)) = self.span_at(pos) else {
            let to = pos.saturating_add(buf.len() as u64).min(self.len);
            self.miss = Some(NeedBytes { from: pos, to });
            return Err(io::Error::other(format!(
                "bytes {pos}..{to} are not fetched yet"
            )));
        };
        let h = self.spans.get_mut(&start).expect("found");
        h.used = now;
        let off = (pos - start) as usize;
        let n = buf.len().min(h.data.len() - off);
        buf[..n].copy_from_slice(&h.data[off..off + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for SparseFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        let at = at.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before 0"))?;
        self.pos = at;
        Ok(at)
    }
}

/// One sample of a track in decode order: where its bytes are and when it is shown (`pts` in
/// the track's timescale: after the edit list for video, the composition time for audio).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleRef {
    pub offset: u64,
    pub size: u32,
    pub key: bool,
    pub pts: i64,
    pub duration: u32,
}

/// A track as WebCodecs is configured with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyTrack {
    /// The WebCodecs codec string (`av01.0.08M.08`, `avc1.640028`, `opus`).
    pub codec: String,
    /// `VideoDecoderConfig.description` / `AudioDecoderConfig.description`: the `av1C` or
    /// `avcC` payload, or an `OpusHead` made from `dOps`.
    pub description: Vec<u8>,
    pub samples: u64,
    pub timescale: u32,
}

/// The proxy's Opus track (recipe v2) and its edit list: `priming` samples to drop at the
/// start, then `segment` samples to present (6C Decision 22; trimmed in our code, Decision 13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyAudio {
    pub track: ProxyTrack,
    pub sample_rate: u32,
    pub channels: u16,
    pub priming: u32,
    pub segment: u64,
}

/// What `open_proxy` reads from the `moov`: the tracks' configurations and sample tables. The
/// proxy holds one frame per original frame in order (spec §7.1), so video sample `i` (decode
/// order) is original frame `i` (Decision 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyIndex {
    pub video: ProxyTrack,
    pub coded: Size,
    pub audio: Option<ProxyAudio>,
    video_samples: Vec<SampleRef>,
    audio_samples: Vec<SampleRef>,
}

impl ProxyIndex {
    pub fn video_samples(&self) -> &[SampleRef] {
        &self.video_samples
    }

    pub fn audio_samples(&self) -> &[SampleRef] {
        &self.audio_samples
    }

    /// The keyframe a decode of video sample `sample` starts from (proxies are closed-GOP).
    pub fn keyframe_at_or_before(&self, sample: u64) -> u64 {
        let Some(last) = self.video_samples.len().checked_sub(1) else {
            return 0;
        };
        let end = usize::try_from(sample).unwrap_or(usize::MAX).min(last);
        self.video_samples[..=end]
            .iter()
            .rposition(|s| s.key)
            .unwrap_or(0) as u64
    }
}

/// One encoded sample for `EncodedVideoChunk` / `EncodedAudioChunk`: times in microseconds,
/// floored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub data: Vec<u8>,
    pub key: bool,
    pub pts_us: i64,
    pub dur_us: u64,
}

/// Reads the proxy's `moov` through `fin-container`'s demuxer (its `Limits` unchanged). `Need`
/// while the bytes it reads are not held: from the first missing byte, at least
/// [`FIRST_FETCH`] (the whole `moov` of a proxy in one fetch, as proxies are `moov` first).
///
/// Each call reads from byte 0 again, so the bytes it reads must stay held: `MEDIA_LIMIT` once
/// they would pass half the file's cap (else a file whose boxes are spread out, like a
/// fragmented one, would evict its own start and ask for ranges forever).
/// `UNSUPPORTED_CONTAINER` for a fragmented MP4 or any other container (proxies are neither).
pub fn open_proxy(file: &mut SparseFile) -> Result<Step<ProxyIndex>, CoreError> {
    file.take_missing();
    // The index is built from the demuxer's tables alone (no further reads).
    let opened = Demuxer::open(&mut *file, &proxy_limits()).and_then(|d| {
        proxy_container(d.info())?;
        index(&d)
    });
    if let Some(miss) = file.take_missing() {
        let need = NeedBytes {
            from: miss.from,
            to: miss.to.max(miss.from + FIRST_FETCH).min(file.len()),
        };
        let (after, max) = (file.held() + (need.to - need.from), file.cap() / 2);
        if after > max {
            return Err(CoreError::new(
                "MEDIA_LIMIT",
                "opening the proxy reads more than half the bytes it may hold",
            )
            .with_details(json!({ "limit": "openBytes", "value": after, "max": max })));
        }
        return Ok(Step::Need(need));
    }
    opened.map(Step::Ready)
}

fn proxy_container(info: &MediaInfo) -> Result<(), CoreError> {
    if info.container == ContainerKind::Mp4 && !info.fragmented {
        return Ok(());
    }
    Err(CoreError::new(
        "UNSUPPORTED_CONTAINER",
        "a proxy is an MP4 with one moov (not fragmented)",
    )
    .with_details(json!({ "container": info.container, "fragmented": info.fragmented }))
    .with_fix("request the proxy again; the server writes proxies as plain MP4"))
}

fn index<R: Read + Seek>(d: &Demuxer<R>) -> Result<ProxyIndex, CoreError> {
    let v = d.video().ok_or_else(|| {
        CoreError::new("MEDIA_CORRUPT", "the proxy has no video track")
            .with_details(json!({ "at": "moov" }))
    })?;
    let (codec, description) = video_codec(&v.config)?;
    let mut video_samples: Vec<SampleRef> = (0..v.sample_count())
        .filter_map(|i| v.sample(i))
        .map(|s| SampleRef {
            offset: s.offset,
            size: s.size,
            key: s.keyframe,
            pts: s.cts,
            duration: s.duration,
        })
        .collect();
    // Presented samples take their time after the edit list (a delayed first frame).
    for f in v.table.frames() {
        if let Some(s) = video_samples.get_mut(f.decode_index as usize) {
            s.pts = f.pts;
        }
    }
    let video = ProxyTrack {
        codec,
        description,
        samples: video_samples.len() as u64,
        timescale: v.table.timescale(),
    };
    let (audio, audio_samples) = match (d.audio(), d.info().audio.as_ref()) {
        // Recipe v2's audio is Opus; any other track is not the preview's (none is made).
        (Some(a), Some(info)) if matches!(a.config, CodecConfig::Opus { .. }) => {
            let CodecConfig::Opus { dops } = &a.config else {
                unreachable!("matched above")
            };
            let samples: Vec<SampleRef> = (0..a.sample_count())
                .filter_map(|i| a.sample(i))
                .map(|s| SampleRef {
                    offset: s.offset,
                    size: s.size,
                    key: true,
                    pts: s.cts,
                    duration: s.duration,
                })
                .collect();
            let ticks: u64 = samples.iter().map(|s| s.duration as u64).sum();
            let total = ticks as u128 * info.sample_rate as u128 / a.timescale.max(1) as u128;
            let segment = (total as u64)
                .saturating_sub(info.priming as u64)
                .saturating_sub(info.padding as u64);
            let audio = ProxyAudio {
                track: ProxyTrack {
                    codec: "opus".into(),
                    description: opus_head(dops)?,
                    samples: samples.len() as u64,
                    timescale: a.timescale,
                },
                sample_rate: info.sample_rate,
                channels: info.channels,
                priming: info.priming,
                segment,
            };
            (Some(audio), samples)
        }
        _ => (None, Vec::new()),
    };
    Ok(ProxyIndex {
        video,
        coded: v.coded,
        audio,
        video_samples,
        audio_samples,
    })
}

/// Video sample `sample` (decode order) as a chunk; `Need` its bytes while they are not held.
pub fn chunk(
    file: &mut SparseFile,
    idx: &ProxyIndex,
    sample: u64,
) -> Result<Step<Chunk>, CoreError> {
    read_chunk(
        file,
        &idx.video_samples,
        idx.video.timescale,
        sample,
        "video",
    )
}

/// Audio packet `packet` (decode order) of the Opus track, its time before the edit list.
pub fn audio_chunk(
    file: &mut SparseFile,
    idx: &ProxyIndex,
    packet: u64,
) -> Result<Step<Chunk>, CoreError> {
    let ts = idx.audio.as_ref().map_or(1, |a| a.track.timescale);
    read_chunk(file, &idx.audio_samples, ts, packet, "audio")
}

fn read_chunk(
    file: &mut SparseFile,
    samples: &[SampleRef],
    timescale: u32,
    n: u64,
    track: &str,
) -> Result<Step<Chunk>, CoreError> {
    let s = *usize::try_from(n)
        .ok()
        .and_then(|i| samples.get(i))
        .ok_or_else(|| {
            CoreError::new(
                "INVALID_RANGE",
                format!("the {track} track has no sample {n}"),
            )
            .with_details(json!({ "track": track, "sample": n, "samples": samples.len() }))
        })?;
    let max = Limits::default().max_box_bytes;
    if s.size as u64 > max {
        return Err(
            CoreError::new("MEDIA_LIMIT", "a sample is larger than maxBoxBytes")
                .with_details(json!({ "limit": "maxBoxBytes", "value": s.size, "max": max })),
        );
    }
    let to = s.offset + s.size as u64;
    if to > file.len() {
        return Err(
            CoreError::new("MEDIA_CORRUPT", format!("{track} sample {n} is cut short"))
                .with_details(json!({ "at": "mdat", "offset": s.offset })),
        );
    }
    if !file.covers(s.offset, to) {
        return Ok(Step::Need(NeedBytes { from: s.offset, to }));
    }
    let mut data = vec![0u8; s.size as usize];
    file.seek(SeekFrom::Start(s.offset))
        .and_then(|_| file.read_exact(&mut data))
        .map_err(|e| CoreError::new("INTERNAL", format!("a held range did not read: {e}")))?;
    let us = |ticks: i128| i64::try_from((ticks * 1_000_000).div_euclid(timescale.max(1) as i128));
    let (Ok(pts_us), Ok(end_us)) = (us(s.pts as i128), us(s.pts as i128 + s.duration as i128))
    else {
        return Err(CoreError::new(
            "MEDIA_CORRUPT",
            format!("{track} sample {n}'s time does not fit in microseconds"),
        )
        .with_details(json!({ "at": track, "sample": n, "pts": s.pts, "timescale": timescale })));
    };
    Ok(Step::Ready(Chunk {
        data,
        key: s.key,
        pts_us,
        dur_us: (end_us as i128 - pts_us as i128).max(0) as u64,
    }))
}
