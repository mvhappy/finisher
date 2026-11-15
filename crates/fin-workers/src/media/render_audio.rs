//! An export's audio (plan 6E Task 9, Decision 12; sub-project 6 spec §8.6, §9.1 item 3): mixed
//! before the video, twice, and encoded once.
//!
//! 1. **Pass 1** (`mixMeasure`) mixes the range in one-second blocks into a BS.1770 meter. Every
//!    block's first sample is `sample_at` of its own rational time (`from + k s`, [`block`]),
//!    never a sum of block lengths, so the audio starts at `sample_at(from)` (at most ½ sample
//!    off the exact time) and nothing accumulates.
//! 2. **The decision** from pass 1 and the template's `loudness`: a target (`integrated`) is
//!    `fin_audio::loudness::normalise` under the ceiling (`truePeak`, 0 dBTP when the template
//!    gives none, so a gain never clips); a ceiling alone (the masters) applies no gain and runs
//!    the limiter only when the measured true peak is above it; `loudness: null` measures and
//!    reports only.
//! 3. **Pass 2** (`mixEncode`) mixes again (A0: the same samples; their digest must equal pass
//!    1's, else `INTERNAL {reason: mixDiffers}`), applies the static gain and the true-peak
//!    `Limiter`, meters the result, digests it (`mixDigest`: BLAKE3 over the interleaved
//!    little-endian `f32` handed to the encoder) and encodes it through `open_audio_encoder`
//!    under the render's purpose into packets spilled to `out/audio.pkt` (6C's spill format:
//!    only the packets' sizes are held). **`verify` on pass 2's measurement is the binding
//!    check** (6C Decision 18): a miss is the warning `LOUDNESS_TARGET_UNREACHABLE`, never a
//!    failure, and silence with a target is reported with it and no gain.
//!
//! Nothing but one block is held in memory. Cancel is checked before every block and progress
//! (`{phase, done, total}` in samples) is sent at each phase's start and then at most every
//! 250 ms. Sources come from [`MixSources`]: for an export, `mix_sources::Mode::Render`
//! (originals only, no cache entry, an asset that cannot be read fails the export). A timeline
//! with no audio item gives a silent track of the range's length. A failure removes the
//! scratch file.
// `media.render`'s kind (Task 13) is the caller; until then the tests are.
#![cfg_attr(not(test), allow(dead_code))]

use std::time::{Duration, Instant};

use fin_audio::loudness::{Limiter, Measured, Meter, normalise, verify};
use fin_audio::{GainDecision, Mixer, Stereo};
use fin_codecs::audio::{AudioEncoder, AudioEncoderConfig, open_audio_encoder};
use fin_container::AudioTrackConfig;
use fin_core::eval::AudioPlan;
use fin_core::{CoreError, Rational};
use fin_media::backend::EncodePurpose;
use fin_media::export::template::{FormatTemplate, LoudnessTarget};
use fin_media::jobs::render::{
    LoudnessMeasured, RENDER_AUDIO_RATE, RenderPurpose, RenderRange, ReportAudio, ReportLoudness,
    audio_sample_at,
};
use fin_shm::JobDir;
use serde_json::json;

use super::mix_sources::MixSources;
use super::proxy_audio::{AudioPackets, Spill};

/// The packets' scratch file in the job's `out/` (6C's spill format).
pub const SCRATCH: &str = "audio.pkt";

/// The mix's rate and channels (every template's `audio`: `template::parse` refuses others).
const RATE: u32 = RENDER_AUDIO_RATE as u32;
const CHANNELS: u16 = 2;

/// Progress is sent at most this often within a phase (Decision 12).
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// What to mix and encode.
pub struct ExportAudio<'a> {
    /// `eval_audio` over the range: `plan.from`/`plan.to` are the range's.
    pub plan: &'a AudioPlan,
    pub range: &'a RenderRange,
    pub template: &'a FormatTemplate,
    pub purpose: RenderPurpose,
}

/// The audio phases of a render's progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioPhase {
    MixMeasure,
    MixEncode,
}

impl AudioPhase {
    pub fn name(self) -> &'static str {
        match self {
            AudioPhase::MixMeasure => "mixMeasure",
            AudioPhase::MixEncode => "mixEncode",
        }
    }
}

/// Cancel, progress and the clock the progress is throttled by.
pub trait AudioCtl {
    fn cancelled(&mut self) -> bool;
    /// `done` of `total` samples of `phase`.
    fn progress(&mut self, phase: AudioPhase, done: u64, total: u64);
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// The encoded track and what the report says of it.
#[derive(Debug)]
pub struct AudioOut {
    pub packets: AudioPackets,
    pub report: ReportAudio,
    /// BLAKE3 over the post-limiter samples handed to the encoder (`digests.mix`).
    pub mix_digest: String,
    /// BLAKE3 over the mix before the gain, equal in both passes (A0).
    pub source_digest: String,
    pub warnings: Vec<CoreError>,
}

fn internal(message: impl Into<String>, details: serde_json::Value) -> CoreError {
    CoreError::new("INTERNAL", message).with_details(details)
}

fn time_overflow() -> CoreError {
    CoreError::new("TIME_OVERFLOW", "a time does not fit a 64-bit sample index")
        .with_fix("use a smaller time")
}

/// The range's mixing blocks: `(first sample, length)` of block `k`, which starts at
/// `sample_at(from + k s)` and ends at `sample_at(min(from + (k + 1) s, to))`; `None` past the
/// end.
pub fn block(range: &RenderRange, k: u64) -> Result<Option<(i64, usize)>, CoreError> {
    let k = i64::try_from(k).map_err(|_| time_overflow())?;
    let t = range.from.checked_add(Rational::from_int(k))?;
    let end = audio_sample_at(range.to)?;
    let at = audio_sample_at(t)?;
    if t >= range.to || at >= end {
        return Ok(None);
    }
    let next = t.checked_add(Rational::from_int(1))?.min(range.to);
    let len = usize::try_from(audio_sample_at(next)? - at).map_err(|_| time_overflow())?;
    Ok(Some((at, len)))
}

fn measured(m: &Measured) -> LoudnessMeasured {
    LoudnessMeasured {
        integrated: m.integrated,
        range: m.range,
        true_peak: m.true_peak,
        sample_peak: m.sample_peak,
    }
}

/// The second pass's gain and limiter from pass 1 (module docs, step 2): the decision and the
/// ceiling the limiter holds.
fn decide(target: Option<&LoudnessTarget>, m: &Measured) -> (GainDecision, f64) {
    let none = GainDecision {
        gain_db: 0.0,
        limit: false,
        warning: None,
    };
    match target {
        Some(LoudnessTarget {
            integrated: Some(i),
            true_peak,
        }) => {
            let ceiling = true_peak.unwrap_or(0.0);
            (normalise(m, *i, ceiling), ceiling)
        }
        Some(LoudnessTarget {
            integrated: None,
            true_peak: Some(c),
        }) => (
            GainDecision {
                limit: m.true_peak.is_some_and(|tp| tp > *c),
                ..none
            },
            *c,
        ),
        _ => (none, 0.0),
    }
}

/// Interleaved little-endian `f32` of `b` into `h`, through `bytes` (a reused buffer).
fn digest_into(h: &mut blake3::Hasher, b: &Stereo, bytes: &mut Vec<u8>) {
    bytes.clear();
    for (l, r) in b.l.iter().zip(&b.r) {
        bytes.extend_from_slice(&l.to_le_bytes());
        bytes.extend_from_slice(&r.to_le_bytes());
    }
    h.update(bytes);
}

/// One mix of the range, block by block (module docs): `each` gets every block; answers the
/// digest of the mix.
fn pass(
    a: &ExportAudio<'_>,
    sources: &mut dyn MixSources,
    ctl: &mut dyn AudioCtl,
    phase: AudioPhase,
    each: &mut dyn FnMut(&Stereo) -> Result<(), CoreError>,
) -> Result<String, CoreError> {
    let (plan, srcs) = sources.open(a.plan)?;
    let mut mixer = Mixer::new(&plan, srcs)?;
    let total = a.range.samples;
    let mut h = blake3::Hasher::new();
    let (mut buf, mut bytes) = (Stereo::default(), Vec::new());
    let mut done = 0u64;
    ctl.progress(phase, 0, total);
    let mut last = ctl.now();
    let mut k = 0u64;
    while let Some((at, n)) = block(a.range, k)? {
        if ctl.cancelled() {
            return Err(CoreError::new("JOB_CANCELLED", "the export was cancelled"));
        }
        if mixer.position() != at {
            return Err(internal(
                "the mix is not at its block's first sample",
                json!({ "at": mixer.position(), "block": at }),
            ));
        }
        buf.l.clear();
        buf.l.resize(n, 0.0);
        mixer.render(&mut buf)?;
        digest_into(&mut h, &buf, &mut bytes);
        each(&buf)?;
        done += n as u64;
        k += 1;
        let now = ctl.now();
        if now.saturating_duration_since(last) >= PROGRESS_EVERY {
            ctl.progress(phase, done, total);
            last = now;
        }
    }
    if done != total {
        return Err(internal(
            "the blocks do not cover the range",
            json!({ "done": done, "total": total }),
        ));
    }
    Ok(h.finalize().to_hex().to_string())
}

/// Pass 2's output: metered, digested, encoded and spilled.
struct Sink<'a, 'b> {
    enc: &'a mut dyn AudioEncoder,
    spill: &'a mut Spill<'b>,
    meter: Meter,
    digest: blake3::Hasher,
    bytes: Vec<u8>,
    pcm: Vec<f32>,
    sent: u64,
}

impl Sink<'_, '_> {
    fn push(&mut self, b: &Stereo) -> Result<(), CoreError> {
        if b.l.is_empty() {
            return Ok(());
        }
        self.meter.push(b);
        digest_into(&mut self.digest, b, &mut self.bytes);
        self.pcm.clear();
        self.pcm
            .extend(b.l.iter().zip(&b.r).flat_map(|(l, r)| [*l, *r]));
        let pts = i64::try_from(self.sent).map_err(|_| time_overflow())?;
        self.enc.send(&self.pcm, pts)?;
        self.sent += b.l.len() as u64;
        self.spill.take(self.enc)
    }
}

fn encode_failed(message: String, backend: &str) -> CoreError {
    CoreError::new("ENCODE_FAILED", message).with_details(json!({ "backend": backend }))
}

/// Mixes `a` twice, decides and applies the loudness, encodes the second pass into
/// `out/audio.pkt` of `job` (module docs).
pub fn export_audio(
    a: &ExportAudio<'_>,
    sources: &mut dyn MixSources,
    job: &JobDir,
    ctl: &mut dyn AudioCtl,
) -> Result<AudioOut, CoreError> {
    if a.plan.from != a.range.from || a.plan.to != a.range.to {
        return Err(internal(
            "the audio plan is not the range's",
            json!({ "plan": [a.plan.from, a.plan.to], "range": [a.range.from, a.range.to] }),
        ));
    }
    let spec = &a.template.audio;
    if (spec.channels, spec.rate) != (CHANNELS, RATE) {
        return Err(internal(
            "an export's audio is stereo at 48 kHz",
            json!({ "channels": spec.channels, "rate": spec.rate }),
        ));
    }
    // Pass 1: measure.
    let mut before = Meter::new(CHANNELS);
    let source = pass(a, sources, ctl, AudioPhase::MixMeasure, &mut |b| {
        before.push(b);
        Ok(())
    })?;
    let before = before.measured();
    let (decision, ceiling) = decide(a.template.loudness.as_ref(), &before);
    // Named literally (the encoder call-site gate): an export opens for Export or QaRender only.
    let purpose = match a.purpose {
        RenderPurpose::Export => EncodePurpose::Export,
        RenderPurpose::QaRender => EncodePurpose::QaRender,
    };
    let cfg = AudioEncoderConfig {
        codec: spec.codec,
        rate: RATE,
        channels: CHANNELS,
        bitrate: spec.bitrate,
    };
    let mut enc = open_audio_encoder(&cfg, purpose)?;
    let path = job.output().join(SCRATCH);
    let mut spill = Spill::create(job, &path)?;
    let encoded = second_pass(a, sources, ctl, &decision, ceiling, &mut *enc, &mut spill);
    let (sink_meter, mix, sent, source2) = match encoded {
        Ok(v) => v,
        Err(e) => {
            drop(spill);
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
    };
    let finished = finish(a, &mut *enc, spill, (sent, &source, &source2));
    let packets = match finished {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
    };
    let after = sink_meter.measured();
    let warnings = match a.template.loudness.and_then(|t| t.integrated) {
        Some(target) => verify(&after, target).into_iter().collect(),
        None => Vec::new(),
    };
    let report = ReportAudio {
        codec: spec.codec,
        encoder: enc.backend().0.to_string(),
        rate: RATE,
        channels: CHANNELS,
        bitrate: spec.bitrate,
        priming: packets.track.priming,
        loudness: ReportLoudness {
            target: a.template.loudness,
            before: measured(&before),
            after: measured(&after),
            gain_db: decision.gain_db,
            limited: decision.limit,
        },
    };
    Ok(AudioOut {
        packets,
        report,
        mix_digest: mix,
        source_digest: source,
        warnings,
    })
}

/// Pass 2 (module docs, step 3): the meter after the gain and the limiter, the mix digest, the
/// samples sent and the digest of the mix before the gain.
fn second_pass(
    a: &ExportAudio<'_>,
    sources: &mut dyn MixSources,
    ctl: &mut dyn AudioCtl,
    decision: &GainDecision,
    ceiling: f64,
    enc: &mut dyn AudioEncoder,
    spill: &mut Spill<'_>,
) -> Result<(Meter, String, u64, String), CoreError> {
    let gain = decision.linear();
    let mut limiter = decision.limit.then(|| Limiter::new(ceiling));
    let mut sink = Sink {
        enc,
        spill,
        meter: Meter::new(CHANNELS),
        digest: blake3::Hasher::new(),
        bytes: Vec::new(),
        pcm: Vec::new(),
        sent: 0,
    };
    let mut out = Stereo::default();
    let source = pass(a, sources, ctl, AudioPhase::MixEncode, &mut |b| {
        out.clone_from(b);
        if gain != 1.0 {
            for v in out.l.iter_mut().chain(out.r.iter_mut()) {
                *v *= gain;
            }
        }
        if let Some(l) = limiter.as_mut() {
            l.process(&mut out);
        }
        sink.push(&out)
    })?;
    if let Some(l) = limiter.as_mut() {
        let mut tail = Stereo::default();
        l.finish(&mut tail);
        sink.push(&tail)?;
    }
    let mix = sink.digest.finalize().to_hex().to_string();
    Ok((sink.meter, mix, sink.sent, source))
}

/// Ends the encode and checks it: both passes mixed the same samples, the encoder took exactly
/// the range's samples, and its packets are its priming, those samples and its padding
/// (6C Decision 22).
fn finish(
    a: &ExportAudio<'_>,
    enc: &mut dyn AudioEncoder,
    mut spill: Spill<'_>,
    (sent, first, second): (u64, &str, &str),
) -> Result<AudioPackets, CoreError> {
    if first != second {
        return Err(internal(
            "the second mix of the range differs from the first",
            json!({ "reason": "mixDiffers", "first": first, "second": second }),
        ));
    }
    let backend = enc.backend().0;
    let len = enc.finish()?;
    spill.take(enc)?;
    let frame = enc.frame_size();
    let packets = spill.packets() as u64;
    if sent != a.range.samples
        || len.valid != sent
        || packets * frame as u64 != len.priming as u64 + len.valid + len.padding as u64
        || len.priming != enc.priming()
    {
        return Err(encode_failed(
            format!(
                "the encoder's length ({} priming, {} valid, {} padding) is not the {sent} \
                 samples sent in {packets} packets for a range of {}",
                len.priming, len.valid, len.padding, a.range.samples
            ),
            backend,
        ));
    }
    // Read after the stream: `dOps` carries the encoder's pre-skip.
    let track = AudioTrackConfig {
        config: enc.config(),
        sample_rate: RATE,
        channels: CHANNELS,
        priming: len.priming,
        presented: Some(len.valid),
    };
    AudioPackets::spilled(
        track,
        frame,
        (a.template.audio.codec, a.template.audio.bitrate),
        spill,
    )
}

#[cfg(test)]
#[path = "render_audio_test.rs"]
mod tests;
