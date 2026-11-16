//! `media.render` v1 (sub-project 6E plan Decisions 1, 2, 6, 9, 20): [`RenderParams`] (the rev
//! preflight checked, the range, the resolved template, the purpose), [`RenderResult`] and the
//! export report (spec §9.3), and [`RenderRange`], the frame and sample arithmetic of a range.
//!
//! - **One kind for exports and QA renders** (Decision 1): [`RenderPurpose`] maps to
//!   `EncodePurpose::Export` / `QaRender`; nothing else here depends on it.
//! - **The template is copied in** (Decision 2): the params carry the parsed [`FormatTemplate`]
//!   (and, for a content pack's, the pack it came from), so a job replays from `in/params.json`
//!   without the template table or the pack.
//! - **The range** (Decision 6): output frame `n` is at `from + n / rate` for
//!   `n < N = ⌈(to − from) × rate⌉`; the audio covers samples `sample_at(from) … sample_at(to)`,
//!   each boundary from its own rational time, so the start is off by at most ½ sample and
//!   nothing accumulates.

use fin_core::{CoreError, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{PlanSample, Profile, invalid};
use crate::backend::{EncodePurpose, VendorClass};
use crate::export::fit::H264Level;
use crate::export::template::{self, FormatTemplate, LoudnessTarget};
use crate::{AudioCodec, Size, VideoCodec};

/// The audio is mixed and encoded at this rate (spec §8; every template's `audio.rate`).
pub const RENDER_AUDIO_RATE: i64 = 48_000;

/// Why a render runs (Decision 1): the policy purpose, the default destination
/// (`workspace/shared/exports/` or `workspace/shared/qa/`) and the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RenderPurpose {
    Export,
    /// A QA render follows export, so the QA gate checks the encoder that ships (spec §6.2).
    QaRender,
}

impl RenderPurpose {
    /// The purpose the encoder policy is asked about (`encoder_allowed`, `open_encoder`).
    pub fn encode_purpose(self) -> EncodePurpose {
        match self {
            RenderPurpose::Export => EncodePurpose::Export,
            RenderPurpose::QaRender => EncodePurpose::QaRender,
        }
    }
}

/// The content pack a template came from (Decision 2 as amended 2026-11-15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplatePack {
    /// `@<pub>/<pack>`.
    pub id: String,
    /// The installed pack's version.
    pub version: String,
}

/// Windows device names a plugin id segment may not be (`fin_plugin_api`'s
/// `RESERVED_DEVICE_NAMES`; this crate does not depend on the plugin API).
const DEVICE_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// One segment of a plugin id, as `fin_plugin_api::PluginId::parse` checks it: 2 to
/// `max_rest + 1` of `[a-z0-9-]`, starting with a letter or digit, no `--`, no trailing `-`,
/// not a device name.
fn segment_ok(s: &str, max_rest: usize) -> bool {
    let b = s.as_bytes();
    let ok_char = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    b.len() >= 2
        && b.len() <= max_rest + 1
        && ok_char(b[0])
        && b.iter().all(|&c| ok_char(c) || c == b'-')
        && !s.contains("--")
        && !s.ends_with('-')
        && !DEVICE_NAMES.iter().any(|d| d.eq_ignore_ascii_case(s))
}

impl TemplatePack {
    /// `@<pub>/<pack>` by the plugin id grammar (`PluginId::parse`, publisher ≤ 39, name ≤ 64)
    /// and a version of 1–64 of `[0-9A-Za-z.+-]`.
    fn id_ok(&self) -> bool {
        self.id
            .strip_prefix('@')
            .and_then(|rest| rest.split_once('/'))
            .is_some_and(|(publisher, pack)| segment_ok(publisher, 38) && segment_ok(pack, 63))
            && (1..=64).contains(&self.version.len())
            && self
                .version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
    }
}

/// The template a render used, as the report names it: a first-party name bare, a pack's
/// `@<pub>/<pack>:<name>` with the pack beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplateRef {
    pub name: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<TemplatePack>,
}

/// `media.render` v1: render `[from, to)` of `timeline` at `rev` with `template`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenderParams {
    pub project_id: String,
    /// The branch of the snapshot (an id, a name or `<name>#<id>`).
    pub branch: String,
    /// The rev preflight checked; the kind's `prepare` snapshots the branch at it (Decision 9).
    pub rev: u64,
    /// BLAKE3 (lowercase hex) of the preflight facts' canonical JSON; `prepare` recomputes the
    /// facts at `rev` and refuses when they moved.
    pub facts_digest: String,
    pub timeline: String,
    pub from: Rational,
    pub to: Rational,
    /// The resolved template, copied in.
    pub template: FormatTemplate,
    /// The content pack `template` came from; absent for a first-party template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<TemplatePack>,
    pub purpose: RenderPurpose,
    /// The file the worker writes in `out/` (`export.mp4`).
    pub out_name: String,
    /// The plan samples of Decision 8. A submitter leaves them out: the kind's `prepare`
    /// computes them from the snapshot it writes and hands them to the worker as
    /// `start.job.extra.planSamples` (and in `in/params.json` for `--replay`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan_samples: Vec<PlanSample>,
    /// The audio plan's hash over the range (`audio_plan_hash`), filled as `plan_samples` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_plan: Option<String>,
}

fn hex_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `<stem>.mp4` with a stem of 1–64 of `[A-Za-z0-9_-]` (the allow-list of `LookParams`), so no
/// separator, wildcard, space or device-name trick reaches the worker's `out/`.
fn out_name_ok(name: &str) -> bool {
    name.strip_suffix(".mp4").is_some_and(|stem| {
        (1..=64).contains(&stem.len())
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            && !DEVICE_NAMES.iter().any(|d| d.eq_ignore_ascii_case(stem))
    })
}

impl RenderParams {
    /// The checks serde cannot make: the range starts at 0 or later and ends after it starts
    /// (its end past the timeline's is [`RenderRange::of`]'s check, with the snapshot), a
    /// digest, an `out/` file name, a pack id, and the template through `template::parse`'s
    /// own validation. `JOB_PARAMS_INVALID {field}`.
    pub fn check(&self) -> Result<(), CoreError> {
        if self.from.is_negative() {
            return Err(invalid(
                "from",
                format!("the range starts at 0 or later, not {}", self.from),
            ));
        }
        if self.to <= self.from {
            return Err(invalid(
                "to",
                format!(
                    "the range ends after it starts ({} to {})",
                    self.from, self.to
                ),
            ));
        }
        if !hex_digest(&self.facts_digest) {
            return Err(invalid(
                "factsDigest",
                "a BLAKE3 digest, 64 lowercase hex digits".into(),
            ));
        }
        if !out_name_ok(&self.out_name) {
            return Err(invalid(
                "outName",
                format!("{:?} is not a file name ending in .mp4", self.out_name),
            ));
        }
        if let Some(pack) = &self.pack
            && !pack.id_ok()
        {
            return Err(invalid(
                "pack",
                format!(
                    "{:?} is not a pack id @<pub>/<pack> with a version",
                    pack.id
                ),
            ));
        }
        let json = serde_json::to_string(&self.template).expect("a template serialises");
        template::parse(&json).map_err(|e| invalid("template", e.message))?;
        Ok(())
    }

    /// The template as the report names it (Decision 2).
    pub fn template_ref(&self) -> TemplateRef {
        let name = match &self.pack {
            Some(pack) => format!("{}:{}", pack.id, self.template.name),
            None => self.template.name.clone(),
        };
        TemplateRef {
            name,
            version: self.template.version,
            pack: self.pack.clone(),
        }
    }
}

/// `round_half_up(t × 48000)`, exact (never through a float): `floor((2·n·48000 + d) / 2d)` for
/// `t = n/d`. The one definition of the rule: `fin_audio::time::sample_at` calls it (`fin-audio`
/// depends on this crate). `TIME_OVERFLOW` when the index does not fit an `i64`.
pub fn audio_sample_at(t: Rational) -> Result<i64, CoreError> {
    let n = i128::from(t.num()) * i128::from(RENDER_AUDIO_RATE);
    let d = i128::from(t.den());
    let rounded = (2 * n + d).div_euclid(2 * d);
    i64::try_from(rounded).map_err(|_| time_overflow())
}

fn time_overflow() -> CoreError {
    CoreError::new("TIME_OVERFLOW", "a time does not fit a 64-bit sample index")
        .with_fix("use a smaller time")
}

/// The frames and samples of `[from, to)` at `rate` (Decision 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderRange {
    pub from: Rational,
    pub to: Rational,
    pub rate: Rational,
    /// `N = ⌈(to − from) × rate⌉`.
    pub frames: u64,
    /// `sample_at(from)`.
    pub first_sample: i64,
    /// `sample_at(to) − sample_at(from)`: what the audio edit list presents after priming.
    pub samples: u64,
}

fn range_refused(reason: &str, message: String, details: serde_json::Value) -> CoreError {
    let mut details = details;
    details["reason"] = json!(reason);
    CoreError::new("INVALID_RANGE", message)
        .with_details(details)
        .with_fix("give a range inside the timeline, ending after it starts, from 0 or later")
}

impl RenderRange {
    /// The range `[from, to)` of a timeline lasting `end`, at `rate`. `INVALID_RANGE
    /// {reason: empty | negative | pastEnd, from, to, end}` when it ends at or before its start,
    /// starts before 0, or ends after the timeline (`references` does not refuse one, Task 5
    /// as built); `INVALID_RANGE` for a rate that is not positive; `TIME_OVERFLOW`.
    pub fn of(
        from: Rational,
        to: Rational,
        rate: Rational,
        end: Rational,
    ) -> Result<RenderRange, CoreError> {
        let details = json!({ "from": from, "to": to, "end": end });
        if to <= from {
            return Err(range_refused(
                "empty",
                format!("the range {from} to {to} is empty"),
                details,
            ));
        }
        if from.is_negative() {
            return Err(range_refused(
                "negative",
                format!("the range {from} to {to} starts before 0"),
                details,
            ));
        }
        if to > end {
            return Err(range_refused(
                "pastEnd",
                format!("the range {from} to {to} ends after the timeline's end at {end}"),
                details,
            ));
        }
        fin_core::frame_duration(rate)?;
        let span = to.checked_sub(from)?.checked_mul(rate)?;
        let (n, d) = (i128::from(span.num()), i128::from(span.den()));
        let frames = u64::try_from((n + d - 1).div_euclid(d)).map_err(|_| time_overflow())?;
        let first_sample = audio_sample_at(from)?;
        let samples = u64::try_from(i128::from(audio_sample_at(to)?) - i128::from(first_sample))
            .map_err(|_| time_overflow())?;
        Ok(RenderRange {
            from,
            to,
            rate,
            frames,
            first_sample,
            samples,
        })
    }

    /// Output frame `n`'s time on the timeline: `from + n / rate`.
    pub fn frame_time(&self, n: u64) -> Result<Rational, CoreError> {
        let n = i64::try_from(n).map_err(|_| time_overflow())?;
        self.from
            .checked_add(Rational::from_int(n).checked_div(self.rate)?)
    }

    /// The video's duration in the MP4: `N / rate`.
    pub fn duration(&self) -> Result<Rational, CoreError> {
        let n = i64::try_from(self.frames).map_err(|_| time_overflow())?;
        Rational::from_int(n).checked_div(self.rate)
    }

    /// The range's samples before output frame `n` starts: `sample_at(from + n / rate) −
    /// sample_at(from)`, from the rational time (never by adding chunk lengths). Past the
    /// range's end the caller clamps to [`samples`](Self::samples).
    pub fn samples_before(&self, n: u64) -> Result<u64, CoreError> {
        let at = audio_sample_at(self.frame_time(n)?)?;
        u64::try_from(i128::from(at) - i128::from(self.first_sample)).map_err(|_| time_overflow())
    }

    /// `|sample_at(from) − from × 48000|`, exact: at most ½.
    pub fn start_offset(&self) -> Result<Rational, CoreError> {
        let exact = self
            .from
            .checked_mul(Rational::from_int(RENDER_AUDIO_RATE))?;
        let off = Rational::from_int(self.first_sample).checked_sub(exact)?;
        if off.is_negative() {
            off.checked_neg()
        } else {
            Ok(off)
        }
    }

    /// The output frames that carry a plan sample (Decision 8), ascending and distinct: frame
    /// `0`, then `⌊10k × rate⌋` for `k = 1, 2, …` while it is below `N − 1` (every 10 s of
    /// output, exact), then `N − 1`. The one definition: the host's `prepare` (Task 7b) samples
    /// these frames and the worker requires exactly them.
    pub fn sample_frames(&self) -> Vec<u64> {
        let last = self.frames.saturating_sub(1);
        let mut out = vec![0];
        // `rate` is positive (checked by `of`); 10k × num / den in i128 never overflows for
        // any `u64` frame count reachable here.
        let (num, den) = (i128::from(self.rate.num()), i128::from(self.rate.den()));
        for k in 1i128.. {
            let n = (10 * k * num).div_euclid(den);
            match u64::try_from(n) {
                Ok(n) if n < last => {
                    // Below 0.1 fps two k may share a frame.
                    if n > *out.last().expect("frame 0") {
                        out.push(n);
                    }
                }
                _ => break,
            }
        }
        if last > 0 {
            out.push(last);
        }
        out
    }

    /// The report's `avOffsetSamples`: [`start_offset`](Self::start_offset) as a number,
    /// computed in `i128` (`|first·d − n·48000| / d`), so it never overflows.
    pub fn av_offset_samples(&self) -> f64 {
        let d = i128::from(self.from.den());
        let off = (i128::from(self.first_sample) * d
            - i128::from(self.from.num()) * i128::from(RENDER_AUDIO_RATE))
        .abs();
        off as f64 / d as f64
    }
}

/// Where the export was written (Decision 17): inside the project by its project-relative
/// path, outside it by the file name only (never a path).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportFile {
    pub external: bool,
    /// The file name, when `external`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The project-relative path, when not `external`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl ExportFile {
    /// A destination outside the project folder.
    pub fn external(name: impl Into<String>) -> ExportFile {
        ExportFile {
            external: true,
            name: Some(name.into()),
            path: None,
        }
    }

    /// A destination inside the project folder, by its project-relative path.
    pub fn inside(path: impl Into<String>) -> ExportFile {
        ExportFile {
            external: false,
            name: None,
            path: Some(path.into()),
        }
    }
}

/// The range rendered, `[from, to)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportRange {
    pub from: Rational,
    pub to: Rational,
}

/// The video track and the encoder that made it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportVideo {
    pub codec: VideoCodec,
    pub profile: Profile,
    /// H.264 only: `level_idc` (10 × the level: 42 is 4.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<u8>")]
    pub level: Option<H264Level>,
    /// The `fin_media::backend` name of the encoder that wrote the file.
    pub encoder: String,
    pub class: VendorClass,
    pub hw: bool,
    /// The target bitrate, bit/s.
    pub bitrate: u32,
}

/// A loudness measurement (`fin_audio::loudness::Measured`); levels that are minus infinity
/// (silence) are absent, never NaN.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoudnessMeasured {
    /// Integrated loudness, LUFS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrated: Option<f64>,
    /// Loudness range, LU.
    pub range: f64,
    /// dBTP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_peak: Option<f64>,
    /// dBFS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_peak: Option<f64>,
}

/// The two-pass loudness of Decision 12: pass 1's measurement, the gain and limiter decided,
/// and pass 2's measurement after them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportLoudness {
    /// The template's target; absent for `loudness: null` (measured and reported only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<LoudnessTarget>,
    pub before: LoudnessMeasured,
    pub after: LoudnessMeasured,
    pub gain_db: f64,
    /// The true-peak limiter ran.
    pub limited: bool,
    /// The ceiling the limiter holds, in dBTP: the template's `truePeak`, or 0 dBTP for a
    /// target without one (a gain never clips); absent for `loudness: null` (no limiter).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<f64>,
}

/// The audio track and the encoder that made it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportAudio {
    pub codec: AudioCodec,
    pub encoder: String,
    pub rate: u32,
    pub channels: u16,
    pub bitrate: u32,
    /// The encoder's priming samples, cut by the edit list.
    pub priming: u32,
    pub loudness: ReportLoudness,
}

/// One `ENCODER_HUNG` fallback (Decision 5): the render restarted from frame 0 on `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FellBack {
    pub from: String,
    pub to: String,
    pub code: String,
}

/// A decoded frame against the one sent to the encoder.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FrameQuality {
    /// dB; absent when infinite (the frames are identical).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub psnr: Option<f64>,
    pub ssim: f64,
}

impl FrameQuality {
    /// A measurement, with a PSNR that is not finite left out.
    pub fn new(psnr: f64, ssim: f64) -> FrameQuality {
        FrameQuality {
            psnr: psnr.is_finite().then_some(psnr),
            ssim,
        }
    }
}

/// The worker's verification of the file it wrote (Decision 15).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportVerify {
    /// Video frames in the file (`N`).
    pub frames: u64,
    /// Audio samples the edit list presents.
    pub samples: u64,
    pub first: FrameQuality,
    pub last: FrameQuality,
    /// The decoded audio's integrated loudness minus pass 2's, LU; absent for silence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loudness_lu: Option<f64>,
}

/// The three digests of Decision 14, BLAKE3 lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportDigests {
    /// Over the plan samples.
    pub plan: String,
    /// Over the NV12 planes handed to the encoder, in frame order.
    pub render: String,
    /// Over the post-limiter `f32` samples handed to the audio encoder.
    pub mix: String,
}

/// The export report (spec §9.3, Decision 20): the job's result, printed by `fin render`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportReport {
    pub file: ExportFile,
    pub bytes: u64,
    /// BLAKE3 of the file, lowercase hex (the commit's idempotence check, Decision 16).
    pub blake3: String,
    /// The video's duration, `frames / rate`.
    pub duration: Rational,
    pub frames: u64,
    pub rate: Rational,
    /// The encoded frame.
    pub size: Size,
    pub range: ReportRange,
    pub template: TemplateRef,
    pub purpose: RenderPurpose,
    pub video: ReportVideo,
    pub audio: ReportAudio,
    /// `|sample_at(from) − from × 48000|`, at most 0.5.
    pub av_offset_samples: f64,
    pub fell_back: Vec<FellBack>,
    pub verify: ReportVerify,
    pub digests: ReportDigests,
    /// `EXPORT_ASPECT_FIT`, `LOUDNESS_TARGET_UNREACHABLE`, `EXPORT_QUALITY_LOW`,
    /// `SOURCE_OUT_OF_RANGE`, …
    pub warnings: Vec<CoreError>,
    pub render_version: u32,
    pub audio_version: u32,
    /// The text measurer's fingerprint, when captions were measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_engine: Option<String>,
    pub plan_samples: Vec<PlanSample>,
    pub rev: u64,
    pub branch: String,
}

/// What `media.render` v1 answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenderResult {
    pub report: ExportReport,
}
