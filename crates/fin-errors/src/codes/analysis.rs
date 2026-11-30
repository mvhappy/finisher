//! The analysis feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there. 8C's artifact and analysis rows (plan 8C, Global Constraints
//! "Errors"; Task 17, 17-read) are typed here; the model rows in Task 4c (`analysis/models.rs`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

#[path = "analysis/models.rs"]
mod models;
pub use models::*;

const F: &str = "analysis";

pub const CODES: &[Entry] = &[
    // A model file's bytes are not its pinned SHA-256 (8C Decision 10): `details.model`; a
    // fetched body, or a placed file found changed (`details.reason: digest |
    // changedWhileHashing | missing`). The model's files are deleted and fetched again.
    Entry::typed::<ModelHashMismatch>(F, Conflict),
    // A model download failed (8C Decision 10): `details.model`, `reason` (`http404`,
    // `network`, `privateAddress`, `origin`, `redirect`, `badRange`, `tooLarge`, `proxy`,
    // `proxyAuth`, `proxyConfig`, …). Model downloads honour HTTPS_PROXY, ALL_PROXY and
    // NO_PROXY, then the macOS and Windows proxy settings (#17); the fix names what to check.
    Entry::typed::<ModelDownloadFailed>(F, Unavailable),
    // Models an analysis needs are not on this server and `analysis.models.autoFetch` is off
    // (8C Decision 11): `details.models`; the fix names the fetch command.
    Entry::typed::<ModelMissing>(F, Unavailable),
    // `models.rm` of a model a registered stage or a running job uses (8C Decision 21):
    // `details.stage` (a library stage, `analyze:<plugin>:<analyzer>`); of a model being
    // fetched or checked: `details.reason` (`fetching` or `verifying`) instead.
    Entry::typed::<ModelInUse>(F, Unavailable),
    // The models an analysis needs are still downloading (8C Decision 11, Task 20b): `fin
    // transcript`'s waiting read, from `analysis.run`'s `making` answer naming them; run it
    // again once they are ready (`fin models ls` shows them).
    Entry::typed::<ModelsFetching>(F, Unavailable),
    // A detecting analysis heard a language whose models are not chosen (8C Task 29):
    // `details.detected` (the language it is one of), `available` and the `model` it lacked;
    // the fix names the models picker.
    Entry::typed::<AnalysisLanguageNotChosen>(F, Unavailable),
    Entry::typed::<ArtifactNotFound>(F, Validation),
    Entry::typed::<ArtifactStale>(F, Conflict),
    Entry::typed::<WordRangeInvalid>(F, Validation),
    Entry::typed::<AnalyzerNotFound>(F, Validation),
    Entry::typed::<AnalysisLanguageUnsupported>(F, Validation),
    Entry::typed::<AnalysisFailed>(F, Conflict),
];

/// `ARTIFACT_NOT_FOUND` (pl §13): no cached artifact answers, or none the caller reaches. By
/// ref, an artifact reaches a project once a commit or `serve` names it (`analysis.status`
/// marks those `served`); by an asset of the project, the newest artifact of the kind made
/// from its fingerprint does, and then serves it. One out of reach answers the same. The
/// plugin host's calls (8C Task 16) name the `fingerprint` asked for; `reason: feedMissing`
/// (`media.pcm`, Decision 16): the input's `pcm16m` feed is not cached (`retryable`: the
/// analysis kind's next attempt may find it). `reason: unverified` (`analysis.run`, 8C Task
/// 17-run): the server holds no evidence that the project holds the asset's file (Gitea #684),
/// so nothing is served across projects and no analysis starts.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ArtifactNotFound {
    /// The ref asked for (`ar:<kind>:<hex16>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
    /// The kind asked for with an asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The asset asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// The input's fingerprint asked for (a plugin's `media.pcm`, `analysis.find`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// `feedMissing`: the input is in reach but its PCM feed is not cached; `unverified`: the
    /// server cannot tell that the asset's file is the project's (`analysis.run`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

impl Details for ArtifactNotFound {
    const CODE: &'static str = "ARTIFACT_NOT_FOUND";
}

/// `ARTIFACT_STALE` (pl §13): an artifact is not the one the caller holds. No `reason`: a
/// caption cites `artifact`, which is not the `current` transcript and was not given
/// (`caption.resync`), or which the project cannot read (`fin caption resync`, caption `item`); `wordsChanged` (8C Task 19): caption `item`'s `words` no longer stand
/// for `wordRange` of `artifact`; `content` (`analysis.get`): `expected`, the first page's
/// content hash sent as `expect`, is not the artifact's now (`actual`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ArtifactStale {
    pub artifact: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// `[first, end)` of the cited transcript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word_range: Option<[u32; 2]>,
    /// How many words the caption holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

impl Details for ArtifactStale {
    const CODE: &'static str = "ARTIFACT_STALE";
}

/// `WORD_RANGE_INVALID` (fin-core `analysis::words`, `compose`): `words` is what the caller
/// addressed (a range or a quote); `reason`: `syntax`, `reversed`, `outOfRange`
/// (`transcriptWords`), `outsideClip` (`clip`), `quoteNotFound` / `quoteAmbiguous`
/// (`candidates`, a few, and `count`), `remapEmpty` / `remapAmbiguous` (`sourceMs`, `current`,
/// `remapped`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WordRangeInvalid {
    pub reason: String,
    pub words: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript_words: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    /// The old range's source span `[startMs, endMs]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ms: Option<[u64; 2]>,
    /// The current transcript's ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// The caption was remapped from another transcript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remapped: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

impl Details for WordRangeInvalid {
    const CODE: &'static str = "WORD_RANGE_INVALID";
}

/// `ANALYZER_NOT_FOUND` (pl §13): no enabled analyzer makes `kind` (for `language`), or the
/// named `analyzer` is not one; a kind reserved for a later batch (8D–8F) too. An `analyze`
/// job ends with it, hence the job relays' `job`, `asset` and `fix`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AnalyzerNotFound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analyzer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AnalyzerNotFound {
    const CODE: &'static str = "ANALYZER_NOT_FOUND";
}

/// `ANALYSIS_LANGUAGE_UNSUPPORTED` (pl §13): the analysis takes no `language`; `supported`
/// lists the tags it takes.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AnalysisLanguageUnsupported {
    pub language: String,
    pub supported: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AnalysisLanguageUnsupported {
    const CODE: &'static str = "ANALYSIS_LANGUAGE_UNSUPPORTED";
}

/// `ANALYSIS_FAILED` (pl §13): an analysis `stage` failed (`vad`, `asr`, `align`, `boundary`,
/// `assemble`), with the broken `rule` and its JSON pointer `at`, or a boundary `model` and its
/// `reason`. `stage: read`: a cached `artifact` the host will not serve: it fails the
/// transcript's validation (`rule`, `at`; adopted artifacts are not validated at open), or its
/// bytes are not its recorded hash (`rule: contentBlake3`). Analyze again. `stage: feed`: the
/// library's `pcm16m` stage failed or skipped the file (`analysis.runLibrary`, 8C Task 17-run),
/// that row's code as `reason`. `reason: feedMissing` is never a job's end: it is why a library
/// stage's job was not submitted (logged; 8C Task 18), the file's `pcm16m` row done but the media
/// cache holding no current entry of it, and its feed is made again.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AnalysisFailed {
    pub stage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
    /// `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AnalysisFailed {
    const CODE: &'static str = "ANALYSIS_FAILED";
}
