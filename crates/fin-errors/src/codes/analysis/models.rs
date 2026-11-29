//! The details of the analysis feature's model codes (#323 Task 4c): `fin-fetch`'s downloads,
//! `fin-node`'s model store and `finisherd`'s model manager (`analysis/models.ts`). A failed
//! model's error is kept on its row (`models.list`, `models.watch`) as raised.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Details;

/// `MODEL_HASH_MISMATCH` (8C Decision 10): a fetched body of `model` is not its pinned SHA-256
/// (`fin-fetch`), or a placed `file` of it was found changed (`fin-node`'s store, `reason`:
/// `digest`, `changedWhileHashing`, `missing`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelHashMismatch {
    pub model: String,
    /// The file's name in the model's directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ModelHashMismatch {
    const CODE: &'static str = "MODEL_HASH_MISMATCH";
}

/// `MODEL_DOWNLOAD_FAILED` (8C Decision 10): `model`'s download failed; `reason` is
/// `fin-fetch`'s (`http404`, `network`, `privateAddress`, `origin`, `redirect`, `badRange`,
/// `tooLarge`, `proxy`, `proxyAuth`, `proxyConfig`, …), `io` (the model's directory) or
/// `cancelled` (8C Task 29: its choice was taken back while it downloaded; what arrived is kept,
/// so choosing it again resumes).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelDownloadFailed {
    pub model: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ModelDownloadFailed {
    const CODE: &'static str = "MODEL_DOWNLOAD_FAILED";
}

/// `MODEL_MISSING` (8C Decision 11): the `models` an analysis needs that are not on this server
/// while `analysis.models.autoFetch` is off, or a placed model whose directory is gone; or that no
/// person chose on this server (8C Task 29, `models.choose`: the fix names the models picker).
/// The analyze kind's `prepare` raises it too, so a job's relays may add `job`, `asset`, `fix`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelMissing {
    pub models: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ModelMissing {
    const CODE: &'static str = "MODEL_MISSING";
}

/// `MODELS_FETCHING` (8C Decision 11, Task 20b): `fin transcript` asked `analysis.run` for the
/// `artifact` of `asset` by `analyzer`, which answered `making` with the `models` it downloads
/// first; nothing else starts until they are ready. Raised by `fin` alone, from that answer
/// (the server keeps answering `making`): each model as the answer names it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelsFetching {
    pub asset: String,
    pub artifact: String,
    pub analyzer: String,
    pub models: Vec<FetchingModel>,
}

impl Details for ModelsFetching {
    const CODE: &'static str = "MODELS_FETCHING";
}

/// A model `analysis.run` fetches before the analysis runs: its size in bytes, licence and
/// attribution (`AnalysisRunModelSchema`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FetchingModel {
    pub id: String,
    pub bytes: u64,
    pub licence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
}

/// `MODEL_IN_USE` (8C Decision 21): `models.rm` of a `model` a registered `stage` or a running
/// job uses (`analyze:<plugin>:<analyzer>`), or one being fetched or checked (`reason`:
/// `fetching`, `verifying`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelInUse {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for ModelInUse {
    const CODE: &'static str = "MODEL_IN_USE";
}

/// `ANALYSIS_LANGUAGE_NOT_CHOSEN` (8C Task 29): an analysis that detected its language heard
/// one whose models are not chosen on this server. The host tells it from the analyzer's
/// answer (the model it lacked, `model`): `detected` is the languages that model serves outside
/// the `available` ones (the languages whose models are all chosen and ready), so the speech is
/// in one of them. Choose that language's models, or analyze in an available language.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AnalysisLanguageNotChosen {
    pub detected: Vec<String>,
    pub available: Vec<String>,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AnalysisLanguageNotChosen {
    const CODE: &'static str = "ANALYSIS_LANGUAGE_NOT_CHOSEN";
}
