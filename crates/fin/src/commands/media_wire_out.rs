//! The media workers' result parts `fin` relays (#740): mirrors of `fin-media`'s wire types,
//! which `fin` cannot depend on, as the model contract
//! (`packages/core-types/schema/fin-core.schema.json`) defines them: `media caps`' excluded and
//! dropped rows and its worker, and `render`'s report parts. The parts whose keys clash with
//! another output's stay `Value` (#740's follow-up). Like every declared output they describe
//! and check only (arch D54): no output is built from them. Each refuses unknown keys, so a
//! worker that adds one fails the output check in the tests until its mirror here follows.

use fin_core::Rational;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Who provides a backend (spec §6.1).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub enum VendorClass {
    #[serde(rename = "os")]
    Os,
    #[serde(rename = "gpu")]
    Gpu,
    #[serde(rename = "software")]
    Software,
    #[serde(rename = "plugin")]
    Plugin,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub enum VideoCodec {
    #[serde(rename = "av1")]
    Av1,
    #[serde(rename = "h264")]
    H264,
    #[serde(rename = "hevc")]
    Hevc,
    #[serde(rename = "vp9")]
    Vp9,
    #[serde(rename = "vp8")]
    Vp8,
    #[serde(rename = "proRes")]
    ProRes,
    #[serde(rename = "other")]
    Other,
}

/// Why the probe left a hardware encoder out (plan 6B-1 Decision 19).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub enum ExclusionReason {
    #[serde(rename = "openFailed")]
    OpenFailed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "hung")]
    Hung,
}

/// A hardware encoder the probe found but left out: it failed its test clip, so neither the
/// proxy codec choice nor `hwenc` counts it. Names and the error's code only (owner decision
/// 7: no OS string).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExcludedEncoder {
    pub backend: String,
    pub class: VendorClass,
    /// The error's code (`ENCODE_FAILED`, `ENCODER_HUNG`, `CODEC_UNAVAILABLE`, …).
    pub code: String,
    pub codec: VideoCodec,
    pub reason: ExclusionReason,
}

/// A platform decoder the probe dropped from every row of a codec: its one-frame fixture did
/// not decode (`failed`: it did not open, erred or gave no frame) or passed the decode deadline
/// (`hung`). Names only (owner decision 7).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DroppedDecoder {
    pub backend: String,
    pub class: VendorClass,
    pub codec: VideoCodec,
    /// `failed` or `hung` (a decoder that did not open is `failed`).
    pub reason: ExclusionReason,
}

/// The OS confinement the worker applied to itself (spec §3.5.1).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub enum WorkerSandbox {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "landlock")]
    Landlock,
    #[serde(rename = "worker")]
    Worker,
}

/// The worker binary's versions and confinement (v2).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerInfo {
    /// The worker's [`QUALITY_CHECK_VERSION`](super::QUALITY_CHECK_VERSION) (6E Task 30): a kept
    /// result of another version is stale. An answer from before it has none.
    #[serde(default)]
    pub quality_check: Option<u32>,
    /// [`RENDER_VERSION`](crate::RENDER_VERSION): part of every cache key (spec §2.5).
    pub render_version: u32,
    pub sandbox: WorkerSandbox,
    /// The compositor's pipeline set (`fin_compositor::shader_digest`: its WGSL and pipeline
    /// code, 16 hex digits): part of the GPU shader cache's key (sp6 §26.7 answer 8). An answer
    /// from before it has none.
    #[serde(default)]
    pub shader_digest: Option<String>,
    /// The `fin-workers` crate's version.
    pub version: String,
}

/// Where the export was written (Decision 17): inside the project by its project-relative
/// path, outside it by the file name only (never a path).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportFile {
    pub external: bool,
    /// The file name, when `external`.
    #[serde(default)]
    pub name: Option<String>,
    /// The project-relative path, when not `external`.
    #[serde(default)]
    pub path: Option<String>,
}

/// The range rendered, `[from, to)`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportRange {
    pub from: Rational,
    pub to: Rational,
}

/// A decoded frame against the one sent to the encoder.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrameQuality {
    /// dB; absent when infinite (the frames are identical).
    #[serde(default)]
    pub psnr: Option<f64>,
    pub ssim: f64,
}

/// The worker's verification of the file it wrote (Decision 15).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportVerify {
    pub first: FrameQuality,
    /// Video frames in the file (`N`).
    pub frames: u64,
    pub last: FrameQuality,
    /// The decoded audio's integrated loudness minus pass 2's, LU; absent for silence.
    #[serde(default)]
    pub loudness_lu: Option<f64>,
    /// Audio samples the edit list presents.
    pub samples: u64,
}

/// One `ENCODER_HUNG` fallback (Decision 5): the render restarted from frame 0 on `to`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FellBack {
    pub code: String,
    pub from: String,
    pub to: String,
}

/// The BLAKE3 of a frame plan at one time (plan 6A Decision 4): lowercase hex of the plan's
/// compact JSON, as `fin-core`'s eval corpus hashes it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanSample {
    pub at: Rational,
    pub blake3: String,
}

