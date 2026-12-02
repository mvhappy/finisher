//! The details of the library feature's file and asset codes (#323 Task 4e): a file a library,
//! a probe or a media job reads. Each a job can end with declares the job relays' `job`, `asset`
//! and `fix` (`fin-errors` `tests/job_codes.rs`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// `ASSET_IN_USE`: the asset, the items that use it (`clips` and `items`, the same list) and the font `pins` that name it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AssetInUse {
    pub id: String,
    pub clips: Vec<String>,
    pub items: Vec<String>,
    pub pins: Vec<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// fin-core's `apply.rs` `at_op`: the op of the transaction that failed; `fin`'s batch and apply relays add the `line` or edit `index`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op_index: Option<u64>,
    /// The stale-commit relays (fin-core `rebase/engine.rs` `at_base`, fin-store `commit.rs`
    /// `with_tx_id`): the transaction's `baseRev` and `txId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_rev: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
}

impl Details for AssetInUse {
    const CODE: &'static str = "ASSET_IN_USE";
}

/// `ASSET_NOT_FOUND`: the asset (and its branch) a media call or job names; a probe's `path`; a placed workspace file's `path` with `reason: placementGone`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AssetNotFound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
}

impl Details for AssetNotFound {
    const CODE: &'static str = "ASSET_NOT_FOUND";
}

/// `ASSET_UNREADABLE`: the file (`path`, dropped by `scrubPath` for an asset's caller) and why (`reason`, an I/O `cause`), or where an Ogg stream broke (`at`, `format`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AssetUnreadable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// A media job's library file the opener could not read (`media/job_sources.rs` `open_library`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
}

impl Details for AssetUnreadable {
    const CODE: &'static str = "ASSET_UNREADABLE";
}

/// `FILE_NOT_FOUND`: a library file that is gone (`reason`: `gone`, a binding's why, `unmapped` with the worker's `fix`), with its `library`; the catalog's `fp` or `dir` (`null` when the request named none).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FileNotFound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FileNotFound {
    const CODE: &'static str = "FILE_NOT_FOUND";
}

/// `FILE_CHANGED`: the file is not the content asked for: the fingerprint `expected` and the `actual` one (the probe worker's `path`), or a binding's `reason: changed`; a media job's opener names the file's `library`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FileChanged {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// A media job's library file the opener found changed (`media/job_sources.rs` `open_library`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FileChanged {
    const CODE: &'static str = "FILE_CHANGED";
}

/// `FILE_CLOUD_ONLY`: a placeholder whose data is not on this machine. A media job's opener names
/// the file's `library` (`media/job_sources.rs` `open_library`); `asset.probe`'s own refusal
/// sends none.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FileCloudOnly {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FileCloudOnly {
    const CODE: &'static str = "FILE_CLOUD_ONLY";
}

/// `FILE_NOT_LISTED`: a library job's item has no line in the batch file. Raised with no details
/// of its own; a job's error carries the job relays' keys (`jobs/lifecycle.rs`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FileNotListed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FileNotListed {
    const CODE: &'static str = "FILE_NOT_LISTED";
}

/// `LIBRARY_BATCH_REFUSED`: a library scan stopped because the host refused a batch. Raised with no
/// details of its own; a job's error carries the job relays' keys (`jobs/lifecycle.rs`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryBatchRefused {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for LibraryBatchRefused {
    const CODE: &'static str = "LIBRARY_BATCH_REFUSED";
}

/// `PATH_AMBIGUOUS`: the files (`fileIds`) or folders (`dirIds`) the path names, and their `library`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PathAmbiguous {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_ids: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir_ids: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
}

impl Details for PathAmbiguous {
    const CODE: &'static str = "PATH_AMBIGUOUS";
}

/// `ASSET_UPDATE_INVALID`: the `asset` and the `reason` (`kindChanged` with `kind` and `to`, `layoutChanged` and `frameRateChanged` with `from` and `to`, `streamsMissing` with `streams`, `fontPinned` with the pins' `keys` and the faces `missing`, `tooShort` with the length `needed` and `got`, the `items` and `transitions` past it, `slotsMissing` with the `slots` and `bySlot`, `sameContent` with the `fingerprint`, foreign `fields` of a `kind`). Built in `fin-core` (`ops/asset_update.rs` `refused`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AssetUpdateInvalid {
    pub asset: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// `kindChanged`'s kind, or (`layoutChanged`, `frameRateChanged`) the new value of the fact
    /// `reason` and `what` name, with the old one as `from`: any JSON, of that fact's type (as
    /// `PLAN_MISMATCH`'s `expected`, Task 4c).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Value>,
    /// `layoutChanged`: which fact (`ops/util/media_format.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    /// `streamsMissing`: the streams the new file lacks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streams: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transitions: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slots: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_slot: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<String>>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// fin-core's `apply.rs` `at_op`: the op of the transaction that failed; `fin`'s batch and apply relays add the `line` or edit `index`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op_index: Option<u64>,
    /// The stale-commit relays (fin-core `rebase/engine.rs` `at_base`, fin-store `commit.rs`
    /// `with_tx_id`): the transaction's `baseRev` and `txId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_rev: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
}

impl Details for AssetUpdateInvalid {
    const CODE: &'static str = "ASSET_UPDATE_INVALID";
}
