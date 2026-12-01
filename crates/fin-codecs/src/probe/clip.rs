//! The probe's test clips (plan 6B-1 Decision 19): a 16-frame 540p NV12 clip each hardware
//! encoder must encode under `ENCODER_HUNG`'s deadline (Decision 20; the encoder session's own),
//! the same clip intra-only for Decision 8's speed, concurrent sessions up to [`MAX_SESSIONS`],
//! and the one-frame fixtures a platform decoder must decode (an encoder's clip muxed in memory).
//!
//! Every session is opened through `open_encoder` with `EncodePurpose::Proxy` on a
//! [`ProbeResult`] of the one backend under test, so the policy and the hang deadline apply as
//! they do to a proxy job, and no other encoder stands in for it. A clip or fixture that misses
//! its deadline is tried once more within [`Deadlines::retry`] while the probe's
//! [`RetryBudget`] lasts (#1018: a missed deadline is not evidence of no capability), and so is
//! a clip whose session did not open for a transient reason ([`Failure::transient`]).

use std::cell::Cell;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use fin_container::{CodecConfig, Demuxer, Limits, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::{CoreError, Rational};
use fin_media::backend::EncodePurpose;
use fin_media::jobs::ExclusionReason;
use fin_media::{ColourTags, Rotation, Size, VideoCodec};
use serde_json::json;

use crate::config::{DecoderConfig, EncoderConfig, Gop, RateControl};
use crate::frame::{EncodedPacket, RawFrame};
use crate::hung::abandoned::Abandoned;
use crate::hung::{EncoderSession, Fed, Output};
use crate::registry::{DecoderBackend, EncoderBackend, ProbeResult, open_encoder_within};

/// Frames in a test clip.
pub const CLIP_FRAMES: u32 = 16;
/// The test clip's size: the `540` proxy tier's.
pub const CLIP_SIZE: Size = Size::new(960, 540);
/// The test clip's rate (Decision 20's deadline is `max(2 s, 120 frames)` at it: 4 s).
pub const CLIP_RATE: i64 = 30;
/// Concurrent sessions counted at most (`sessionLimit`).
pub const MAX_SESSIONS: u32 = 4;
/// Keyframe spacing of the test clip (the `540` tier's 0.25 s at 30 fps, rounded up).
const KEY_EVERY: u32 = 8;
/// How long a decoder may take over its one-frame fixture: `ENCODER_HUNG`'s deadline at the
/// clip's rate (Decision 20, `max(2 s, 120 frames)` at 30 fps), the encoders' own.
pub const DECODE_DEADLINE: Duration = Duration::from_secs(4);
/// The deadline of the one retry of a test clip or fixture that missed its own (#1018): three
/// times [`DECODE_DEADLINE`], the clip's `ENCODER_HUNG` deadline. The probe's alone; a job's
/// encoder keeps `ENCODER_HUNG`'s.
pub const RETRY_DEADLINE: Duration = Duration::from_secs(12);
/// What the retries of one probe may take, all told (#1018 review B1): one [`RETRY_DEADLINE`]
/// (a retry that hangs spends it all; late ones that pass leave the rest to others). However
/// many backends miss their deadline, retrying adds at most this to the probe; once it is
/// spent, a backend that missed is left out as `hung` without a retry (its rows `unknown`, the
/// report provisional), so `media.capabilities` stays within its job's timers.
pub const RETRY_BUDGET: Duration = RETRY_DEADLINE;

/// The probe's deadlines (tests shorten them, [`crate::probe::probe_within`]).
#[derive(Debug, Clone, Copy)]
pub struct Deadlines {
    /// A test clip's session (`None`: `ENCODER_HUNG`'s, the encoder config's own).
    pub clip: Option<Duration>,
    /// An intra-only clip's session (`None`: `ENCODER_HUNG`'s). It has no retry: one that
    /// misses it makes the report provisional.
    pub intra: Option<Duration>,
    /// A decoder's fixture.
    pub decode: Duration,
    /// The retry of a clip or a fixture that missed its deadline.
    pub retry: Duration,
    /// What all the retries of one probe may take ([`RetryBudget`]).
    pub budget: Duration,
}

impl Default for Deadlines {
    fn default() -> Self {
        Deadlines {
            clip: None,
            intra: None,
            decode: DECODE_DEADLINE,
            retry: RETRY_DEADLINE,
            budget: RETRY_BUDGET,
        }
    }
}

/// What the retries of one probe may still take ([`Deadlines::budget`]).
pub struct RetryBudget {
    left: Cell<Duration>,
    /// Less left than this, a retry is not tried: a first attempt's deadline
    /// ([`Deadlines::decode`]), so no retry is less patient than the attempt it repeats.
    floor: Duration,
    retry: Duration,
}

impl RetryBudget {
    pub fn new(d: &Deadlines) -> RetryBudget {
        RetryBudget {
            left: Cell::new(d.budget),
            floor: d.decode.min(d.retry),
            retry: d.retry,
        }
    }

    /// `attempt` with the retry's deadline (at most what is left), its time taken from the
    /// budget; `None`, not tried, once the budget is spent.
    pub fn retry<T>(&self, attempt: impl FnOnce(Duration) -> T) -> Option<T> {
        let left = self.left.get();
        if left.is_zero() || left < self.floor {
            return None;
        }
        let started = Instant::now();
        let r = attempt(self.retry.min(left));
        self.left.set(left.saturating_sub(started.elapsed()));
        Some(r)
    }
}

/// The test clip: frame `i` is a luma ramp with a bright block moving across it, so every
/// frame differs from the last (an encoder cannot skip it) and the clip is the same each run.
pub fn frames(size: Size, count: u32) -> Vec<RawFrame> {
    let (w, h) = (size.width as usize, size.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    (0..count)
        .map(|i| {
            let i = i as usize;
            let mut y = vec![0u8; w * h];
            for (r, row) in y.chunks_exact_mut(w).enumerate() {
                for (c, v) in row.iter_mut().enumerate() {
                    *v = (16 + (c * 200 / w.max(1) + r * 20 / h.max(1) + i * 3) % 220) as u8;
                }
            }
            let (bx, by, side) = ((i * 37) % w.max(1), (i * 23) % h.max(1), (h / 6).max(2));
            for r in by..(by + side).min(h) {
                y[r * w + bx..r * w + (bx + side).min(w)].fill(235);
            }
            let uv = (0..cw * ch)
                .flat_map(|k| {
                    [
                        (64 + (k + i * 5) % 128) as u8,
                        (192 - (k / cw + i) % 128) as u8,
                    ]
                })
                .collect();
            RawFrame::nv12(size, y, uv)
        })
        .collect()
}

/// The config of a test clip in `codec` at `size` (intra-only when `intra`), for `backend`'s
/// adapter.
fn config(
    backend: &Arc<dyn EncoderBackend>,
    codec: VideoCodec,
    size: Size,
    intra: bool,
) -> EncoderConfig {
    EncoderConfig {
        codec,
        profile: None,
        size,
        rate: Rational::from_int(CLIP_RATE),
        gop: Gop {
            key_every_frames: KEY_EVERY,
            closed: true,
            intra_only: intra,
            b_frames: false,
        },
        // The proxies' quality setting (VideoToolbox maps it onto its quality; SVT-AV1 takes it).
        rc: RateControl::Crf(38),
        purpose: EncodePurpose::Proxy,
        adapter: backend.adapter(),
        preset: None,
        threads: 1,
        colour: ColourTags::BT709,
    }
}

/// A test clip that came out whole.
pub struct Encoded {
    /// The session, still open (it counts towards the session limit).
    pub session: EncoderSession,
    pub packets: Vec<EncodedPacket>,
    pub config: CodecConfig,
    /// From the first frame sent to the last packet (opening excluded).
    pub took: Duration,
}

/// Why a clip failed: Decision 19's reason and the error's code.
#[derive(Debug)]
pub struct Failure {
    pub reason: ExclusionReason,
    pub code: String,
    /// The session hung after it opened: its abandoned thread may still hold the encoder (and
    /// so one of the backend's sessions, which [`count_sessions`] counts as taken while it
    /// does).
    pub wedged: Option<Abandoned>,
    /// It did not open, and not for a reason that says it cannot here
    /// ([`super::open_failure::definite`]): perhaps the machine's load, so retried once, then
    /// its rows `unknown` and the report provisional (#1018).
    pub transient: bool,
}

impl Failure {
    fn of(e: &CoreError, opening: bool) -> Failure {
        let hung = e.code == "ENCODER_HUNG";
        let reason = if hung {
            ExclusionReason::Hung
        } else if opening {
            ExclusionReason::OpenFailed
        } else {
            ExclusionReason::Failed
        };
        Failure {
            reason,
            code: e.code.clone(),
            wedged: None,
            transient: reason == ExclusionReason::OpenFailed && !super::open_failure::definite(e),
        }
    }

    /// A clip that came out malformed (a missing, extra or repeated packet, no keyframe first).
    fn malformed() -> Failure {
        Failure {
            reason: ExclusionReason::Failed,
            code: "ENCODE_FAILED".into(),
            wedged: None,
            transient: false,
        }
    }

    /// This failure, once `session` is ended: closed, so the encoder is dropped and its session
    /// counts free again before the next is opened (plan 6B-1 Task 8 review O2), unless it hung
    /// (its thread is abandoned, never waited for, and kept in [`Failure::wedged`]).
    fn ending(mut self, session: EncoderSession) -> Failure {
        if self.reason == ExclusionReason::Hung {
            self.wedged = Some(session.abandon());
        } else {
            session.close();
        }
        self
    }
}

/// Opens a session of `backend` alone for a clip in `codec` (its hang deadline `deadline`, else
/// `ENCODER_HUNG`'s).
pub fn open(
    backend: &Arc<dyn EncoderBackend>,
    codec: VideoCodec,
    size: Size,
    intra: bool,
    deadline: Option<Duration>,
) -> Result<EncoderSession, CoreError> {
    let only = ProbeResult::new(Vec::new(), vec![backend.clone()]);
    open_encoder_within(&config(backend, codec, size, intra), &only, deadline)
}

/// Encodes `frames` with `backend` alone and checks the result: one packet per frame with its
/// pts, a keyframe first, a configuration record. A hang (past `deadline`, else
/// `ENCODER_HUNG`'s), an error or a malformed result fails.
pub fn encode(
    backend: &Arc<dyn EncoderBackend>,
    codec: VideoCodec,
    frames: &[RawFrame],
    intra: bool,
    deadline: Option<Duration>,
) -> Result<Encoded, Failure> {
    let size = frames.first().map_or(CLIP_SIZE, |f| f.size);
    let mut session =
        open(backend, codec, size, intra, deadline).map_err(|e| Failure::of(&e, true))?;
    let started = Instant::now();
    let packets = match drive(&mut session, frames) {
        Ok(p) => p,
        Err(e) => return Err(Failure::of(&e, false).ending(session)),
    };
    let took = started.elapsed();
    let mut seen: Vec<i64> = packets.iter().map(|p| p.pts).collect();
    seen.sort_unstable();
    let whole = seen.iter().copied().eq(0..frames.len() as i64);
    if !whole || !packets.first().is_some_and(|p| p.keyframe) {
        return Err(Failure::malformed().ending(session));
    }
    let config = match session.config() {
        Ok(c) => c,
        Err(e) => return Err(Failure::of(&e, false).ending(session)),
    };
    Ok(Encoded {
        session,
        packets,
        config,
        took,
    })
}

/// Sends every frame and collects the packets (a restart, which a one-candidate session never
/// asks for, is a failure).
fn drive(s: &mut EncoderSession, frames: &[RawFrame]) -> Result<Vec<EncodedPacket>, CoreError> {
    let restart = || CoreError::new("ENCODE_FAILED", "the test clip's session restarted");
    let mut packets = Vec::with_capacity(frames.len());
    for (i, f) in frames.iter().enumerate() {
        if s.send(f.clone(), i as i64, false)? == Fed::Restart {
            return Err(restart());
        }
        loop {
            match s.receive()? {
                Output::Packet(p) => packets.push(p),
                Output::Pending | Output::End => break,
                Output::Restart => return Err(restart()),
            }
        }
    }
    if s.finish()? == Fed::Restart {
        return Err(restart());
    }
    loop {
        match s.receive()? {
            Output::Packet(p) => packets.push(p),
            Output::End => return Ok(packets),
            Output::Pending => {}
            Output::Restart => return Err(restart()),
        }
    }
}

/// Opens sessions of `backend` beside the `held` ones and the `wedged` ones (a hung clip's)
/// until one fails or [`MAX_SESSIONS`] are taken: the session limit. A wedged session counts
/// only while its thread still holds the encoder, as seen just before each open (one that was
/// only late has finished and freed its session, #1018 review S2).
pub fn count_sessions(
    backend: &Arc<dyn EncoderBackend>,
    codec: VideoCodec,
    mut held: Vec<EncoderSession>,
    wedged: &[Abandoned],
) -> u32 {
    loop {
        let running = wedged.iter().filter(|w| w.running()).count() as u32;
        let taken = held.len() as u32 + running;
        if taken >= MAX_SESSIONS {
            return MAX_SESSIONS;
        }
        match open(backend, codec, CLIP_SIZE, false, None) {
            Ok(s) => held.push(s),
            Err(_) => return taken,
        }
    }
}

/// `packets` (in decode order, one per frame, no reordering) in an MP4 in memory; `None` when
/// the record is not one a decoder reads from a container (a fake's).
pub fn mux(config: &CodecConfig, size: Size, packets: &[EncodedPacket]) -> Option<Vec<u8>> {
    let build = || -> Result<Vec<u8>, CoreError> {
        let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default())?;
        let track = w.add_video(VideoTrackConfig {
            config: config.clone(),
            coded: size,
            timescale: CLIP_RATE as u32,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })?;
        for (k, p) in packets.iter().enumerate() {
            w.write(track, &p.data, k as i64, k as i64, 1, p.keyframe)?;
        }
        Ok(w.finish()?.into_inner())
    };
    match config {
        CodecConfig::Avc { .. } | CodecConfig::Hevc { .. } | CodecConfig::Av1 { .. } => {
            build().ok()
        }
        _ => None,
    }
}

/// How a decoder took its fixture.
#[derive(Debug)]
pub enum Decoded {
    /// A frame came out: whether the first was decoded on hardware.
    Frame(bool),
    /// It did not open, erred, or gave no frame.
    Failed,
    /// Nothing within the deadline: the decoding thread is abandoned (as a hung encoder's is,
    /// `hung.rs`), so a wedged decoder cannot hold up `media.capabilities`.
    Hung,
}

/// Decodes the fixture `mp4` with `decoder` alone, on a thread of its own, within `deadline`.
pub fn decode(decoder: &Arc<dyn DecoderBackend>, mp4: &[u8], deadline: Duration) -> Decoded {
    let (tx, rx) = channel();
    let (d, bytes) = (decoder.clone(), mp4.to_vec());
    let spawned = std::thread::Builder::new()
        .name("fin-probe-decode".into())
        .spawn(move || {
            let _ = tx.send(decode_here(&d, &bytes));
        });
    if spawned.is_err() {
        return Decoded::Failed;
    }
    match rx.recv_timeout(deadline) {
        Ok(Ok(hw)) => Decoded::Frame(hw),
        Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => Decoded::Failed,
        Err(RecvTimeoutError::Timeout) => Decoded::Hung,
    }
}

/// [`decode`] on the calling thread: `Ok(hw)` when a frame came out, else the error.
fn decode_here(decoder: &Arc<dyn DecoderBackend>, mp4: &[u8]) -> Result<bool, CoreError> {
    let mut d = Demuxer::open(Cursor::new(mp4), &Limits::default())?;
    // The demuxer's own track, shared rather than copied (#627): `read_sample` borrows `d`.
    let track = Arc::clone(
        d.video_arc()
            .ok_or_else(|| CoreError::new("MEDIA_CORRUPT", "the fixture has no video"))?,
    );
    let mut dec = decoder.open(&DecoderConfig::shared(&track))?;
    let mut buf = Vec::new();
    let mut first = None;
    for i in 0..track.sample_count() {
        d.read_sample(track.track, i as u32, &mut buf)?;
        dec.send(&buf, i as i64)?;
        while let Some(f) = dec.receive()? {
            first.get_or_insert(f.hw);
        }
    }
    dec.finish()?;
    while let Some(f) = dec.receive()? {
        first.get_or_insert(f.hw);
    }
    first.ok_or_else(|| {
        CoreError::new("DECODE_FAILED", "the fixture gave no frame")
            .with_details(json!({ "backend": decoder.entry().name }))
    })
}
