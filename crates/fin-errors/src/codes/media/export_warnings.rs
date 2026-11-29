//! The export feature's warnings (#323 Task 4c; split from `export.rs`): what an export
//! report's `warnings` carry beside the file it made, never the error it fails with.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Details;

/// Where the timeline's picture sits inside the template's frame (pixels).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportViewport {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// `EXPORT_ASPECT_FIT` (a warning, `fit::aspect_fit_warning`): the `timeline` (`[w, h]`) is
/// fitted into the `template`'s `frame` at `viewport`, on black bars.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportAspectFit {
    pub timeline: [u32; 2],
    pub frame: [u32; 2],
    pub template: String,
    pub viewport: ExportViewport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ExportAspectFit {
    const CODE: &'static str = "EXPORT_ASPECT_FIT";
}

/// `EXPORT_QUALITY_LOW` (a warning, `render_verify.rs`): `what: video`, a sampled `frame`
/// decoding below T5 (`psnr` in dB, absent or `null` for identical planes; `ssim`), or `what:
/// loudness`, the exported audio `lu` LU from the mix.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportQualityLow {
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub psnr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssim: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lu: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ExportQualityLow {
    const CODE: &'static str = "EXPORT_QUALITY_LOW";
}

/// `LOUDNESS_TARGET_UNREACHABLE` (a warning, fin-audio `normalise`): the `target` LUFS cannot
/// be reached from the `measured` loudness (`null`: silent).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LoudnessTargetUnreachable {
    #[serde(default)]
    pub measured: Option<f64>,
    pub target: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for LoudnessTargetUnreachable {
    const CODE: &'static str = "LOUDNESS_TARGET_UNREACHABLE";
}

/// `LEVEL_RAISED` (a warning, 6E Task 35, owner decision 2026-11-28): the export's H.264 stream
/// did not fit the level its template `derived` (`fin_media::export::fit::h264_level`), so the
/// mux measured it and `written` the smallest level it fits (at most 5.1) into its `avcC` record
/// and every SPS; `limit` is the derived level's limit it broke first: `hrd` (its reference
/// decoder) or `minCr` (an access unit past its compression ratio). Levels as `4.1`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LevelRaised {
    pub derived: String,
    pub written: String,
    pub limit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for LevelRaised {
    const CODE: &'static str = "LEVEL_RAISED";
}
