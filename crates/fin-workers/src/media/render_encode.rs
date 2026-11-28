//! An export's video encode and its MP4 (6E plan Task 11; Decisions 3, 5, 6, 13, 18): the
//! encode thread's half of [`render_pipeline`](super::render_pipeline).
//!
//! - **The configuration** ([`export_config`]) is the template's: its codec and profile, VBR at
//!   `fit::bitrate` of the template's frame, a closed GOP of `round(seconds × rate)` frames,
//!   its preset (SVT-AV1 at [`EXPORT_PRESET`] when it names none), every core, BT.709 limited,
//!   **no B-frames** (Decision 3), and the policy purpose `Export` or `QaRender`.
//! - **The encoder** ([`open`]) comes from `fin_codecs::open_encoder`, which lists only the
//!   candidates `encoder_allowed` lets through for that purpose. Its `ENCODER_HUNG` deadline is
//!   at least `EXPORT_HANG_FLOOR` (Task 4).
//! - **Hardware encoders** (OD4, 6E Task 31): the backends are first narrowed by
//!   [`qualified_only_in`] to the software encoders (those the host's chooser took as software,
//!   `RenderParams::software`: the probe row's `hw`, as the preflight read it) and the hardware
//!   ones it listed as qualified (`RenderParams::qualified`), whose check this worker can vouch
//!   for: its own [`QUALITY_CHECK_VERSION`], the encoder's GPU (the plan's adapter must be the
//!   encoder's own: both absent, or the same ids) and its environment (the plan's `envId` must
//!   be `fin_codecs::quality_env` of the encoder's adapter, read now: a driver or OS update
//!   since the check, #285). A listed one whose check does not match is `PLAN_MISMATCH
//!   {reason: encoderQuality, stale}`; an unlisted one is never opened; a
//!   `software` template keeps none. Qualified hardware is tried first, so a hung one falls
//!   back to software (Decision 5).
//! - **Software held** (6E Batch J review): a backend the plan takes as software that prefers
//!   hardware (VideoToolbox, whose row said `hw: false`) is opened through its software-held
//!   variant (`EncoderBackend::software`: VideoToolbox with hardware disabled, the session
//!   confirmed software after its primer, on every open and restart), and left out when it has
//!   none. [`vouch`] then fails a session that runs on hardware on a backend the host did not
//!   qualify, or that does not say on an OS's or GPU vendor's backend (`ENCODE_FAILED
//!   {reason: unqualifiedHardware}`): after the open and before every encode pass (a
//!   restart's too), so such a fallback never encodes; the output is removed.
//! - **The mux** ([`encode`]): frame `i` is sent with pts `i`, a keyframe forced every GOP; each
//!   packet must come out in order with `pts = dts = i` (anything else is `ENCODE_FAILED`) and
//!   is written at `i × tick`; the audio packets (`out/audio.pkt`, Task 9) are interleaved by
//!   time ([`AudioMux`]) and the rest written after the last frame. The `moov` goes first, in a
//!   reserve sized from `N` and the audio packet count (`Mp4Writer` moves the media forward
//!   when it overflows).
//! - **A hang** (Decision 5): when the session moves to the next allowed candidate of the
//!   **same codec** (candidates are per codec), the render starts over from frame 0
//!   ([`Feed::restart`]) into a new `out/<name>.mp4` with a new `Mp4Writer` and a new
//!   [`AudioMux`] over the same spilled packets; the result's `fell_back` lists each move.
//!   A second hang, or none left, is `ENCODER_HUNG`.
//! - **Timings** ([`Feed::encoded`], Task 16): each frame's send and the receives after it, and
//!   the end of the stream, by the encoder's backend: `render.stats`' `encode` rows.

use std::fs::File;
use std::path::PathBuf;
use std::time::Instant;

use fin_codecs::{
    EncodedPacket, EncoderConfig, EncoderSession, FallbackReason, Fed, Gop, Output, ProbeResult,
    RateControl, RawFrame, open_encoder,
};
use fin_container::{CodecConfig, Mp4Options, Mp4Writer, TrackRef, VideoTrackConfig};
use fin_core::{CoreError, Rational};
use fin_media::backend::{BackendEntry, EncodePurpose};
use fin_media::export::choose::EXPORT_HELD_BACK;
use fin_media::export::fit;
use fin_media::export::template::FormatTemplate;
use fin_media::jobs::render::{FellBack, RenderPurpose};
use fin_media::jobs::{QUALITY_CHECK_VERSION, QualifiedEncoder};
use fin_media::{ColourTags, Rotation, Size};
use fin_media::{VideoCodec, backend::VendorClass};
use serde_json::json;

use super::encode_pipeline::{Track, moov_reserve};
use super::mux_audio::AudioMux;
use super::proxy_audio::AudioPackets;
use super::sources::micros_since;

/// SVT-AV1's preset for an export whose template names none (Owner question 7).
pub const EXPORT_PRESET: u8 = 8;

fn internal(message: impl Into<String>, details: serde_json::Value) -> CoreError {
    CoreError::new("INTERNAL", message).with_details(details)
}

fn encode_failed(message: impl Into<String>, entry: &BackendEntry) -> CoreError {
    CoreError::new("ENCODE_FAILED", message).with_details(json!({ "backend": entry.name }))
}

/// Frames between keyframes: `round(seconds_milli × rate / 1000)` (halves up), at least 1.
pub fn gop_frames(seconds_milli: u32, rate: Rational) -> Result<u32, CoreError> {
    let (num, den) = (rate.num(), rate.den());
    if num <= 0 || den <= 0 {
        return Err(internal(
            "an export needs a positive frame rate",
            json!({ "rate": rate }),
        ));
    }
    let (ms, num, den) = (u128::from(seconds_milli), num as u128, den as u128);
    let frames = (2 * ms * num + 1000 * den) / (2000 * den);
    u32::try_from(frames.max(1))
        .map_err(|_| internal("the GOP does not fit 32 bits", json!({ "rate": rate })))
}

/// The export's encoder configuration for `frame` (the template's frame) at `rate` (module
/// docs). The purpose is named literally (the encoder call-site gate).
pub fn export_config(
    t: &FormatTemplate,
    frame: Size,
    rate: Rational,
    purpose: RenderPurpose,
) -> Result<EncoderConfig, CoreError> {
    let purpose = match purpose {
        RenderPurpose::Export => EncodePurpose::Export,
        RenderPurpose::QaRender => EncodePurpose::QaRender,
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    Ok(EncoderConfig {
        codec: t.video.codec,
        profile: Some(t.video.profile),
        size: frame,
        rate,
        gop: Gop {
            key_every_frames: gop_frames(t.video.gop.seconds_milli, rate)?,
            closed: true,
            intra_only: false,
            b_frames: false,
        },
        rc: RateControl::Vbr {
            bps: fit::bitrate(t, frame, rate),
        },
        purpose,
        adapter: None,
        preset: Some(t.video.preset.unwrap_or(EXPORT_PRESET)),
        threads: u32::try_from(threads).unwrap_or(u32::MAX),
        colour: ColourTags::BT709,
    })
}

/// `caps` with the encoders an export of `codec` may open (module docs): every software one,
/// and each hardware one that `qualified` lists with this worker's check version, the
/// encoder's own GPU and its environment as read now (by `env`: `fin_codecs::quality_env`,
/// tests give their own); none when `software_only`. Hardware is the plan's: a `gpu`-class
/// encoder, or one the host's chooser did not take as software (`software`, from the same probe
/// row's `hw` the preflight read); without the plan's list, the backend's own `hw()`. One the plan
/// takes as software whose own `hw()` is true is replaced by its software-held variant
/// (`EncoderBackend::software`), and dropped without one.
/// `PLAN_MISMATCH {reason: encoderQuality, backend, stale}` for a listed one whose check does not
/// match (`stale`: `checkVersion`, `adapter` or `environment`, the first that differs). A
/// hardware encoder the export choice holds back (`choose::EXPORT_HELD_BACK`, the one switch:
/// 6E Task 33) is never kept and its row never checked, whatever the plan lists.
pub fn qualified_only_in(
    caps: &ProbeResult,
    codec: VideoCodec,
    qualified: &[QualifiedEncoder],
    software: Option<&[String]>,
    software_only: bool,
    env: &dyn Fn(Option<fin_codecs::AdapterBinding>) -> Option<String>,
) -> Result<ProbeResult, CoreError> {
    let hardware = |e: &dyn fin_codecs::EncoderBackend| {
        e.entry().class == VendorClass::Gpu
            || software.map_or(e.hw(), |s| !s.iter().any(|n| n == e.entry().name))
    };
    let held = |e: &dyn fin_codecs::EncoderBackend| EXPORT_HELD_BACK.contains(&e.entry().name);
    for e in (caps.encoders().iter()).filter(|e| hardware(e.as_ref()) && !held(e.as_ref())) {
        let name = e.entry().name;
        let Some(q) = qualified
            .iter()
            .find(|q| q.backend == name && q.codec == codec)
        else {
            continue;
        };
        let gpu = e.adapter().map(|a| (a.id.vendor_id, a.id.device_id));
        let checked = q.adapter.map(|a| (a.vendor_id, a.device_id));
        // The environment is read now (#285): an absent digest, the plan's or this machine's,
        // vouches for nothing.
        let stale = if q.check_version != QUALITY_CHECK_VERSION {
            Some("checkVersion")
        } else if checked != gpu {
            Some("adapter")
        } else if q.env_id.is_none() || q.env_id != env(e.adapter()) {
            Some("environment")
        } else {
            None
        };
        if let Some(stale) = stale {
            // The digests stay out of the error (it is journaled).
            return Err(CoreError::new(
                "PLAN_MISMATCH",
                format!(
                    "the export planned {name}'s quality check, which this worker cannot vouch for"
                ),
            )
            .with_details(json!({
                "reason": "encoderQuality",
                "backend": name,
                "checkVersion": q.check_version,
                "workerCheckVersion": QUALITY_CHECK_VERSION,
                "stale": stale,
            }))
            .with_fix("run `fin media caps --requalify`, then `fin render` again"));
        }
    }
    Ok(caps.mapping_encoders(|e| {
        if hardware(e.as_ref()) {
            let listed =
                (qualified.iter()).any(|q| q.backend == e.entry().name && q.codec == codec);
            return (!software_only && listed && !held(e.as_ref())).then(|| e.clone());
        }
        if e.hw() {
            e.software()
        } else {
            Some(e.clone())
        }
    }))
}

/// `ENCODE_FAILED {reason: unqualifiedHardware, backend}` for a session of `entry` that runs on
/// hardware when `qualified` does not list it for `codec`: a software-held backend the OS still
/// ran on hardware never makes an export (OD4). Hardware is the session's own report
/// (`reported`); one that says nothing is taken as hardware for an OS's or a GPU vendor's
/// backend, else as `hw` (the session's word, its backend's preference).
pub fn vouch(
    entry: &BackendEntry,
    (hw, reported): (bool, Option<bool>),
    qualified: &[QualifiedEncoder],
    codec: VideoCodec,
) -> Result<(), CoreError> {
    let platform = matches!(entry.class, VendorClass::Os | VendorClass::Gpu);
    let hardware = reported.unwrap_or(hw || platform);
    if !hardware || (qualified.iter()).any(|q| q.backend == entry.name && q.codec == codec) {
        return Ok(());
    }
    Err(CoreError::new(
        "ENCODE_FAILED",
        format!(
            "{} encoded on hardware this machine has not qualified for export",
            entry.name
        ),
    )
    .with_details(json!({ "backend": entry.name, "reason": "unqualifiedHardware" }))
    .with_fix("run `fin media caps --requalify`, or export with a `software` template"))
}

/// A session's hardware as [`vouch`] reads it: its word and its own report.
pub fn modes(s: &EncoderSession) -> (bool, Option<bool>) {
    (s.hw(), s.hw_reported())
}

/// The export's encoder session: `cfg` must be an export's (`Export` or `QaRender`, no
/// B-frames; `INTERNAL` otherwise), and `open_encoder` applies the policy to `caps`.
pub fn open(cfg: &EncoderConfig, caps: &ProbeResult) -> Result<EncoderSession, CoreError> {
    if !matches!(cfg.purpose, EncodePurpose::Export | EncodePurpose::QaRender) || cfg.gop.b_frames {
        return Err(internal(
            "the export pipeline encodes for Export or QaRender, without B-frames",
            json!({ "purpose": cfg.purpose, "bFrames": cfg.gop.b_frames }),
        ));
    }
    open_encoder(cfg, caps)
}

/// Where and how the export is muxed.
pub struct ExportMux<'a> {
    /// `out/<name>.mp4`, made new (an earlier one unlinked) at every start.
    pub path: PathBuf,
    /// CFR: an export's track has no source table (`table: None`).
    pub track: Track<'static>,
    /// Bytes reserved after `ftyp` for the `moov` ([`ExportMux::reserve_for`]).
    pub reserve: u64,
    pub audio: Option<&'a AudioPackets>,
    /// The plan's qualified hardware encoders ([`vouch`]: the session that made the file).
    pub qualified: &'a [QualifiedEncoder],
}

impl ExportMux<'_> {
    /// The `moov` reserve for `frames` video samples and the audio packets.
    pub fn reserve_for(frames: u64, audio: Option<&AudioPackets>) -> u64 {
        moov_reserve(frames.saturating_add(audio.map_or(0, |a| a.len() as u64)))
    }
}

/// The encode thread's input: the render thread's frames, in order.
pub trait Feed {
    /// Frame `i` of the current pass; `None` when the render side stopped (cancelled or
    /// failed: its own error is the job's).
    fn next(&mut self, i: u64) -> Option<RawFrame>;
    /// The encoder moved on after a hang: the frames queued are dropped and the render side
    /// starts over at frame 0.
    fn restart(&mut self);
    /// `done` frames of this pass are in the file.
    fn muxed(&mut self, done: u64);
    /// One encoder call took `micros` (a frame's send and receives, or the end of the stream).
    fn encoded(&mut self, _backend: &'static str, _micros: u64) {}
}

/// What the encode produced.
#[derive(Debug)]
pub struct ExportEncoded {
    /// The encoder that made the file.
    pub entry: &'static BackendEntry,
    /// It encoded on hardware (the session's own answer).
    pub hw: bool,
    /// Each move from one encoder to another (Decision 5; a candidate that failed to open is
    /// `ENCODE_FAILED`, one that hung `ENCODER_HUNG`).
    pub fell_back: Vec<FellBack>,
    pub frames: u64,
    /// Times the output was started (1 without a restart); the tests read it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub passes: u32,
}

/// The render side stopped: the encode's own result does not matter.
pub fn stopped() -> CoreError {
    internal(
        "the render side stopped",
        json!({ "reason": "renderStopped" }),
    )
}

/// Writes one video packet: it must be frame `next`, with `pts = dts` (no reordering).
fn write(
    w: &mut Mp4Writer<File>,
    track: TrackRef,
    t: &Track,
    p: &EncodedPacket,
    next: &mut u64,
    entry: &BackendEntry,
) -> Result<(), CoreError> {
    #[cfg(feature = "test-hooks")]
    if let Some(e) = super::test_faults::fail_write(super::test_faults::Output::Video) {
        return Err(CoreError::new("IO_ERROR", format!("media I/O failed: {e}")));
    }
    if p.pts < 0 || p.pts as u64 != *next || p.dts != p.pts {
        return Err(encode_failed(
            format!(
                "the encoder gave frame {} (dts {}) where frame {next} was due (reordered or \
                 dropped; exports encode without B-frames)",
                p.pts, p.dts
            ),
            entry,
        ));
    }
    let at = (*next as i64)
        .checked_mul(t.tick as i64)
        .ok_or_else(|| encode_failed("the track's time overflows", entry))?;
    w.write(track, &p.data, at, at, t.tick, p.keyframe)?;
    *next += 1;
    Ok(())
}

/// The level measure of an H.264 export's or QA render's stream (6E Task 33; review finding 2:
/// every encoder's, held to the level its own record signals, at the mux's decode times);
/// `None` for anything else, an error for a record it cannot hold to its level.
fn measure(
    entry: &BackendEntry,
    cfg: &EncoderConfig,
    config: &CodecConfig,
    timescale: u32,
) -> Result<Option<fin_codecs::fit::Measure>, CoreError> {
    let export = matches!(cfg.purpose, EncodePurpose::Export | EncodePurpose::QaRender);
    let (CodecConfig::Avc { avcc }, VideoCodec::H264, true) = (config, cfg.codec, export) else {
        return Ok(None);
    };
    let mbs = u64::from(cfg.size.width.div_ceil(16)) * u64::from(cfg.size.height.div_ceil(16));
    fin_codecs::fit::Measure::from_avcc(entry.name, avcc, mbs, u64::from(timescale)).map(Some)
}

/// What [`start`] made: the file, its video track, the audio track and the level measure.
type Started<'a> = (
    Mp4Writer<File>,
    TrackRef,
    Option<AudioMux<'a>>,
    Option<fin_codecs::fit::Measure>,
);

/// A new output: the file made new, the video track, the audio track from its first packet.
fn start<'a>(
    session: &mut EncoderSession,
    cfg: &EncoderConfig,
    mux: &ExportMux<'a>,
) -> Result<Started<'a>, CoreError> {
    let config = session.config()?;
    let measure = measure(session.entry(), cfg, &config, mux.track.timescale)?;
    let opts = Mp4Options {
        moov_reserve: mux.reserve,
        ..Mp4Options::default()
    };
    let mut w = Mp4Writer::new(fin_shm::create_output(&mux.path)?, opts)?;
    let track = w.add_video(VideoTrackConfig {
        config,
        coded: cfg.size,
        timescale: mux.track.timescale,
        rotation: Rotation::R0,
        pixel_aspect: Rational::from_int(1),
        colour: mux.track.colour,
        hdr: None,
    })?;
    let audio = match mux.audio {
        Some(a) => Some(AudioMux::new(a, &mut w)?),
        None => None,
    };
    Ok((w, track, audio, measure))
}

/// One packet out: written, the audio caught up to it, the count reported.
struct Out<'s, 'a> {
    w: Mp4Writer<File>,
    track: TrackRef,
    audio: Option<AudioMux<'a>>,
    t: &'s Track<'static>,
    next: u64,
    /// The stream's level measure (`measure`): each sample checked before it is written, so
    /// an export past its level stops at the access unit that breaks it.
    measure: Option<fin_codecs::fit::Measure>,
    /// `test-hooks`: the frame whose packet is not written (`test_faults`).
    #[cfg(feature = "test-hooks")]
    drop: Option<u64>,
}

impl Out<'_, '_> {
    fn packet(
        &mut self,
        p: &EncodedPacket,
        entry: &BackendEntry,
        feed: &mut dyn Feed,
    ) -> Result<(), CoreError> {
        #[cfg(feature = "test-hooks")]
        let dropped = self.drop == Some(self.next) && p.pts as u64 == self.next;
        #[cfg(not(feature = "test-hooks"))]
        let dropped = false;
        if dropped {
            self.next += 1;
        } else {
            if let Some(m) = self.measure.as_mut() {
                // The mux's decode time (`write`); no file claiming a level its stream breaks
                // (the caller removes it on an error).
                m.sample(
                    (self.next as i64).saturating_mul(self.t.tick as i64),
                    &p.data,
                )?;
            }
            write(&mut self.w, self.track, self.t, p, &mut self.next, entry)?;
        }
        if let Some(a) = self.audio.as_mut() {
            a.up_to(&mut self.w, self.t, Some(self.next))?;
        }
        feed.muxed(self.next);
        Ok(())
    }
}

/// What a pass ended with.
enum Pass {
    Done(Mp4Writer<File>),
    Restart,
}

fn pass(
    session: &mut EncoderSession,
    cfg: &EncoderConfig,
    mux: &ExportMux<'_>,
    frames: u64,
    feed: &mut dyn Feed,
) -> Result<Pass, CoreError> {
    // Every pass (a restart's too) is vouched for before a frame is sent: a fallback that runs
    // on hardware the host did not qualify never encodes.
    vouch(session.entry(), modes(session), mux.qualified, cfg.codec)?;
    let (w, track, audio, measure) = start(session, cfg, mux)?;
    let mut out = Out {
        w,
        track,
        audio,
        t: &mux.track,
        next: 0,
        measure,
        #[cfg(feature = "test-hooks")]
        drop: super::test_faults::drop_last_video().then(|| frames.saturating_sub(1)),
    };
    let every = u64::from(cfg.gop.interval());
    for i in 0..frames {
        let Some(frame) = feed.next(i) else {
            return Err(stopped());
        };
        let pts = i64::try_from(i).map_err(|_| encode_failed("pts overflow", session.entry()))?;
        let started = Instant::now();
        if session.send(frame, pts, i % every == 0)? == Fed::Restart {
            return Ok(Pass::Restart);
        }
        loop {
            match session.receive()? {
                Output::Packet(p) => out.packet(&p, session.entry(), feed)?,
                Output::Pending | Output::End => break,
                Output::Restart => return Ok(Pass::Restart),
            }
        }
        feed.encoded(session.entry().name, micros_since(started));
    }
    let started = Instant::now();
    if session.finish()? == Fed::Restart {
        return Ok(Pass::Restart);
    }
    loop {
        match session.receive()? {
            Output::Packet(p) => out.packet(&p, session.entry(), feed)?,
            Output::End => break,
            Output::Pending => {}
            Output::Restart => return Ok(Pass::Restart),
        }
    }
    feed.encoded(session.entry().name, micros_since(started));
    if out.next != frames {
        return Err(encode_failed(
            format!("{} packets for {frames} frames", out.next),
            session.entry(),
        ));
    }
    if let Some(a) = out.audio.as_mut() {
        a.up_to(&mut out.w, out.t, None)?;
    }
    Ok(Pass::Done(out.w))
}

/// The passes it took to write `mux.path` whole.
fn write_file(
    session: &mut EncoderSession,
    cfg: &EncoderConfig,
    mux: &ExportMux<'_>,
    frames: u64,
    feed: &mut dyn Feed,
) -> Result<u32, CoreError> {
    let mut passes = 1u32;
    let w = loop {
        match pass(session, cfg, mux, frames, feed)? {
            Pass::Done(w) => break w,
            Pass::Restart => {
                passes += 1;
                feed.restart();
            }
        }
    };
    let file = w.finish()?;
    fin_shm::sync_file(&file).map_err(|e| {
        CoreError::new("IO_ERROR", format!("the export could not be synced: {e}"))
            .with_details(json!({ "reason": "sync" }))
    })?;
    Ok(passes)
}

/// Encodes `frames` frames from `feed` with `session` (opened by [`open`] for `cfg`) into
/// `mux.path`, the audio interleaved (module docs). On any failure (the render side's stop
/// included) the partial file is removed.
pub fn encode(
    session: &mut EncoderSession,
    cfg: &EncoderConfig,
    mux: &ExportMux<'_>,
    frames: u64,
    feed: &mut dyn Feed,
) -> Result<ExportEncoded, CoreError> {
    let passes = match write_file(session, cfg, mux, frames, feed) {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_file(&mux.path);
            return Err(e);
        }
    };
    let fell_back = session
        .fell_back()
        .iter()
        .map(|n| FellBack {
            from: n.from.to_string(),
            to: n.to.to_string(),
            code: match n.reason {
                FallbackReason::OpenFailed => "ENCODE_FAILED",
                FallbackReason::Hung => "ENCODER_HUNG",
            }
            .to_string(),
        })
        .collect();
    Ok(ExportEncoded {
        entry: session.entry(),
        hw: session.hw(),
        fell_back,
        frames,
        passes,
    })
}

#[cfg(test)]
#[path = "render_encode_test.rs"]
mod tests;
