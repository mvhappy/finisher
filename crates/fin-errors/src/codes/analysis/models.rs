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
/// `tooLarge`, `proxy`, `proxyAuth`, `proxyConfig`, …) or `io` (the model's directory).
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
/// while `analysis.models.autoFetch` is off, or a placed model whose directory is gone.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelMissing {
    pub models: Vec<String>,
}

impl Details for ModelMissing {
    const CODE: &'static str = "MODEL_MISSING";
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
