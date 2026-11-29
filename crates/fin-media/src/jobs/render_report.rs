//! The export report of `media.render` v1 (sub-project 6E plan Decision 20, spec §9.3):
//! [`ExportReport`], the job's [`RenderResult`], and where the file went ([`ExportFile`],
//! Decision 17). Split out of `render.rs` (re-exported there) to keep it under the size limit.

use fin_core::{CoreError, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::render::{RenderPurpose, TemplateRef};
use super::{PlanSample, Profile};
use crate::backend::VendorClass;
use crate::export::fit::H264Level;
use crate::export::template::LoudnessTarget;
use crate::{AudioCodec, Size, VideoCodec};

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
    /// H.264 only: the `level_idc` the file signals (10 × the level: 42 is 4.2), the smallest
    /// its measured stream fits and at least the template's derived one (6E Task 35;
    /// `LEVEL_RAISED` among the warnings when above it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<u8>")]
    pub level: Option<H264Level>,
    /// The `fin_media::backend` name of the encoder that wrote the file.
    pub encoder: String,
    pub class: VendorClass,
    pub hw: bool,
    /// The target bitrate, bit/s.
    pub bitrate: u32,
    // A hardware encoder's quality check on this machine, as the chooser took it (6E Task 31; a
    // doc comment here would make the generator copy `QualityWorst`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "super::QualityWorst")]
    pub qualified: Option<super::QualityWorst>,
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
    /// `EXPORT_ASPECT_FIT`, `LOUDNESS_TARGET_UNREACHABLE`, `EXPORT_QUALITY_LOW`, `LEVEL_RAISED`,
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
    /// `job.done`'s `media` object (6E Task 16), only with `start.diagnostics` on: `finisherd`
    /// keeps it through the commit for the journal. No path, no file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<fin_core::events::payloads::JobMedia>,
}
