//! The remote-ingest feature's error codes (plan 2026-11-28-remote-ingest, Task 1): the `ingest.*`
//! RPCs and the chunk route `PUT|HEAD /ingest/<sessionId>` (arch §20) send these. A session
//! belongs to one device: an unknown session, another device's and a token that does not hold
//! are the one `INGEST_NOT_FOUND` (HTTP 404), so nothing reveals another device's session.
//! The statuses the chunk route answers with are in `@finisher/contracts`'
//! `INGEST_ERROR_CODES` (`ingest.ts`), pinned to these classes by its own test. A new code is
//! never `Open`, so the ones with little to say name what the caller sent. `ASSET_TYPE_UNSUPPORTED`
//! (the first chunk's head is no media, image or other kind the probe takes) and
//! `PATH_NOT_ALLOWED` (a project folder outside the device's roots) are reused from their
//! features.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "ingest";

pub const CODES: &[Entry] = &[
    // A session the caller does not own or that does not exist, a chunk hash that did not hold,
    // an expired session: ask `ingest.begin` again.
    Entry::typed::<IngestNotFound>(F, Validation),
    Entry::typed::<IngestChunkHash>(F, Validation),
    Entry::typed::<IngestExpired>(F, Validation),
    // A chunk at the wrong offset (`expected`: the staged length), a whole file whose hash is not
    // the one declared at begin.
    Entry::typed::<IngestOffset>(F, Conflict),
    Entry::typed::<IngestHashMismatch>(F, Conflict),
    // Wait and retry: a chunk already in flight for the session, a project that is closed (its
    // sessions pause, owner question 8), a disk or count limit, too many open sessions.
    Entry::typed::<IngestBusy>(F, Unavailable),
    Entry::typed::<IngestPaused>(F, Unavailable),
    Entry::typed::<IngestQuota>(F, Unavailable),
    Entry::typed::<IngestTooMany>(F, Unavailable),
    // `sources/` is a link or no folder, the project folder left the device's roots or moved,
    // or the name cannot be placed (Decision 2).
    Entry::typed::<IngestPlaceRefused>(F, Denied),
];

/// `INGEST_NOT_FOUND`: the session the caller named (as sent, whatever the reason).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestNotFound {
    pub session: String,
    /// The job relays' keys (`job_codes.rs`): fin-probe, which a worker links, names this code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for IngestNotFound {
    const CODE: &'static str = "INGEST_NOT_FOUND";
}

/// `INGEST_CHUNK_HASH`: the chunk at `offset` did not hash to its `Ingest-Chunk-Hash`; nothing advanced.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestChunkHash {
    pub offset: u64,
}

impl Details for IngestChunkHash {
    const CODE: &'static str = "INGEST_CHUNK_HASH";
}

/// `INGEST_EXPIRED`: the session the caller named, ended by its idle or absolute expiry.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestExpired {
    pub session: String,
}

impl Details for IngestExpired {
    const CODE: &'static str = "INGEST_EXPIRED";
}

/// `INGEST_OFFSET`: the offset the session is at (`expected`); the client resumes from it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestOffset {
    pub expected: u64,
}

impl Details for IngestOffset {
    const CODE: &'static str = "INGEST_OFFSET";
}

/// `INGEST_HASH_MISMATCH`: the declared `blake3:` hash and the one the staged bytes have; the
/// session fails and its staging is deleted.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestHashMismatch {
    pub expected: String,
    pub actual: String,
    /// The job relays' keys (`job_codes.rs`): fin-probe, which a worker links, names this code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for IngestHashMismatch {
    const CODE: &'static str = "INGEST_HASH_MISMATCH";
}

/// `INGEST_BUSY`: another request for the session is still running (one at a time per session).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestBusy {
    pub session: String,
}

impl Details for IngestBusy {
    const CODE: &'static str = "INGEST_BUSY";
}

/// `INGEST_PAUSED`: the session's project is closed here; reopen it and the upload goes on.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestPaused {
    pub project_id: String,
}

impl Details for IngestPaused {
    const CODE: &'static str = "INGEST_PAUSED";
}

/// Which limit `INGEST_QUOTA` hit: `file`, `device` and `server` are byte caps (none are set by
/// default, owner decision 3: headroom only); `disk` is the free-space headroom of the staging
/// or the destination volume.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum IngestQuotaReason {
    File,
    Device,
    Server,
    Disk,
}

/// `INGEST_QUOTA`: the `limit` (bytes) and what the session `needed`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestQuota {
    pub reason: IngestQuotaReason,
    pub limit: u64,
    pub needed: u64,
}

impl Details for IngestQuota {
    const CODE: &'static str = "INGEST_QUOTA";
}

/// `INGEST_TOO_MANY`: open sessions at the `limit` (per device or per server).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestTooMany {
    pub limit: u64,
}

impl Details for IngestTooMany {
    const CODE: &'static str = "INGEST_TOO_MANY";
}

/// Why `INGEST_PLACE_REFUSED`: `symlink` (`sources` or an ancestor is a link, junction or
/// reparse point), `notAFolder` (`sources` is a file), `outsideRoot` (the project folder is
/// outside the device's roots), `rootMoved` (its identity changed since begin), `name` (the
/// name sanitises to nothing, or both content names are held by other bytes).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum IngestPlaceReason {
    Symlink,
    NotAFolder,
    OutsideRoot,
    RootMoved,
    Name,
}

/// `INGEST_PLACE_REFUSED`: why the staged file could not be placed beneath `sources/`. Its
/// literal stands in fin-probe, which the media worker links, so it declares the keys a job's
/// relays add (`job`, `asset`, `fix`; fin-errors' `job_codes` test).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IngestPlaceRefused {
    pub reason: IngestPlaceReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for IngestPlaceRefused {
    const CODE: &'static str = "INGEST_PLACE_REFUSED";
}
