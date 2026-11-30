//! The `analyzers` contribution (pl §4.2, §8.1; plan 8C Decisions 13, 19, 21, 24): an analyzer
//! a code plugin runs in a cold `analyze` job, the artifact it makes, the input it reads, its
//! parameters and the models it needs, and a pack kind's artifact schema (#451). Checked by
//! `validate` (ids, models, the schema subset, languages, resources); consumed from the host API
//! minor Task 15a takes.

use fin_core::analysis::ArtifactKind;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schema_subset::SchemaSubset;

/// The most memory an analyzer may declare, in MiB (pl §3.3: 16 GiB).
pub const MAX_ANALYZER_MEMORY_MIB: u32 = 16 * 1024;
/// The most threads an analyzer may declare.
pub const MAX_ANALYZER_THREADS: u32 = 64;

/// An analyzer: code a plugin runs in a cold `analyze` job over a media or project input to make
/// one artifact (a built-in kind such as a transcript, or a kind the pack defines), with its
/// parameters, resources and the models it needs declared up front.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalyzerContribution {
    /// `[a-z][a-z0-9-]{0,31}`, unique in the plugin.
    pub id: String,
    /// Semver, build metadata allowed (`@finisher/speech` writes `<semver>+s<SPEECH_VERSION>`);
    /// part of every recipe, so a new version re-keys every artifact.
    pub version: String,
    /// The kind of artifact it makes (one per job in 8C).
    pub artifact: ArtifactKind,
    /// The version of that kind's format it writes (the transcript is kv 1). For a pack's kind,
    /// the version of its `artifactSchema`: every analyzer of the manifest making the kind
    /// declares the same.
    pub kv: u32,
    // A pack kind's format, in 8B's subset (#451): required when `artifact` is a pack's kind,
    // refused for a built-in (whose format is fin-core's); the host checks every copy it commits
    // against it (a plain comment, as `params` has). Present means a schema: `null` does not
    // parse.
    #[serde(
        default,
        deserialize_with = "crate::schema_subset::present_schema",
        skip_serializing_if = "Option::is_none"
    )]
    pub artifact_schema: Option<SchemaSubset>,
    pub inputs: AnalyzerInputs,
    // The params' schema, in 8B's subset (a plain comment: a doc comment beside a `$ref` makes
    // the generated TypeScript repeat the type).
    pub params: SchemaSubset,
    /// The params' defaults: an object of values of `params` (its `required` aside). The host
    /// merges a request over them (`resolveAnalyzerParams`) and hashes the resolved values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defaults: Option<Value>,
    pub applies_to: AppliesTo,
    pub resources: AnalyzerResources,
    /// Ids of the manifest's `models` this analyzer needs, each once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    /// A library stage (`analyze:<plugin>:<analyzer>`), when it runs over library files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<StageDecl>,
}

/// What an analyzer reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum AnalyzerInputs {
    /// PCM through `media.pcm` copies into `in/` (16 kHz mono in 8C: the one feed recipe).
    Audio { rate: u32, channels: u8 },
    /// Other artifacts of the same input, through `analysis.get`. (Frames come with 8D.)
    Artifacts { kinds: Vec<ArtifactKind> },
}

/// The media an analyzer applies to.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    Audio,
    Video,
}

/// Which inputs an analyzer covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppliesTo {
    /// Content languages (BCP 47). **Absent: any** language the analyzer reports; **empty:
    /// none** (Decision 24: the bundled speech manifest lists no language until one passes
    /// the gate).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// At least one, each once.
    pub media: Vec<MediaKind>,
}

impl AppliesTo {
    /// Whether `language` (a BCP 47 tag, compared exactly) is covered.
    pub fn covers(&self, language: &str) -> bool {
        self.languages
            .as_ref()
            .is_none_or(|l| l.iter().any(|x| x == language))
    }
}

/// What one job of the analyzer needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalyzerResources {
    /// 1 to 16,384 MiB: the job's memory limit.
    #[serde(rename = "memoryMiB")]
    pub memory_mib: u32,
    /// 1 to 64: intra-op threads it uses.
    pub threads: u32,
}

/// A library stage for the analyzer (5D; Decision 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StageDecl {
    /// Always `true` in 8C (the only stage kind).
    pub library: bool,
    /// Whether attached libraries run it unless a person turns it off.
    #[serde(default)]
    pub default: bool,
    /// Stages that must be done for a file first (`pcm16m` for audio).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
}
