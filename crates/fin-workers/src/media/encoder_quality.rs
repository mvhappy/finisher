//! `media.encoderQuality` v1 (6E Task 30, OD4; cold, pool `hwenc`): the per-machine quality
//! check of each hardware video encoder this worker's probe lists (class `gpu`, or `os` with
//! `hw: true`), by 6B-1's T5 method (`h264_round_trip_t5`, `ms_mft_round_trip_t5`).
//!
//! Each encoder alone (a [`ProbeResult`] of that one backend, so no other stands in for it)
//! encodes [`CHECK_FRAMES`] frames of the frame-id pattern (`fin_media::frame_id`, whose diagonal
//! gradient and bright edge move every frame) at 1080p30, VBR 8 Mb/s, a closed 1 s GOP and no
//! B-frames, through `open_encoder` with `EncodePurpose::Qualify` (this file is the only opener
//! for it, `scripts/check-encoder-call-sites.mjs`). The packets are muxed in memory and decoded
//! with this machine's decoder for the codec (the job's backends, as an export's verification
//! decodes). [`judge`] then passes it when every frame has PSNR ≥ 38 dB and SSIM ≥ 0.97, the frame
//! count and ids are exact, a keyframe is at each asked place and the stream is within
//! [`size_cap`]. A hang (`ENCODER_HUNG`), an error, or a stream this machine cannot read back is a
//! failed check, never the job's error: the job fails only on bad params, and on a cancel
//! (`JOB_CANCELLED`: seen between checks, and from the read-back decoder, #555), which is no
//! verdict on the encoder.
//!
//! Nothing is kept here: `finisherd` records the answer in its server data
//! (`media/encoder-quality.json`) keyed by the driver and the OS build.

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use fin_codecs::{
    EncodedPacket, EncoderBackend, EncoderConfig, EncoderSession, Fed, FrameReader, Gop, Output,
    ProbeResult, RateControl, RawFrame, open_encoder,
};
use fin_container::{CodecConfig, Limits, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::{CoreError, Rational};
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::backend::EncodePurpose;
use fin_media::frame_id;
use fin_media::jobs::{
    CHECK_BPS, CHECK_FPS, CHECK_FRAMES, CHECK_HEIGHT, CHECK_KEY_EVERY, CHECK_WIDTH, EncoderCaps,
    EncoderCheck, EncoderQualityParams, EncoderQualityResult, PSNR_CAP, PSNR_FLOOR,
    QUALITY_CHECK_VERSION, QualifyFailure, QualityWorst, SSIM_FLOOR, size_cap,
};
use fin_media::quality::{psnr_nv12, ssim_luma};
use fin_media::{ColourTags, PixelFormat, Rotation, Size, VideoCodec};
use serde_json::Value;

use super::{Warm, job_error};

/// What is encoded: T5's 1080p30 at 8 Mb/s by default; tests take a smaller one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spec {
    pub size: Size,
    pub frames: u32,
    pub fps: u32,
    pub bps: u32,
    pub key_every: u32,
}

impl Spec {
    pub const T5: Spec = Spec {
        size: Size::new(CHECK_WIDTH, CHECK_HEIGHT),
        frames: CHECK_FRAMES,
        fps: CHECK_FPS,
        bps: CHECK_BPS,
        key_every: CHECK_KEY_EVERY,
    };

    /// Frame `i` of the check: the frame-id pattern as NV12.
    pub fn frame(&self, i: u32) -> RawFrame {
        let p = frame_id::pattern(i, self.size.width, self.size.height, 0x6e30);
        let uv = p.u.iter().zip(&p.v).flat_map(|(u, v)| [*u, *v]).collect();
        RawFrame::nv12(self.size, p.y, uv)
    }

    fn cap(&self) -> u64 {
        size_cap(self.bps, self.frames, self.fps)
    }
}

/// A decoded picture as tight NV12 planes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Nv12 {
    pub size: Size,
    pub y: Vec<u8>,
    pub uv: Vec<u8>,
}

impl Nv12 {
    pub fn of(f: &RawFrame) -> Nv12 {
        Nv12 {
            size: f.size,
            y: f.planes[0].data.clone(),
            uv: f.planes[1].data.clone(),
        }
    }
}

/// What a round trip gave back: the decoded pictures in presentation order, whether each
/// packet (one a frame, in order) was a keyframe, the stream's bytes and the encode's seconds.
#[derive(Debug, Clone, Default)]
pub(crate) struct Trip {
    pub decoded: Vec<Nv12>,
    pub keyframes: Vec<bool>,
    pub bytes: u64,
    pub encode_secs: f64,
}

/// Why a round trip ended early: the encoder's or the decoder's error code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TripError {
    Encode(String),
    Decode(String),
}

/// One encoder's round trip (the machine's, or a test's fake).
pub(crate) trait Coder {
    fn round_trip(&self, spec: &Spec, frames: &[RawFrame]) -> Result<Trip, TripError>;
}

/// The machine's: `encoder` alone through `open_encoder` (`Qualify`), read back by `decoders`.
pub(crate) struct Machine<'a> {
    pub encoder: Arc<dyn EncoderBackend>,
    pub codec: VideoCodec,
    pub decoders: &'a ProbeResult,
    /// The job's cancel for the read-back decoder (#555).
    pub cancel: Arc<AtomicBool>,
}

impl Machine<'_> {
    fn config(&self, spec: &Spec) -> EncoderConfig {
        EncoderConfig {
            codec: self.codec,
            profile: None,
            size: spec.size,
            rate: Rational::from_int(i64::from(spec.fps)),
            gop: Gop {
                key_every_frames: spec.key_every,
                closed: true,
                intra_only: false,
                b_frames: false,
            },
            rc: RateControl::Vbr { bps: spec.bps },
            purpose: EncodePurpose::Qualify,
            adapter: self.encoder.adapter(),
            preset: None,
            // Software encoders' parallelism (a hardware one ignores it).
            threads: std::thread::available_parallelism().map_or(1, |n| n.get() as u32),
            colour: ColourTags::BT709,
        }
    }
}

impl Coder for Machine<'_> {
    fn round_trip(&self, spec: &Spec, frames: &[RawFrame]) -> Result<Trip, TripError> {
        let enc = |e: CoreError| TripError::Encode(e.code);
        let only = ProbeResult::new(Vec::new(), vec![self.encoder.clone()]);
        let mut session = open_encoder(&self.config(spec), &only).map_err(enc)?;
        // A hardware-preferring backend's session that runs in software (VideoToolbox may give
        // one), or that does not say (`hw_reported` `None`), judges nothing of the hardware
        // encoder: no verdict (`encode`).
        if self.encoder.hw() && session.hw_reported() != Some(true) {
            session.close();
            return Err(TripError::Encode("ENCODER_NOT_HARDWARE".into()));
        }
        let started = Instant::now();
        let packets = drive(&mut session, frames).map_err(enc)?;
        let encode_secs = started.elapsed().as_secs_f64();
        let config = session.config().map_err(enc)?;
        session.close();
        let keyframes = packets.iter().map(|p| p.keyframe).collect();
        let bytes = packets.iter().map(|p| p.data.len() as u64).sum();
        let mp4 = mux(config, spec, &packets).map_err(enc)?;
        let decoded = read_back(&mp4, self.decoders, &self.cancel, packets.len())
            .map_err(|e| TripError::Decode(e.code))?;
        Ok(Trip {
            decoded,
            keyframes,
            bytes,
            encode_secs,
        })
    }
}

/// Every frame through `s`, the packets in output order (a restart, which a one-candidate
/// session never asks for, is a failure).
fn drive(s: &mut EncoderSession, frames: &[RawFrame]) -> Result<Vec<EncodedPacket>, CoreError> {
    let restart = || CoreError::new("ENCODE_FAILED", "the quality check's session restarted");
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

/// The packets (one a frame, presentation order) in an MP4 in memory.
fn mux(config: CodecConfig, spec: &Spec, packets: &[EncodedPacket]) -> Result<Vec<u8>, CoreError> {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default())?;
    let track = w.add_video(VideoTrackConfig {
        config,
        coded: spec.size,
        timescale: spec.fps,
        rotation: Rotation::R0,
        pixel_aspect: Rational::from_int(1),
        colour: ColourTags::BT709,
        hdr: None,
    })?;
    for (k, p) in packets.iter().enumerate() {
        w.write(track, &p.data, k as i64, k as i64, 1, p.keyframe)?;
    }
    Ok(w.finish()?.into_inner())
}

/// The first `count` pictures of `mp4`, decoded by `decoders`, as tight NV12.
fn read_back(
    mp4: &[u8],
    decoders: &ProbeResult,
    cancel: &Arc<AtomicBool>,
    count: usize,
) -> Result<Vec<Nv12>, CoreError> {
    let mut r = FrameReader::open(Cursor::new(mp4.to_vec()), &Limits::default(), decoders)?;
    r.set_cancel(Arc::clone(cancel));
    let n = r.table().len().min(count);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let f = r.frame(i)?;
        out.push(tight_nv12(f.format, f.size, &f.planes)?);
    }
    Ok(out)
}

/// A decoded 8-bit 4:2:0 picture (`Nv12` or `I420`) as tight NV12.
fn tight_nv12(
    format: PixelFormat,
    size: Size,
    planes: &[fin_codecs::Plane; 3],
) -> Result<Nv12, CoreError> {
    let (w, h) = (size.width, size.height);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    // `bytes`: a sample's bytes (an NV12 UV plane's `width` counts sample pairs, two bytes each).
    // A plane smaller than the picture is a decode failure, not a panic.
    let rows = |p: &fin_codecs::Plane, width: u32, height: u32, bytes: usize| {
        let fits = p.width >= width
            && p.height >= height
            && (height == 0
                || p.data.len() >= (height as usize - 1) * p.stride + p.width as usize * bytes);
        if !fits {
            return Err(CoreError::new(
                "DECODE_FAILED",
                format!(
                    "the quality check read back a {}x{} plane for {width}x{height}",
                    p.width, p.height
                ),
            ));
        }
        Ok((0..height)
            .flat_map(|r| p.row(r, bytes)[..width as usize * bytes].to_vec())
            .collect::<Vec<u8>>())
    };
    let y = rows(&planes[0], w, h, 1)?;
    let uv = match format {
        PixelFormat::Nv12 => rows(&planes[1], cw, ch, 2)?,
        PixelFormat::I420 => {
            let (u, v) = (rows(&planes[1], cw, ch, 1)?, rows(&planes[2], cw, ch, 1)?);
            u.iter().zip(&v).flat_map(|(a, b)| [*a, *b]).collect()
        }
        other => {
            return Err(CoreError::new(
                "DECODE_FAILED",
                format!("the quality check reads 8-bit 4:2:0 back, not {other:?}"),
            ));
        }
    };
    Ok(Nv12 { size, y, uv })
}

/// The verdict on one round trip of `sent`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Verdict {
    pub pass: bool,
    pub worst: Option<QualityWorst>,
    pub fps: u32,
    pub frames: u32,
    pub bytes: u64,
    pub failure: Option<QualifyFailure>,
    pub code: Option<String>,
    pub frame: Option<u32>,
}

/// Judges a round trip (module docs). Every frame is measured so the worst is recorded even
/// when an earlier rule already failed; the first failure found (in the order: count, ids,
/// keyframes, size, PSNR, SSIM) is the reason. A trip that never came back (an encode, open,
/// hang or decode error) is `encode` or `decode`, which is no verdict
/// ([`QualifyFailure::verdict`]): `finisherd` keeps nothing for it and checks again.
pub(crate) fn judge(spec: &Spec, sent: &[RawFrame], trip: Result<Trip, TripError>) -> Verdict {
    let trip = match trip {
        Ok(t) => t,
        Err(e) => {
            let (failure, code) = match e {
                TripError::Encode(c) => (QualifyFailure::Encode, c),
                TripError::Decode(c) => (QualifyFailure::Decode, c),
            };
            return Verdict {
                pass: false,
                worst: None,
                fps: 0,
                frames: 0,
                bytes: 0,
                failure: Some(failure),
                code: Some(code),
                frame: None,
            };
        }
    };
    let mut fail: Option<(QualifyFailure, Option<u32>)> = None;
    let mut first = |f: QualifyFailure, at: Option<u32>| {
        fail.get_or_insert((f, at));
    };
    if trip.decoded.len() != sent.len() || trip.keyframes.len() != sent.len() {
        first(QualifyFailure::FrameCount, None);
    }
    let mut worst: Option<QualityWorst> = None;
    let mut low_psnr = None;
    let mut low_ssim = None;
    for (i, (got, want)) in trip.decoded.iter().zip(sent).enumerate() {
        let i = i as u32;
        let want = Nv12::of(want);
        if got.size != want.size
            || got.y.len() != want.y.len()
            || got.uv.len() != want.uv.len()
            || frame_id::read_id_y(&got.y, got.size.width, got.size.height) != Some(i)
        {
            first(QualifyFailure::FrameId, Some(i));
            continue;
        }
        let psnr = psnr_nv12(want.size, &want.y, &want.uv, &got.y, &got.uv).min(PSNR_CAP);
        let ssim = ssim_luma(&want.y, &got.y, want.size.width);
        let w = worst.get_or_insert(QualityWorst { psnr, ssim });
        w.psnr = w.psnr.min(psnr);
        w.ssim = w.ssim.min(ssim);
        if psnr < PSNR_FLOOR {
            low_psnr.get_or_insert(i);
        }
        if ssim < SSIM_FLOOR {
            low_ssim.get_or_insert(i);
        }
    }
    let missing_key = (0..trip.keyframes.len() as u32)
        .step_by(spec.key_every.max(1) as usize)
        .find(|&k| !trip.keyframes[k as usize]);
    if let Some(k) = missing_key {
        first(QualifyFailure::Keyframes, Some(k));
    }
    if trip.bytes > spec.cap() {
        first(QualifyFailure::Size, None);
    }
    if let Some(i) = low_psnr {
        first(QualifyFailure::Psnr, Some(i));
    }
    if let Some(i) = low_ssim {
        first(QualifyFailure::Ssim, Some(i));
    }
    let fps = if trip.encode_secs > 0.0 {
        (f64::from(sent.len() as u32) / trip.encode_secs).round() as u32
    } else {
        0
    };
    Verdict {
        pass: fail.is_none(),
        worst: worst.map(|w| QualityWorst {
            psnr: (w.psnr * 100.0).round() / 100.0,
            ssim: (w.ssim * 10_000.0).floor() / 10_000.0,
        }),
        fps,
        frames: trip.decoded.len() as u32,
        bytes: trip.bytes,
        failure: fail.map(|(f, _)| f),
        code: None,
        frame: fail.and_then(|(_, at)| at),
    }
}

/// One encoder's check: `coder`'s round trip of the check's frames, judged; a round trip a
/// cancel cut short is the job's `JOB_CANCELLED`, not a failed check.
pub(crate) fn check(
    row: &EncoderCaps,
    coder: &dyn Coder,
    spec: &Spec,
) -> Result<EncoderCheck, JobError> {
    let sent: Vec<RawFrame> = (0..spec.frames).map(|i| spec.frame(i)).collect();
    let trip = coder.round_trip(spec, &sent);
    if matches!(&trip, Err(TripError::Decode(c)) if c == "JOB_CANCELLED") {
        return Err(JobError::cancelled());
    }
    let v = judge(spec, &sent, trip);
    Ok(EncoderCheck {
        backend: row.backend.clone(),
        class: row.class,
        codec: row.codec,
        adapter: row.adapter,
        // What the check ran under: the row's, read for this check (`caps::kept_live`, #285).
        env_id: row.env_id.clone(),
        pass: v.pass,
        worst: v.worst,
        fps: v.fps,
        frames: v.frames,
        bytes: v.bytes,
        failure: v.failure,
        code: v.code,
        frame: v.frame,
    })
}

/// The encoder rows the check runs on: the probe's hardware video encoders (`gpu`, or `hw`),
/// those `params` names when it names any.
pub(crate) fn targets<'a>(
    encoders: &'a [EncoderCaps],
    params: &EncoderQualityParams,
) -> Vec<&'a EncoderCaps> {
    encoders
        .iter()
        .filter(|e| e.hw || e.class == fin_media::backend::VendorClass::Gpu)
        .filter(|e| {
            params.encoders.is_empty()
                || (params.encoders.iter()).any(|r| r.backend == e.backend && r.codec == e.codec)
        })
        .collect()
}

pub fn run(job: &StartJob, _ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    let params: EncoderQualityParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    serde_json::to_value(checks(warm, &params)?)
        .map_err(|e| job_error(CoreError::new("INTERNAL", e.to_string())))
}

/// The checks `params` asks for, on the capability probe's GPU: it is opened first (as
/// `media.capabilities` opens it, `caps::probe_gpu`), so on Windows `warm.probe` is that
/// adapter's and the encoder checked is the one an export on that GPU opens; a check row
/// carries its adapter, and `finisherd` keeps it only under the capability row of the same
/// adapter. No usable GPU still checks (an OS encoder needs none).
pub(crate) fn checks(
    warm: &mut Warm,
    params: &EncoderQualityParams,
) -> Result<EncoderQualityResult, JobError> {
    super::caps::probe_gpu(warm)?;
    // The environment each check runs under is read now, never the kept report's (#285).
    let report = super::caps::kept_live(
        &mut warm.report,
        &warm.probe,
        || fin_codecs::probe::probe(&warm.probe),
        fin_codecs::quality_env,
    );
    let mut checks = Vec::new();
    let cancel = warm.sources.cancel();
    for row in targets(&report.encoders, params) {
        if cancel.load(Ordering::Acquire) {
            return Err(JobError::cancelled());
        }
        let Some(encoder) = (warm.probe.encoders().iter())
            .find(|e| e.entry().name == row.backend)
            .cloned()
        else {
            continue;
        };
        let coder = Machine {
            encoder,
            codec: row.codec,
            decoders: &warm.backends,
            cancel: Arc::clone(&cancel),
        };
        checks.push(check(row, &coder, &Spec::T5)?);
    }
    Ok(EncoderQualityResult {
        check_version: QUALITY_CHECK_VERSION,
        checks,
    })
}

#[cfg(test)]
#[path = "encoder_quality_tests.rs"]
mod tests;
