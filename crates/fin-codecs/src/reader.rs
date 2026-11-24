//! Random access by presentation index: `FrameReader` decodes from the sync sample
//! `decode_start` names, keeps the frames it decoded since (up to a cap), and continues
//! forward when the next request is ahead in the same run or still in the decoder (a
//! frame-threaded decoder holds several frames in flight). Samples go to the decoder with their
//! sync flags; a hardware decoder's session that answers `Restart` after a hang (6B-2
//! Decision 9) is sent the run again from that sync sample.

use std::collections::VecDeque;
use std::io::{Read, Seek};
use std::sync::Arc;

use fin_container::{Demuxer, Limits, VideoTrack};
use fin_core::CoreError;
use fin_media::{MediaInfo, SampleTable, decode_start};
use serde_json::json;

use crate::av1::DecodeThreads;
use crate::config::DecoderConfig;
use crate::frame::DecodedFrame;
use crate::registry::{ProbeResult, open_decoder};
use crate::traits::{BackendId, VideoDecoder};

/// Decoded frames kept for reuse.
const CACHE: usize = 64;

/// The bytes of a frame's planes.
fn frame_bytes(f: &DecodedFrame) -> usize {
    f.planes.iter().map(|p| p.data.len()).sum()
}

/// A decoder's error for presented frame `index`: its details (the OS status of a platform
/// decoder) kept, with `backend` and `frame` set.
fn at(e: CoreError, backend: &str, index: usize) -> CoreError {
    let mut d = match e.details {
        serde_json::Value::Object(ref m) => m.clone(),
        _ => serde_json::Map::new(),
    };
    d.insert("backend".into(), json!(backend));
    d.insert("frame".into(), json!(index));
    e.with_details(serde_json::Value::Object(d))
}

/// A demuxer, a decoder and the track's tables.
pub struct FrameReader<R: Read + Seek> {
    demux: Demuxer<R>,
    /// The demuxer's own track, shared with the decoder session the reader opens (#602, #627).
    track: Arc<VideoTrack>,
    decoder: Box<dyn VideoDecoder>,
    /// The run in progress: the sample it began at (a sync sample) and the next one to send,
    /// both in decode order.
    run: Option<(usize, usize)>,
    /// Composition times sent in this run whose frames have not come out yet.
    in_flight: VecDeque<i64>,
    /// The run reached the last sample and the decoder was told the stream ended.
    ended: bool,
    cache: VecDeque<DecodedFrame>,
    /// The bytes of the frames in `cache`.
    cached: usize,
    /// The most bytes `cache` keeps (the newest frame is always kept).
    cache_cap: usize,
    buf: Vec<u8>,
}

impl<R: Read + Seek> FrameReader<R> {
    /// Opens the file's first video track with a decoder from `caps` (default threading).
    pub fn open(r: R, limits: &Limits, caps: &ProbeResult) -> Result<Self, CoreError> {
        Self::open_with(r, limits, caps, DecodeThreads::default())
    }

    /// [`FrameReader::open`] with the decoder's threads and frames in flight chosen.
    pub fn open_with(
        r: R,
        limits: &Limits,
        caps: &ProbeResult,
        threads: DecodeThreads,
    ) -> Result<Self, CoreError> {
        Self::open_with_limit(r, limits, caps, threads, crate::av1::MAX_PIXELS)
    }

    /// [`FrameReader::open_with`] refusing pictures of more than `max_pixels` pixels
    /// (`DECODE_FAILED` before the decoder allocates for them).
    pub fn open_with_limit(
        r: R,
        limits: &Limits,
        caps: &ProbeResult,
        threads: DecodeThreads,
        max_pixels: u32,
    ) -> Result<Self, CoreError> {
        Self::from_demuxer_with_limit(Demuxer::open(r, limits)?, caps, threads, max_pixels)
    }

    /// A reader on a demuxer the caller already opened and checked, sharing its track: one
    /// sample table for both (#650), the demuxer moved in rather than a second one opened.
    pub fn from_demuxer(demux: Demuxer<R>, caps: &ProbeResult) -> Result<Self, CoreError> {
        Self::from_demuxer_with_limit(
            demux,
            caps,
            DecodeThreads::default(),
            crate::av1::MAX_PIXELS,
        )
    }

    fn from_demuxer_with_limit(
        demux: Demuxer<R>,
        caps: &ProbeResult,
        threads: DecodeThreads,
        max_pixels: u32,
    ) -> Result<Self, CoreError> {
        let track = demux.video_arc().map(Arc::clone).ok_or_else(|| {
            CoreError::new("NOT_FOUND", "the file has no video track")
                .with_details(json!({ "kind": "videoTrack" }))
        })?;
        let decoder = open_decoder(
            &DecoderConfig {
                threads,
                max_pixels,
                ..DecoderConfig::shared(&track)
            },
            caps,
        )?;
        Ok(FrameReader {
            demux,
            track,
            decoder,
            run: None,
            in_flight: VecDeque::new(),
            ended: false,
            cache: VecDeque::new(),
            cached: 0,
            cache_cap: usize::MAX,
            buf: Vec::new(),
        })
    }

    /// Keeps at most `bytes` of decoded frames (the newest is kept whatever its size); older
    /// ones are dropped as new ones arrive.
    pub fn set_cache_cap(&mut self, bytes: usize) {
        self.cache_cap = bytes;
        self.shrink(0);
    }

    /// The bytes of decoded frames held for reuse.
    pub fn cached_bytes(&self) -> usize {
        self.cached
    }

    /// Drops every cached frame (the decoder's run goes on; a later request for a dropped
    /// frame decodes it again).
    pub fn drop_cache(&mut self) {
        self.cache.clear();
        self.cached = 0;
    }

    /// Drops the oldest frames until `incoming` more bytes fit under the cap and the count
    /// under [`CACHE`]; with nothing incoming the newest frame stays whatever its size.
    fn shrink(&mut self, incoming: usize) {
        let floor = usize::from(incoming == 0);
        while self.cache.len() > floor
            && (self.cache.len() >= CACHE || self.cached + incoming > self.cache_cap)
        {
            if let Some(old) = self.cache.pop_front() {
                self.cached -= frame_bytes(&old);
            }
        }
    }

    pub fn info(&self) -> &MediaInfo {
        self.demux.info()
    }

    /// The decoder's backend (`dav1d`, …).
    pub fn backend(&self) -> BackendId {
        self.decoder.backend()
    }

    pub fn table(&self) -> &SampleTable {
        &self.track.table
    }

    /// Passes a job's cancel to the decoder (a hardware decoder's session ends its waits with
    /// `JOB_CANCELLED` once `token` is set; other decoders ignore it).
    pub fn set_cancel(&mut self, token: std::sync::Arc<std::sync::atomic::AtomicBool>) {
        self.decoder.set_cancel(token);
    }

    /// The decoder moved to another after a hang and lost the packets since the sync sample of
    /// pts `from`: the run goes on from that sample (frames decoded since are decoded again).
    fn restart_at(&mut self, from: i64) {
        let Some((began, n)) = self.run else {
            return;
        };
        let at = (began..n)
            .rev()
            .find(|&k| self.track.sample(k).is_some_and(|s| s.cts == from))
            .unwrap_or(began);
        self.drop_cache();
        self.in_flight.clear();
        self.ended = false;
        self.run = Some((began, at));
    }

    /// Presented frame `index` (an index into `table().frames()`, as `frame_at` gives it).
    pub fn frame(&mut self, index: usize) -> Result<&DecodedFrame, CoreError> {
        let f = *self.track.table.frames().get(index).ok_or_else(|| {
            CoreError::new("INVALID_RANGE", "no such frame")
                .with_details(json!({ "frame": index, "frames": self.track.table.len() }))
        })?;
        let d = f.decode_index as usize;
        // Frames come out with the composition time they were sent with.
        let want = self.track.sample(d).map(|s| s.cts).unwrap_or(f.pts);
        if let Some(k) = self.cache.iter().position(|c| c.pts == want) {
            return Ok(&self.cache[k]);
        }
        let start = decode_start(&self.track.table, index);
        // Continue only a run that began at or before `start` (it holds every reference the
        // frame needs) and has not passed the frame, or has sent it and the frame is still in
        // the decoder.
        let ahead = |n: usize| n <= d || self.in_flight.contains(&want);
        let resume =
            matches!(self.run, Some((began, n)) if began <= start && n >= start && ahead(n));
        if !resume {
            self.decoder.flush()?;
            self.drop_cache();
            self.in_flight.clear();
            self.ended = false;
            self.run = Some((start, start));
        }
        let total = self.track.sample_count();
        loop {
            if let Some(from) = self.decoder.take_restart() {
                self.restart_at(from);
            }
            let backend = self.decoder.backend().0;
            while let Some(frame) = self.decoder.receive().map_err(|e| at(e, backend, index))? {
                if let Some(k) = self.in_flight.iter().position(|&p| p == frame.pts) {
                    self.in_flight.remove(k);
                }
                let hit = frame.pts == want;
                let bytes = frame_bytes(&frame);
                self.shrink(bytes);
                self.cached += bytes;
                self.cache.push_back(frame);
                if hit {
                    return Ok(self.cache.back().expect("just pushed"));
                }
            }
            if let Some(from) = self.decoder.take_restart() {
                self.restart_at(from);
                continue;
            }
            let (began, n) = self.run.expect("a run is in progress");
            if n >= total && !self.ended {
                self.decoder.finish()?;
                self.ended = true;
                continue;
            }
            if n >= total {
                self.run = None;
                return Err(CoreError::new(
                    "DECODE_FAILED",
                    "the decoder did not produce the frame",
                )
                .with_details(json!({ "backend": self.decoder.backend().0, "frame": index })));
            }
            let s = self.track.sample(n).expect("n < total");
            self.demux
                .read_sample(self.track.track, n as u32, &mut self.buf)?;
            self.run = Some((began, n + 1));
            self.in_flight.push_back(s.cts);
            if let Err(e) = self.decoder.send_sync(&self.buf, s.cts, s.keyframe) {
                self.run = None;
                return Err(at(e, self.decoder.backend().0, index));
            }
        }
    }
}

#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use fin_container::Limits;

    use super::FrameReader;
    use crate::fixture::{ClipSpec, pattern_clip};
    use crate::registry::ProbeResult;

    #[test]
    fn the_reader_shares_the_demuxers_track() {
        let clip = pattern_clip(&ClipSpec::default()).unwrap();
        let r = FrameReader::open(
            Cursor::new(clip),
            &Limits::default(),
            &ProbeResult::software_only(),
        )
        .unwrap();
        // The reader and the demuxer hold one `Arc`; a decoder session (d3d11va only, here
        // software) holds it too, which `tests/decoder_session.rs` `a_session_shares_its_track`
        // covers.
        let held = r.demux.video_arc().expect("a video track");
        assert!(Arc::ptr_eq(&r.track, held), "one track, not a copy (#627)");
    }
}
