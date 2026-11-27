//! The details of the library feature's library and catalog codes (#323 Task 4e): the
//! registry's and the service's refusals, `library.status` warnings (`library/states.ts`
//! `libraryWarning`: a directory's `dir`, a collision `count`), and the catalog threads'
//! `CatalogFailure`s, which the client rethrows as they were made (`catalog/client.ts`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// `LIBRARY_ROOT_INVALID`: why the folder cannot be a library (`reason`) and its `path`, or the library (`id`) whose folder now resolves elsewhere.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryRootInvalid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl Details for LibraryRootInvalid {
    const CODE: &'static str = "LIBRARY_ROOT_INVALID";
}

/// `LIBRARY_OVERLAP`: the library the folder overlaps.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryOverlap {
    pub library_id: String,
}

impl Details for LibraryOverlap {
    const CODE: &'static str = "LIBRARY_OVERLAP";
}

/// `LIBRARY_NOT_FOUND`: the library's id or name, as asked.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryNotFound {
    pub id: String,
}

impl Details for LibraryNotFound {
    const CODE: &'static str = "LIBRARY_NOT_FOUND";
}

/// `LIBRARY_NAME_TAKEN`: the name another library has.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryNameTaken {
    pub name: String,
}

impl Details for LibraryNameTaken {
    const CODE: &'static str = "LIBRARY_NAME_TAKEN";
}

/// `CURSOR_INVALID`: what in the cursor does not belong to the query (`at`); none for a cursor the server never gave.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CursorInvalid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

impl Details for CursorInvalid {
    const CODE: &'static str = "CURSOR_INVALID";
}

/// `SEARCH_QUERY_INVALID`: the most terms and characters a query may have.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SearchQueryInvalid {
    pub max_terms: u64,
    pub max_chars: u64,
}

impl Details for SearchQueryInvalid {
    const CODE: &'static str = "SEARCH_QUERY_INVALID";
}

/// `LIBRARY_METADATA_ONLY`: the library catalogued from metadata only.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryMetadataOnly {
    pub id: String,
}

impl Details for LibraryMetadataOnly {
    const CODE: &'static str = "LIBRARY_METADATA_ONLY";
}

/// `NAME_COLLISION`: (a `library.status` warning) how many names fold into another's key.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NameCollision {
    pub count: u64,
}

impl Details for NameCollision {
    const CODE: &'static str = "NAME_COLLISION";
}

/// `LIBRARY_OFFLINE`: the library (`id`, or a file's `library`) and its offline `reason` (`null` when it has none), or a library job's root `state`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryOffline {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// A library job's root state (`fin-workers` `library/common.rs` `offline`): fin-library's
    /// `RootState`, tagged by `state` (`unreachable` with its `code`, `volumeChanged` with its
    /// `key`, `unmounted`, `empty`, `timeout`). Any JSON: fin-errors does not link fin-library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Value>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for LibraryOffline {
    const CODE: &'static str = "LIBRARY_OFFLINE";
}

/// `LIBRARY_PAUSED`: the paused library.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryPaused {
    pub id: String,
}

impl Details for LibraryPaused {
    const CODE: &'static str = "LIBRARY_PAUSED";
}

/// `LIBRARY_ROOT_UNREADABLE`: the root (`path`) and the I/O `code` (`TIMEOUT` past the probe's limit).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryRootUnreadable {
    pub code: String,
    pub path: String,
}

impl Details for LibraryRootUnreadable {
    const CODE: &'static str = "LIBRARY_ROOT_UNREADABLE";
}

/// `CATALOG_TOO_NEW`: the catalog extensions written by a newer build (`[{ext, version, …}]`); none as a `library.status` warning.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogTooNew {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<Value>,
}

impl Details for CatalogTooNew {
    const CODE: &'static str = "CATALOG_TOO_NEW";
}

/// `CATALOG_NOT_OPEN`: the library whose catalog is not open (a search's).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogNotOpen {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
}

impl Details for CatalogNotOpen {
    const CODE: &'static str = "CATALOG_NOT_OPEN";
}

/// `ROOT_UNMOUNTED`: (a `library.status` warning) the directory that is not mounted; none for the root.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RootUnmounted {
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

impl Details for RootUnmounted {
    const CODE: &'static str = "ROOT_UNMOUNTED";
}

/// `ROOT_VOLUME_CHANGED`: (a `library.status` warning) the directory on another volume; none for the root.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RootVolumeChanged {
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

impl Details for RootVolumeChanged {
    const CODE: &'static str = "ROOT_VOLUME_CHANGED";
}

/// `DIR_EMPTY_SUSPECT`: (a `library.status` warning) the directory that listed empty.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DirEmptySuspect {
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

impl Details for DirEmptySuspect {
    const CODE: &'static str = "DIR_EMPTY_SUSPECT";
}

/// `LIBRARY_ROOT_SUSPECT`: the library and the state its root probed as.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryRootSuspect {
    pub id: String,
    pub state: String,
}

impl Details for LibraryRootSuspect {
    const CODE: &'static str = "LIBRARY_ROOT_SUSPECT";
}

/// `ROOT_DROP_SUSPECT`: the files live before the listing and those it would mark gone; none as a warning.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RootDropSuspect {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gone: Option<u64>,
}

impl Details for RootDropSuspect {
    const CODE: &'static str = "ROOT_DROP_SUSPECT";
}

/// `CATALOG_ARGS_INVALID`: the argument a catalog thread refused.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogArgsInvalid {
    pub at: String,
}

impl Details for CatalogArgsInvalid {
    const CODE: &'static str = "CATALOG_ARGS_INVALID";
}

/// `CATALOG_ARG_NOT_CLONEABLE`: where in the arguments, and what is not plain data.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogArgNotCloneable {
    pub at: String,
    #[serde(rename = "type")]
    pub type_: String,
}

impl Details for CatalogArgNotCloneable {
    const CODE: &'static str = "CATALOG_ARG_NOT_CLONEABLE";
}

/// `CATALOG_EXTENSION_UNKNOWN`: the extension asked for.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogExtensionUnknown {
    pub ext: String,
}

impl Details for CatalogExtensionUnknown {
    const CODE: &'static str = "CATALOG_EXTENSION_UNKNOWN";
}

/// `CATALOG_OP_FAILED`: what failed in the thread (`cause`) and SQLite's primary code; none for an asynchronous call.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogOpFailed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sqlite: Option<u64>,
}

impl Details for CatalogOpFailed {
    const CODE: &'static str = "CATALOG_OP_FAILED";
}

/// `CATALOG_OP_UNKNOWN`: the method, or an extension's (`ext`) `query` or `op`, the thread does not have.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogOpUnknown {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
}

impl Details for CatalogOpUnknown {
    const CODE: &'static str = "CATALOG_OP_UNKNOWN";
}

/// `CATALOG_RESULT_NOT_CLONEABLE`: why the result is not plain data.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogResultNotCloneable {
    pub cause: String,
}

impl Details for CatalogResultNotCloneable {
    const CODE: &'static str = "CATALOG_RESULT_NOT_CLONEABLE";
}

/// `CATALOG_TEST_FAULT`: the transaction the test hook failed.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogTestFault {
    pub transaction: u64,
}

impl Details for CatalogTestFault {
    const CODE: &'static str = "CATALOG_TEST_FAULT";
}

/// `CATALOG_THREAD_EXITED`: the thread's exit code.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogThreadExited {
    pub exit_code: i64,
}

impl Details for CatalogThreadExited {
    const CODE: &'static str = "CATALOG_THREAD_EXITED";
}

/// `CATALOG_THREAD_FAILED`: the thread's error.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CatalogThreadFailed {
    pub cause: String,
}

impl Details for CatalogThreadFailed {
    const CODE: &'static str = "CATALOG_THREAD_FAILED";
}

/// `LIBRARY_BATCH_INVALID`: why the scan batch file is refused (`reason`), with the entry's `row`, the file's `line` and the schema problem `at`, or its `bytes`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibraryBatchInvalid {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

impl Details for LibraryBatchInvalid {
    const CODE: &'static str = "LIBRARY_BATCH_INVALID";
}
