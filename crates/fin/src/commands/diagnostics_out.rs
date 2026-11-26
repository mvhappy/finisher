//! The `diagnostics` group's answers (arch D54 outputs, #325 Task 4c), as the server's
//! journal sends them: `fin-journal`'s `DiagnosticsReport`, `ConsentState`, `PurgeReport` and
//! `ExportPage` lines (`fin_core`'s `Envelope`), and `fin-store`'s `collect` answer. `fin` does
//! not depend on `fin-journal`, and `fin_core`'s envelope parts take unknown keys, so these
//! mirror them closed; the enums and id strings are `fin_core`'s own. `purge` and `consent`
//! are human-only (`HUMAN_ONLY` to `fin`): their types are what a person's call answers.

use std::collections::BTreeMap;

use fin_core::events::{
    ActorKind, Basis, BranchId, CollectPolicy, Hashed, IdRef, KindName, ProjectId, Purposes,
    Source, Ulid,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::registry_output::UnixMs;

/// `fin diagnostics show`: `DiagnosticsReport` (the consent, the journal's status flattened,
/// counts per kind and every known project's flag).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiagnosticsShowOutput {
    pub consent: ConsentState,
    /// `suspended` is an error (`JOURNAL_UNAVAILABLE`), never an answer.
    pub state: JournalState,
    /// Why the writer is suspended while the journal is off (`JOURNAL_UNWRITABLE`, …).
    #[serde(default)]
    pub code: Option<String>,
    pub files_total: u64,
    pub bytes: u64,
    pub blobs: u64,
    pub blob_bytes: u64,
    pub dropped_total: u64,
    pub skipped_unknown_project: u64,
    /// The oldest and newest entries' `ts`.
    #[serde(default)]
    pub oldest_at: Option<UnixMs>,
    #[serde(default)]
    pub newest_at: Option<UnixMs>,
    /// Entries stored per kind.
    pub by_kind: BTreeMap<String, u64>,
    /// Every known project's flag.
    pub by_project: BTreeMap<String, ProjectPolicy>,
}

/// The journal's state in an answer (`fin-journal`'s `JournalState` but `suspended`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum JournalState {
    Off,
    On,
}

/// A project's flag as the journal knows it (`fin-journal`'s `ProjectPolicy`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum ProjectPolicy {
    Default,
    Never,
    Unknown,
}

/// `fin diagnostics consent` (and `show`'s `consent`): `fin-journal`'s `ConsentState`, the
/// consent in force; `envPurposes` the purposes an environment override decides.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConsentState {
    pub diagnostics: ConsentSwitch,
    pub training: TrainingState,
    pub basis: Basis,
    pub rev: u64,
    pub env_purposes: Purposes,
    pub do_not_track: bool,
}

/// Diagnostics' switch (`fin-journal`'s `Switch`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum ConsentSwitch {
    On,
    Off,
}

/// Training's state (`fin-journal`'s `TrainingState`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum TrainingState {
    On,
    Off,
    Undecided,
}

/// `fin diagnostics purge`: the two stores' `PurgeReport`s summed, and each store's.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiagnosticsPurgeOutput {
    pub removed_total: u64,
    pub files_total: u64,
    pub blobs: u64,
    pub stores: PurgeStores,
}

/// Each store's part of a purge (a failed part is the purge's error, never an answer): the
/// agent traces and the diagnostics journal.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PurgeStores {
    pub agent_traces: PurgeReport,
    pub journal: PurgeReport,
}

/// What one store's purge removed (`fin-journal`'s `PurgeReport`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PurgeReport {
    pub removed_total: u64,
    pub files_total: u64,
    pub blobs: u64,
}

/// `fin diagnostics project`: the project and its flag now.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsProjectOutput {
    pub project_id: String,
    pub collect: CollectPolicy,
}

/// One line of `fin diagnostics export` (JSONL): one stored entry, `fin_core`'s `Envelope`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportLine {
    pub v: u16,
    pub id: Ulid,
    pub ts: u64,
    pub session: Ulid,
    pub source: Source,
    pub kind: KindName,
    pub kv: u16,
    pub consent: ConsentStamp,
    #[serde(default)]
    pub ctx: Option<EntryCtx>,
    /// The kind's payload (`Envelope.payload` is a `Value`, its schema `AnyPayload`'s), its
    /// content fields removed for `fin`: a stored type, typed by its reference (#740).
    #[schemars(
        schema_with = "crate::registry_output::stored_value::<fin_core::events::AnyPayload>"
    )]
    pub payload: Value,
}

/// The consent an entry was written under (`fin_core`'s `ConsentStamp`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsentStamp {
    pub rev: u64,
    pub purposes: Purposes,
    pub basis: Basis,
}

/// What an entry is about (`fin_core`'s `Ctx`); `fin` prints the stored `project` as
/// `projectId` (#571).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EntryCtx {
    #[serde(default)]
    pub project_id: Option<ProjectId>,
    #[serde(default)]
    pub branch: Option<BranchId>,
    #[serde(default)]
    pub tx_id: Option<IdRef>,
    #[serde(default)]
    pub author: Option<Hashed>,
    #[serde(default)]
    pub actor: Option<EntryActor>,
}

/// Who caused an entry (`fin_core`'s `Actor`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryActor {
    pub kind: ActorKind,
    #[serde(default)]
    pub session: Option<IdRef>,
    #[serde(default)]
    pub call: Option<IdRef>,
}
