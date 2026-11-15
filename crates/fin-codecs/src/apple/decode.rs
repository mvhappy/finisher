//! VideoToolbox decoding (plan 6B-1 Task 4): one `VTDecompressionSession` per track, decoding
//! synchronously, with a presentation-order queue in front so `receive` behaves like dav1d's
//! (frames in pts order; `None` asks for the next packet; after `finish`, everything left).
//!
//! - **Reorder depth** comes from the track's own sample table: the most frames that are
//!   decoded before an earlier-presented one, so a frame leaves the queue once more than that
//!   many wait behind it (B-frames, open GOPs) and never before a frame that precedes it.
//! - **A lost session** (the OS tore it down: a GPU change, sleep) is rebuilt once and the
//!   packets since the last keyframe are sent again (their frames, already delivered, are
//!   dropped); a second loss, or one with no keyframe to restart from, is `DECODE_FAILED`.
//! - **Cancel** is the caller's between packets: every call here returns once its packet is
//!   decoded (no call waits on more input).

use std::collections::{BTreeMap, HashMap};

use fin_container::{CodecConfig, VideoTrack};
use fin_core::CoreError;
use fin_media::VideoCodec;
use serde_json::json;

use super::format::{self, Output as Path};
use super::session::{BACKEND, Session, decode_failed, lost, open_failed};
use super::sys::{Image, Status};
use super::transfer::Converter;
use crate::config::DecoderConfig;
use crate::frame::DecodedFrame;
use crate::registry::{codec_name, unavailable};
use crate::traits::{BackendId, VideoDecoder};

/// Packets kept for a replay after a lost session; beyond either bound there is none.
const REPLAY_PACKETS: usize = 600;
const REPLAY_BYTES: usize = 256 << 20;

/// The deepest reorder queue (H.264 and HEVC hold at most 16 pictures).
const MAX_DEPTH: usize = 16;

/// The packets since the last keyframe, for a replay.
#[derive(Default)]
struct History {
    packets: Vec<(Vec<u8>, i64)>,
    bytes: usize,
    /// The first packet kept was a keyframe and nothing was dropped since.
    whole: bool,
}

impl History {
    fn push(&mut self, data: &[u8], pts: i64, key: bool) {
        if key {
            self.packets.clear();
            self.bytes = 0;
            self.whole = true;
        }
        if !self.whole {
            return;
        }
        self.bytes += data.len();
        self.packets.push((data.to_vec(), pts));
        if self.packets.len() > REPLAY_PACKETS || self.bytes > REPLAY_BYTES {
            *self = History::default();
        }
    }
}

pub(crate) struct VtDecoder {
    session: Session,
    convert: Converter,
    codec: VideoCodec,
    /// The NAL length size (H.264, HEVC).
    nal_len: usize,
    depth: usize,
    max_pixels: u32,
    next_tag: u64,
    /// Packets sent since the last flush (the `frame` of an error).
    sent: u64,
    /// Packets in the session: tag → (pts, packet number).
    in_flight: HashMap<u64, (i64, u64)>,
    /// Decoded frames by (pts, tag), the earliest first out.
    ready: BTreeMap<(i64, u64), Image>,
    history: History,
    failed: Option<CoreError>,
    finished: bool,
}

/// The decoder for `cfg.track`: `CODEC_UNAVAILABLE` for a codec or sample entry VideoToolbox
/// does not take and for Dolby Vision profile 5; `MEDIA_CORRUPT` for a malformed record.
pub(crate) fn open(cfg: &DecoderConfig) -> Result<VtDecoder, CoreError> {
    let t = cfg.track;
    let codec = t.params.codec;
    let name = codec_name(codec);
    if format::dolby_vision_5(t.hdr.as_ref()) {
        return Err(unavailable(&name, "decode").with_details(json!({
            "codec": name, "direction": "decode", "reason": "dolbyVisionProfile5",
        })));
    }
    let ty =
        format::codec_type(codec, t.params.fourcc).ok_or_else(|| unavailable(&name, "decode"))?;
    let pixels = t.coded.width as u64 * t.coded.height as u64;
    if pixels > cfg.max_pixels as u64 {
        return Err(too_large(pixels));
    }
    if codec == VideoCodec::Vp9 {
        super::sys::register_vp9();
    }
    let desc = format::describe(t, ty)?;
    let path = format::output(t);
    let pixel_format = match path {
        Path::Copy { pixel_format } | Path::ToneMap { pixel_format, .. } => pixel_format,
    };
    let session = Session::open(desc, pixel_format).map_err(|s| open_failed(s, &name))?;
    let nal_len = match &t.config {
        CodecConfig::Avc { avcc } => format::avcc_sets(avcc)?.1 as usize,
        CodecConfig::Hevc { hvcc } => format::hvcc_sets(hvcc)?.1 as usize,
        _ => 4,
    };
    Ok(VtDecoder {
        session,
        convert: Converter::new(t, path),
        codec,
        nal_len,
        depth: reorder_depth(t),
        max_pixels: cfg.max_pixels,
        next_tag: 0,
        sent: 0,
        in_flight: HashMap::new(),
        ready: BTreeMap::new(),
        history: History::default(),
        failed: None,
        finished: false,
    })
}

fn too_large(pixels: u64) -> CoreError {
    CoreError::new(
        "DECODE_FAILED",
        "the picture is larger than this decoder takes",
    )
    .with_details(json!({ "backend": BACKEND.0, "reason": "maxPixels", "pixels": pixels }))
}

/// The most frames decoded ahead of a frame that is presented before them: with that many
/// frames waiting, the earliest is final.
pub(crate) fn reorder_depth(t: &VideoTrack) -> usize {
    let mut order: Vec<(i64, u32)> = (0..t.sample_count())
        .filter_map(|d| t.sample(d).map(|s| (s.cts, d as u32)))
        .collect();
    order.sort_unstable();
    let (mut furthest, mut depth) = (0usize, 0usize);
    for (p, &(_, d)) in order.iter().enumerate() {
        furthest = furthest.max(d as usize);
        depth = depth.max(furthest.saturating_sub(p));
    }
    depth.min(MAX_DEPTH)
}

/// Whether a packet starts a run a decoder can begin at: an IDR (H.264), an IRAP (HEVC), a
/// temporal unit with a sequence header (AV1), a VP9 key frame, any ProRes frame.
pub(crate) fn is_key(codec: VideoCodec, nal_len: usize, data: &[u8]) -> bool {
    match codec {
        VideoCodec::H264 => nal_types(data, nal_len).any(|b| b & 0x1f == 5),
        VideoCodec::Hevc => {
            nal_types(data, nal_len).any(|b| (16..=21).contains(&((b >> 1) & 0x3f)))
        }
        VideoCodec::Av1 => av1_has_sequence_header(data),
        VideoCodec::Vp9 => vp9_key(data),
        VideoCodec::ProRes => true,
        _ => false,
    }
}

/// The first byte of each length-prefixed NAL unit.
fn nal_types(data: &[u8], nal_len: usize) -> impl Iterator<Item = u8> + '_ {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let head = data.get(at..at.checked_add(nal_len)?)?;
        let len = head.iter().fold(0usize, |n, &b| (n << 8) | b as usize);
        let first = *data.get(at + nal_len)?;
        at = at.checked_add(nal_len + len)?;
        Some(first)
    })
}

/// An AV1 temporal unit (low-overhead OBUs, sizes present) holding a sequence header OBU.
fn av1_has_sequence_header(data: &[u8]) -> bool {
    let mut at = 0usize;
    while let Some(&h) = data.get(at) {
        let ty = (h >> 3) & 0xf;
        if ty == 1 {
            return true;
        }
        let ext = usize::from(h & 4 != 0);
        if h & 2 == 0 {
            return false;
        }
        let (mut size, mut n, mut i) = (0usize, 0u32, at + 1 + ext);
        loop {
            let Some(&b) = data.get(i) else { return false };
            size |= ((b & 0x7f) as usize) << (7 * n);
            i += 1;
            n += 1;
            if b & 0x80 == 0 || n == 8 {
                break;
            }
        }
        at = i.saturating_add(size);
    }
    false
}

/// A VP9 frame header's `frame_type` is key (VP9 bitstream §6.2).
fn vp9_key(data: &[u8]) -> bool {
    let Some(&b) = data.first() else { return false };
    if b >> 6 != 2 {
        return false;
    }
    let profile = ((b >> 5) & 1) | (((b >> 4) & 1) << 1);
    let at = if profile == 3 { 3 } else { 4 };
    let show_existing = (b >> (at - 1)) & 1;
    show_existing == 0 && (b >> (at - 2)) & 1 == 0
}

impl VtDecoder {
    /// Moves what the session delivered into the queue; the first failure is kept.
    fn collect(&mut self) {
        for out in self.session.take() {
            let Some((pts, frame)) = self.in_flight.remove(&out.tag) else {
                continue; // a replayed packet's frame, delivered before
            };
            if out.status != 0 {
                self.failed.get_or_insert(decode_failed(out.status, frame));
                continue;
            }
            if let (Some(img), false) = (out.image, out.dropped) {
                self.ready.insert((pts, out.tag), img);
            }
        }
    }

    /// Decodes one packet, rebuilding a lost session once and replaying from the last keyframe.
    fn decode(&mut self, data: &[u8], tag: u64, frame: u64) -> Result<(), CoreError> {
        let Err(s) = self.session.decode(data, tag) else {
            return Ok(());
        };
        if !lost(s) {
            self.in_flight.remove(&tag);
            return Err(decode_failed(s, frame));
        }
        self.recover(s, tag, frame)
    }

    /// A new session, fed the packets since the last keyframe (the current one last, under its
    /// own tag; the others get fresh tags, so their frames, delivered before, are dropped).
    fn recover(&mut self, s: Status, tag: u64, frame: u64) -> Result<(), CoreError> {
        if !self.history.whole || self.session.rebuild().is_err() {
            self.in_flight.clear();
            return Err(decode_failed(s, frame));
        }
        let packets = std::mem::take(&mut self.history.packets);
        let last = packets.len().saturating_sub(1);
        let mut result = Ok(());
        for (i, (data, _)) in packets.iter().enumerate() {
            let t = if i == last {
                tag
            } else {
                self.next_tag += 1;
                self.next_tag - 1
            };
            result = self.session.decode(data, t);
            if result.is_err() {
                break;
            }
        }
        self.history.packets = packets;
        result.map_err(|e| {
            self.in_flight.clear();
            decode_failed(e, frame)
        })
    }

    fn emit(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        let Some(((pts, _), img)) = self.ready.pop_first() else {
            return Ok(None);
        };
        let pixels = img.width() as u64 * img.height() as u64;
        if pixels > self.max_pixels as u64 {
            return Err(too_large(pixels));
        }
        let hw = self.session.hw();
        let f = self.convert.frame(&img, pts, hw);
        f.map(Some).map_err(|s| decode_failed(s, self.sent))
    }

    /// Tears the session down as a GPU change would (tests of the rebuild).
    #[cfg(feature = "testing")]
    pub(crate) fn invalidate_session(&self) {
        self.session.invalidate()
    }
}

impl VideoDecoder for VtDecoder {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        self.finished = false;
        let key = is_key(self.codec, self.nal_len, data);
        self.history.push(data, pts, key);
        let (tag, frame) = (self.next_tag, self.sent);
        self.next_tag += 1;
        self.sent += 1;
        self.in_flight.insert(tag, (pts, frame));
        self.decode(data, tag, frame)?;
        self.collect();
        match self.failed.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        self.collect();
        if let Some(e) = self.failed.take() {
            return Err(e);
        }
        if self.ready.len() > self.depth || (self.finished && !self.ready.is_empty()) {
            return self.emit();
        }
        Ok(None)
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        if let Err(s) = self.session.finish() {
            self.collect();
            return Err(decode_failed(s, self.sent));
        }
        self.finished = true;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        // Frames still in the decoder come out and are dropped with the rest.
        let _ = self.session.finish();
        let _ = self.session.take();
        self.in_flight.clear();
        self.ready.clear();
        self.history = History::default();
        self.failed = None;
        self.finished = false;
        self.sent = 0;
        Ok(())
    }

    fn backend(&self) -> BackendId {
        BACKEND
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframes_by_codec() {
        // H.264: an IDR slice behind an SPS; a P slice alone.
        let idr = [0, 0, 0, 2, 0x67, 0, 0, 0, 0, 1, 0x65];
        assert!(is_key(VideoCodec::H264, 4, &idr));
        assert!(!is_key(VideoCodec::H264, 4, &[0, 0, 0, 1, 0x41]));
        // HEVC: IDR_W_RADL (19) and CRA (21) are keys, TRAIL_R (1) is not.
        assert!(is_key(VideoCodec::Hevc, 4, &[0, 0, 0, 2, 19 << 1, 1]));
        assert!(is_key(VideoCodec::Hevc, 4, &[0, 0, 0, 2, 21 << 1, 1]));
        assert!(!is_key(VideoCodec::Hevc, 4, &[0, 0, 0, 2, 1 << 1, 1]));
        // AV1: a temporal delimiter (size 0) then a sequence header; a frame OBU alone.
        assert!(is_key(VideoCodec::Av1, 4, &[0x12, 0, 0x0a, 1, 0]));
        assert!(!is_key(VideoCodec::Av1, 4, &[0x12, 0, 0x32, 1, 0]));
        // VP9 profile 0: marker 2, show_existing 0, frame_type 0 (key) / 1.
        assert!(is_key(VideoCodec::Vp9, 4, &[0b1000_0000]));
        assert!(!is_key(VideoCodec::Vp9, 4, &[0b1000_0100]));
        // A truncated NAL never reads past the packet.
        assert!(!is_key(VideoCodec::H264, 4, &[0, 0, 0, 9, 0x41]));
    }

    #[test]
    fn history_keeps_from_the_last_keyframe() {
        let mut h = History::default();
        h.push(b"p", 0, false);
        assert!(!h.whole && h.packets.is_empty());
        h.push(b"k", 1, true);
        h.push(b"p", 2, false);
        assert_eq!(h.packets.len(), 2);
        h.push(b"k", 3, true);
        assert_eq!(h.packets.len(), 1);
        for i in 0..REPLAY_PACKETS {
            h.push(b"p", 4 + i as i64, false);
        }
        assert!(!h.whole && h.packets.is_empty());
    }
}
