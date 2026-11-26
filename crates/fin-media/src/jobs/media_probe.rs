//! `media.probe` v1 (readiness audit MEDIAIO-2 part 2): the shallow probe of one file whose
//! sample tables are over the in-process limit (`fin_probe::IN_PROCESS_MAX_SAMPLES`), run in a
//! cold, single-use worker under an address-space limit, at the worker's own limit
//! (`fin_probe::WORKER_MAX_SAMPLES`). `asset.probe` and `asset.reprobe` submit it; its answer is
//! the `Probe` the in-process probe would give, fingerprint included.
//!
//! The file is the job's one input, granted alone: a catalogued library file as `file` names
//! it (its library's binding, `fin-library`'s opener), any other file as the input
//! [`MEDIA_PROBE_ASSET`] bound by the host to the path it probed (a `legacy` location, whose
//! content the host checks against `fingerprint` when it binds it).
//!
//! `media.exportCheck` v1 (#778) is its sibling: `checkExportOutput`'s check of an export whose
//! tables are over the in-process limit (`fin_probe::check_export`), in the same cold worker
//! under the same limits, at the container's default sample limit. The export is bound as
//! [`media_probe_input`] too, checked against `fingerprint`, held against the report's facts the check reads (`ExportExpect`); the answer is
//! `null`, or the check's `PLAN_MISMATCH`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{ExportReport, InputName, ProxyLibraryFile, invalid};
use crate::{AudioCodec, Size, VideoCodec};
use fin_core::{CoreError, Rational};

/// The id of the `asset:` input a non-library file is bound as (`asset:probe`).
pub const MEDIA_PROBE_ASSET: &str = "probe";

/// The input a non-library file is bound as.
pub fn media_probe_input() -> InputName {
    InputName::asset(MEDIA_PROBE_ASSET).expect("a plain id")
}

/// `media.probe` v1: probe the file whose in-process fingerprint is `fingerprint`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaProbeParams {
    /// The in-process probe's fingerprint of the file: the worker's must equal it, else the
    /// job fails `FILE_CHANGED` (the file changed between the two probes).
    pub fingerprint: String,
    /// An opaque digest of which file the job binds (the host's hash of its canonical path, or
    /// of its library and chain), never the path itself: with `fingerprint` the job's identity,
    /// so concurrent probes of one file share a job and two files that only share a fingerprint
    /// do not.
    pub source: String,
    /// A catalogued library file; absent, the job's [`media_probe_input`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<ProxyLibraryFile>,
    /// Hash the whole file when it is at most `fin_probe::CONTENT_HASH_MAX_BYTES` (what
    /// `asset.probe` answers as `contentHash`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hash: bool,
}

impl MediaProbeParams {
    /// A fingerprint, a 64-hex `source`, and a library file as [`ProxyLibraryFile::check`] takes it.
    pub fn check(&self) -> Result<(), CoreError> {
        if self.fingerprint.is_empty() {
            return Err(invalid("fingerprint", "empty".into()));
        }
        if self.source.len() != 64 || !self.source.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid("source", "not 64 hex digits".into()));
        }
        self.file.as_ref().map_or(Ok(()), ProxyLibraryFile::check)
    }
}

/// What an export's check holds the file against (`fin_probe::check_export`): the facts of the
/// render worker's report it reads, and no more (no free text the worker wrote).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportExpect {
    /// The file's size.
    pub bytes: u64,
    pub video_codec: VideoCodec,
    /// The encoded frame.
    pub size: Size,
    /// The video's frames (samples, and frames presented).
    pub frames: u64,
    /// The video's duration, `frames / rate`.
    pub duration: Rational,
    pub audio_codec: AudioCodec,
    /// The audio's sample rate and channels.
    pub rate: u32,
    pub channels: u16,
    /// The audio samples presented after the priming and padding.
    pub samples: u64,
}

impl From<&ExportReport> for ExportExpect {
    fn from(r: &ExportReport) -> Self {
        ExportExpect {
            bytes: r.bytes,
            video_codec: r.video.codec,
            size: r.size,
            frames: r.frames,
            duration: r.duration,
            audio_codec: r.audio.codec,
            rate: r.audio.rate,
            channels: r.audio.channels,
            samples: r.verify.samples,
        }
    }
}

/// `media.exportCheck` v1: check the export bound as [`media_probe_input`] against `expect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportCheckParams {
    /// The in-process check's fingerprint of the export (the host checks the binding against
    /// it): the worker's must equal it, else the job fails `FILE_CHANGED`.
    pub fingerprint: String,
    /// What the render worker's report says of the export.
    pub expect: ExportExpect,
}

impl ExportCheckParams {
    /// A fingerprint.
    pub fn check(&self) -> Result<(), CoreError> {
        if self.fingerprint.is_empty() {
            return Err(invalid("fingerprint", "empty".into()));
        }
        Ok(())
    }
}
