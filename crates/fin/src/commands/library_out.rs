//! The `library` group's answers (arch D54 outputs, #325 Task 4c): the server's `library.*`
//! answers as [`super::run`] and [`super::search::run`] pass them on unchanged
//! (`@finisher/contracts`, `library.ts`). A library is [`LibraryView`], `LibraryViewSchema`; a
//! scan names its job by id with its state (#571 item 4). A file's `probe` is fin-probe's
//! `Probe` as stored, a stored type its schema names (`fin` does not depend on fin-probe, #740).

use std::collections::BTreeMap;

use crate::registry_output::UnixMs;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::commands::job::out::JobState;

/// `fin library ls`: the libraries this principal reaches (`LibraryListSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LsOutput {
    pub libraries: Vec<LibraryView>,
}

/// `fin library status`: the library, its queued or running scans, per-stage counts and its
/// watch (`LibraryStatusSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatusOutput {
    /// The library's view (`libraryView`, #571: `library` names a library by id).
    pub library_view: LibraryView,
    /// The ids of the library's scan jobs queued or running.
    pub jobs: Vec<String>,
    pub stages: Vec<StageCount>,
    /// Optional in the contract; the server sends it every time.
    #[serde(default)]
    pub watch: Option<WatchState>,
    #[serde(default)]
    pub watch_reason: Option<String>,
    /// Polls that found nothing.
    pub no_change_polls: u64,
    /// Held by an open project, a watch stream or a recent request.
    pub in_use: bool,
}

/// `fin library scan`: the scan's job by its id and its state, queued (`LibraryScanSuccess`;
/// `fin wait <job>` waits, `fin job show <job>` shows it).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScanOutput {
    pub job: String,
    pub state: JobState,
}

/// `fin library files`: one folder (`folder`), its subfolders and files; `next` is the next page's
/// cursor (`LibraryFilesSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FilesOutput {
    pub folder: LibraryDir,
    pub dirs: Vec<LibraryDir>,
    pub files: Vec<LibraryFile>,
    #[serde(default)]
    pub next: Option<String>,
    /// The freshness pass of a network or sync library ran out of time.
    pub stale: bool,
    pub offline: bool,
    #[serde(default)]
    pub last_poll_at: Option<UnixMs>,
}

/// `fin library show`: one file and its stage rows (`LibraryFileSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowOutput {
    pub file: LibraryFile,
    /// Empty when several catalog rows share the path (one asked for by id).
    pub stages: Vec<FileStage>,
}

/// `fin search` and `fin library search`: the ranked hits; `next` is the next page's cursor
/// (`LibrarySearchSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchOutput {
    pub hits: Vec<SearchHit>,
    #[serde(default)]
    pub next: Option<String>,
    /// More than 2,000 files matched: only the best 2,000 can be paged.
    pub truncated: bool,
    pub stale: bool,
    #[serde(default)]
    pub last_poll_at: Option<UnixMs>,
}

/// `fin library set`: the library after the change (`LibrarySetSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetOutput {
    /// The library's view (`libraryView`, #571).
    pub library_view: LibraryView,
    /// How many nested mount points an `acceptUnmounted` forgot: human-only, so never in an
    /// answer to `fin`.
    #[serde(default)]
    pub unmounted: Option<u64>,
}

/// A library as the server shows it (`LibraryViewSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryView {
    pub id: String,
    pub name: String,
    /// The root's path on this server; `aliases`, the paths other machines know it by.
    pub root_path: String,
    pub aliases: Vec<String>,
    pub storage: Storage,
    #[serde(default)]
    pub provider: Option<String>,
    pub state: LibraryState,
    #[serde(default)]
    pub offline_reason: Option<String>,
    /// Absent: every file is indexed.
    #[serde(default)]
    pub include: Option<Vec<String>>,
    pub exclude: Vec<String>,
    /// The kinds a library probes; `["*"]` is every kind.
    pub kinds: Vec<String>,
    pub scan: ScanSettings,
    pub hydrate: bool,
    #[serde(default)]
    pub bandwidth_mi_bs: Option<f64>,
    pub stages: Vec<String>,
    /// Files per state.
    pub counts: BTreeMap<String, u64>,
    #[serde(default)]
    pub last_scan: Option<LastScan>,
    #[serde(default)]
    pub last_poll_at: Option<UnixMs>,
    pub warnings: Vec<LibraryWarning>,
    /// Milliseconds since the Unix epoch, as every time here.
    pub created_at: UnixMs,
}

/// Where a library's root lives (`LIBRARY_STORAGES`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Storage {
    Local,
    Network,
    Sync,
}

/// A library's state (`LIBRARY_STATES`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum LibraryState {
    Online,
    Offline,
    Scanning,
    Paused,
}

/// How often a library is polled and scanned in full (`ScanSettingsSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScanSettings {
    pub poll: Poll,
    pub full_scan: FullSchedule,
}

/// `{kind: "demand"}` (polled on demand) or `{kind: "interval", seconds}`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Poll {
    Demand,
    Interval { seconds: u64 },
}

/// How often a library is scanned in full.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum FullSchedule {
    Daily,
    Weekly,
    Manual,
}

/// The library's last scan this run of the server.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LastScan {
    pub ended_at: UnixMs,
    pub mode: ScanMode,
    pub outcome: String,
    #[serde(default)]
    pub code: Option<String>,
}

/// A scan's mode.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum ScanMode {
    Full,
    Dirs,
    Poll,
}

/// A library's warning in the one warning shape (#571): `ROOT_UNMOUNTED {dir}`,
/// `DIR_EMPTY_SUSPECT {dir}`, `NAME_COLLISION {count}`, `WATCH_DEGRADED`, `STAGE_HELD {stage, reason}`, ….
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LibraryWarning {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub details: Option<LibraryWarningDetails>,
}

/// A library warning's details: the directory it names, how many names collide, or the stage
/// held and why (`STAGE_HELD {stage, reason}`; `reason` an open string, `needsPerson` today).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LibraryWarningDetails {
    #[serde(default)]
    pub dir: Option<String>,
    #[serde(default)]
    pub count: Option<u64>,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// One stage at one version: its files per state (`StageCountSchema`; `skippedTotal`: files it
/// does not apply to).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StageCount {
    pub stage: String,
    pub version: String,
    pub done_total: u64,
    pub queued_total: u64,
    pub failed_total: u64,
    pub stale_total: u64,
    pub skipped_total: u64,
}

/// A library's file watch.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum WatchState {
    Ok,
    Degraded,
    None,
}

/// A catalogued folder (`LibraryDirSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryDir {
    pub dir_id: u64,
    pub name: String,
    /// The path below the root (`""` for the root).
    pub display: String,
    pub state: DirState,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub code: Option<String>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub placeholder: Option<String>,
    pub collision: bool,
}

/// A catalogued file (`LibraryFileSchema`): absent values are `null`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryFile {
    /// `fileId` wherever a library file is named (#571 item 24).
    pub file_id: u64,
    pub dir_id: u64,
    /// The name in NFC.
    pub name: String,
    /// The path below the root in NFC, `/`-separated.
    pub display: String,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub ext: Option<String>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub kind: Option<String>,
    pub size: u64,
    /// Nanoseconds since the Unix epoch, as text.
    pub mtime_ns: String,
    pub state: FileState,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub code: Option<String>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub placeholder: Option<String>,
    /// `fp1:…`, once probed.
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub fp: Option<String>,
    /// `blake3:…`, once hashed on demand.
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub full_hash: Option<String>,
    /// fin-probe's `Probe` as stored, with the row's `kind`, `fingerprint` and `size` put back;
    /// `null` until probed: a stored type (#740).
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, schema_with = "crate::registry_output::stored_probe_or_null")]
    pub probe: Option<crate::registry_output::Object>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub probe_version: Option<u32>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub duration_ms: Option<u64>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub width: Option<u32>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub height: Option<u32>,
    /// Another file's name folds to the same key here (`NAME_COLLISION`).
    pub collision: bool,
    pub hardlink: bool,
    pub first_seen: u64,
    pub last_seen: u64,
    pub last_change: u64,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub missing_since: Option<u64>,
}

/// A catalogued folder's state (`DIR_STATES`, #571 item 24).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum DirState {
    Present,
    Missing,
    CloudOnly,
    Unreadable,
    Offline,
    Excluded,
}

/// A catalogued file's state (`FILE_STATES`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum FileState {
    Present,
    Missing,
    CloudOnly,
    Unreadable,
    ProbeFailed,
    Skipped,
    Offline,
}

/// One stage's row for a file: the catalog's `stages` columns (`LibraryFileSuccess.stages` is
/// `Schema.Unknown`; the reader's query selects these).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileStage {
    pub stage: String,
    pub version: String,
    pub state: String,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub code: Option<String>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub job_id: Option<String>,
    pub attempts: u32,
    pub updated_at: UnixMs,
}

/// A search hit (`SearchHitSchema`): absent values are left out.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchHit {
    /// The library's id.
    pub library_id: String,
    pub file_id: u64,
    pub rel_key: String,
    pub display: String,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub kind: Option<String>,
    pub size: u64,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub duration_ms: Option<u64>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub width: Option<u32>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub height: Option<u32>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub fp: Option<String>,
    pub state: FileState,
    pub collision: bool,
    /// bm25, lower is better; 0 without query terms.
    pub score: f64,
    /// The library is offline, or the file is.
    pub offline: bool,
}
