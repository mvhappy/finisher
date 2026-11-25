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

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{InputName, ProxyLibraryFile, invalid};
use fin_core::CoreError;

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
