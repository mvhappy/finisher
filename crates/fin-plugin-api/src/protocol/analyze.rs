//! An `analyze` v1 job's params and result (plan 8C Decisions 13 and 14; pl §3.5, §3.6
//! `analyze.run`): the cold, batch-of-one plugin kind every analyzer runs in.
//!
//! The host builds [`AnalyzeRun`] (the artifact id and recipe are computed by the host, never by
//! the plugin) and the engine validates every submit with it, so it refuses unknown fields: a
//! new field is a new kind version. The plugin writes its artifact into this job's `out/` and
//! answers [`AnalyzeResult`]; the host copies and validates the file after the process exits.

use fin_core::analysis::{ArtifactKind, ArtifactRef, Recipe};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::manifest::RESERVED_DEVICE_NAMES;

/// The job kind of an analysis: `<family>.<kind>` as finisherd's registry names every kind, as
/// the 8B kinds `plugin.command` and `plugin.hook` are (8C Task 15).
pub const ANALYZE_KIND: &str = "plugin.analyze";
/// The version of [`ANALYZE_KIND`]'s params and result.
pub const ANALYZE_KIND_VERSION: u32 = 1;

/// What the analyzer reads: the input and what the host knows of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalyzeInput {
    /// The source's content fingerprint (`media.pcm` takes it).
    pub fingerprint: String,
    /// The input's duration in milliseconds: every time in the artifact is within it.
    pub duration_ms: u64,
    /// The content language (BCP 47) the request or the project names; absent: detect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// One model the job may read: one directory per model, the graph and its external data side
/// by side under their manifest names (Decision 10), granted read-only as the handle
/// `model:<id>` (arch D46).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelPath {
    /// The manifest's model id.
    pub id: String,
    /// The model's (or file set's) SHA-256.
    pub sha256: String,
    /// The file names under the handle `model:<id>`.
    pub files: Vec<String>,
}

/// An `analyze` v1 job's params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalyzeRun {
    /// The analyzer contribution's id in the plugin's manifest.
    pub analyzer: String,
    /// The artifact this job makes (its recipe's id; the job's dedupe key).
    pub artifact: ArtifactRef,
    pub recipe: Recipe,
    pub input: AnalyzeInput,
    /// The resolved params, defaults included (the recipe's `spec.params`).
    pub params: Value,
    pub models: Vec<ModelPath>,
}

/// One artifact the analyzer wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArtifactOut {
    pub kind: ArtifactKind,
    /// A plain name in this job's `out/` ([`output_name_ok`]); the host joins it itself.
    pub file: String,
    /// The file's size, as written through the SDK's declared-size writer.
    pub bytes: u64,
    /// BLAKE3 of the file's bytes, 64 lower-case hex digits.
    pub content_blake3: String,
}

/// An `analyze` v1 job's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalyzeResult {
    pub artifacts: Vec<ArtifactOut>,
}

impl AnalyzeResult {
    /// Each artifact's name is plain and its hash well formed; `Err` names the first that is
    /// not (the host answers `PLUGIN_OUTPUT_INVALID {reason: schema}`). Which kinds and how many
    /// the analyzer may write is the host's check.
    pub fn check(&self) -> Result<(), String> {
        for a in &self.artifacts {
            if !output_name_ok(&a.file) {
                return Err(format!("{:?} is not a plain output name", a.file));
            }
            if !hex64(&a.content_blake3) {
                return Err(format!(
                    "{}: contentBlake3 is not 64 lower-case hex digits",
                    a.file
                ));
            }
        }
        Ok(())
    }
}

fn hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// An output file name: `[a-z0-9][a-z0-9._-]{0,63}`, not ending in `.`, and not a Windows
/// device name with or without an extension. No separator and no `..` can pass.
pub fn output_name_ok(s: &str) -> bool {
    let b = s.as_bytes();
    let stem = s.split('.').next().unwrap_or("");
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(&c))
        && !s.ends_with('.')
        && !RESERVED_DEVICE_NAMES
            .iter()
            .any(|d| d.eq_ignore_ascii_case(stem))
}
