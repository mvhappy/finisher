//! The details of the media feature's cache, mapped-file and fetch codes (#323 Task 4c), and of
//! `ASSET_CHANGED` and `MEDIA_BUSY`, which the probe's readers raise around a read (split from
//! `probe.rs` for the file-size limit; the relays it lists apply here too).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::ExportTemplatePick;
use crate::Details;

/// `ASSET_CHANGED` (6B-1 Task 11): the file of `asset` is not the content asked for. `reason`:
/// `fingerprint` (with the model's `expected` and the file's `actual` where the site has both),
/// `kind` (no longer media: its `kind`), `record` (the asset was edited while it was hashed) or
/// `changed` (reached through a link); the template gate names the `path` it probed and the
/// probe's `kind`. An export's preflight lists every changed asset as `assets` beside its other
/// `refusals` and `warnings`; a frame feed's job adds the `job`, a worker its `fix`; `asset.url`
/// sends the `asset` alone.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AssetChanged {
    /// Absent from `fin render --check`, which sends the first refusal's code with only the
    /// report (`refusals`, `warnings`, `lines`, `picked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<Vec<ChangedAsset>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// The preflight's refusals and warnings: whole errors, any code's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<super::ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<super::ReportError>>,
    /// `fin render --check`'s lines for every refusal and warning (`commands/render.rs` `checked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    /// The template `fin render --check` picked (`commands/render.rs` `checked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<ExportTemplatePick>,
}

impl Details for AssetChanged {
    const CODE: &'static str = "ASSET_CHANGED";
}

/// One changed asset of an export's preflight (`ASSET_CHANGED.assets`): with the automatic
/// refresh (6E Task 27), whether it refreshes on its own.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ChangedAsset {
    pub asset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refreshable: Option<Refreshable>,
}

/// Whether a changed original refreshes on its own (`auto`), once a person confirms it
/// (`confirm`, `fin asset refresh`) or not at all (`no`: the new file is not one `asset.update`
/// takes).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Refreshable {
    Auto,
    Confirm,
    No,
}

/// `MEDIA_BUSY` (audit-p review S3, #218), retryable, after `waitedMs`. `fin-probe`: no
/// container-parse permit freed (`permits`, the count of `stalled` holders). `finisherd`'s
/// limiter for originals: a call on a stalled volume or under a mount where one is stuck
/// (`reason: stalled`, `path`, `mount`), or no place in its `budget` in time (`reason: busy`,
/// `path` unless the call was anonymous). A client is never sent `path` or `mount`
/// (`forClient`; `scrubPath`, which names the `asset`). Relayed as the module docs say.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MediaBusy {
    pub waited_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permits: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stalled: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mount: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for MediaBusy {
    const CODE: &'static str = "MEDIA_BUSY";
}

/// `CACHE_IO` (6B-1 plan Decision 12): the media or the analysis (`cache: analysis`) cache could
/// not take or keep an entry: its volume is full (`reason: full`, `freeBytes`, `neededBytes`),
/// its directory or index failed (`reason: io | index`), or it did not open. A frame feed's job
/// adds the `job`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CacheIo {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for CacheIo {
    const CODE: &'static str = "CACHE_IO";
}

/// `PROXY_UNAVAILABLE` (6B-1 Task 14): the `tier` proxy of `asset` is being made, by `job` when
/// the caller may see it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProxyUnavailable {
    pub asset: String,
    pub tier: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ProxyUnavailable {
    const CODE: &'static str = "PROXY_UNAVAILABLE";
}

/// `SHM_REFUSED` (sub-project 6 spec §17): a job's mapped or staged `file` failed `fin-shm`'s
/// checks; `reason`: `link`, `hardLinked`, `notRegular`, `overCap`, `sizeMismatch`, `truncated`,
/// `changed`, `exists`, `cancelled`, `io` (with the OS error as `cause`) …. A staged matte chunk
/// names its `producer` (or null), `media.matte.encode` a chunk's `size` and the `cap`. A job's
/// commit names the file relative to the job; a worker adds its `fix`, a frame feed's job the
/// `job`. `cleanup: "failed"` says something the refused commit made could not be removed and
/// may remain (a confined export commit, #1057).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ShmRefused {
    pub file: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleanup: Option<String>,
}

impl Details for ShmRefused {
    const CODE: &'static str = "SHM_REFUSED";
}

/// What a browser preview's media fetch asked for: a cache entry's `key` and `file`, or an
/// asset's original (`projectId`, `asset`, `branch`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FetchTarget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// `MEDIA_FETCH_FAILED`: the browser preview's fetch of `target` got HTTP `status` (neither 200
/// nor 206).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MediaFetchFailed {
    pub status: u64,
    pub target: FetchTarget,
}

impl Details for MediaFetchFailed {
    const CODE: &'static str = "MEDIA_FETCH_FAILED";
}
