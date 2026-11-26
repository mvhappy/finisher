//! The 8C host calls (plan 8C Decisions 15 and 17; pl §3.6, §3.7): `media.pcm`,
//! `analysis.get`, `analysis.find` and `job.submit`. Params (plugin → host) refuse unknown
//! fields; replies (host → plugin) ignore a newer host's. Reach, grants and limits are the
//! host's checks; these types fix the shapes.

use fin_core::analysis::{ArtifactKind, ArtifactRef};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The longest range one `media.pcm` call copies, in milliseconds (30 minutes, 115.2 MB of
/// 16 kHz mono `f32`); the analyzer pages.
pub const MAX_PCM_RANGE_MS: u64 = 30 * 60 * 1000;
/// The most `in/` bytes `media.pcm` and `analysis.get` copies may add up to in one job.
pub const MAX_JOB_INPUT_BYTES: u64 = 4 << 30;
/// The most `job.submit` calls one job may make.
pub const MAX_JOB_SUBMITS: u32 = 16;

/// A range of source time, `fromMs < toMs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MsRange {
    pub from_ms: u64,
    pub to_ms: u64,
}

/// `media.pcm` (`media:read`): copies a range of the input's decoded audio (`f32`
/// little-endian) into this job's `in/` as one file. Exactly one of `fingerprint` and `asset`;
/// the whole input when `range` is absent (within [`MAX_PCM_RANGE_MS`]). Only the rate and
/// layout of an existing feed recipe are served (16 kHz mono in 8C).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaPcm {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<MsRange>,
    pub rate: u32,
    pub channels: u8,
}

impl MediaPcm {
    /// The shape rules serde cannot say: one source, a non-empty range.
    pub fn check(&self) -> Result<(), String> {
        if self.fingerprint.is_some() == self.asset.is_some() {
            return Err("name exactly one of fingerprint and asset".into());
        }
        if let Some(r) = self.range
            && r.from_ms >= r.to_ms
        {
            return Err("range: fromMs must be below toMs".into());
        }
        Ok(())
    }
}

/// `media.pcm`'s reply: the file's name in `in/` and the samples it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaPcmReply {
    /// A plain name in this job's `in/` (`pcm-<n>.f32`).
    pub file: String,
    pub rate: u32,
    pub channels: u8,
    /// Sample frames in the file.
    pub frames: u64,
    /// The first frame's index in the whole input.
    pub start_sample: u64,
}

/// How `analysis.get` delivers an artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Delivery {
    /// A copy in this job's `in/` (cold kinds).
    #[default]
    File,
    /// Pages of its canonical JSON in replies (warm kinds).
    Inline,
}

/// `analysis.get` (`project:read` or `media:read`, reach-checked). Inline pages are at most
/// the context's `pageBytes` before base64; page 0's reply carries `contentBlake3`, which every
/// later request sends as `expect` (a changed artifact is `ARTIFACT_STALE`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalysisGet {
    pub r#ref: ArtifactRef,
    #[serde(default)]
    pub delivery: Delivery,
    /// Inline only: the page (0 when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Inline only: page 0's `contentBlake3`, for every later page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<String>,
}

/// `analysis.get`'s reply: a file in `in/`, or one page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AnalysisGetReply {
    #[serde(rename_all = "camelCase")]
    File {
        /// A plain name in this job's `in/` (`artifact-<n>.json`).
        file: String,
        bytes: u64,
        content_blake3: String,
    },
    #[serde(rename_all = "camelCase")]
    Page {
        page: u32,
        pages: u32,
        /// The whole artifact's size.
        bytes: u64,
        content_blake3: String,
        /// Base64 of this page's bytes.
        data: String,
    },
}

/// `analysis.find` (reach-checked): the newest artifact of `kind` for the input whose recipe
/// matches this host's runtime class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalysisFind {
    pub fingerprint: String,
    pub kind: ArtifactKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisFindReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<ArtifactRef>,
}

/// `job.submit` (`jobs:submit`): one of the calling plugin's own kinds (in 8C, `plugin.analyze`
/// naming one of its own analyzers), owned by the invoker with invoker ∩ grants; at most
/// [`MAX_JOB_SUBMITS`] per job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JobSubmit {
    pub kind: String,
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobSubmitReply {
    /// The new job's id.
    pub job: String,
}
