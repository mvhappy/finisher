//! The JSON the engine (`fin-node`) sends to JavaScript that is not a `fin-core` type: events
//! and the set-aside answer of `tx.get`. fin-node serialises exactly these types, and the
//! schema export (`examples/export_schema.rs`) puts them in `@finisher/core-types`, so
//! `finisherd` and `@finisher/contracts` read generated types, never hand-written mirrors.

use std::collections::BTreeMap;

use fin_core::branch::BranchState;
use fin_core::rebase::placement::Placement;
use fin_core::{CommittedTx, Conflict, CoreError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ProjectStatus, ServedTx, StoreEvent};

/// One engine event (`Engine.onEvent`), tagged by `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[allow(
    clippy::large_enum_variant,
    reason = "Tx carries optional schema 9 members (seenRev, stack, subject); these values are built once and moved, so boxing buys nothing"
)]
pub enum EngineEvent {
    /// A record imported from the folder, as the follow stream serves it ([`ServedTx`]: a
    /// newer record's stored JSON, arch D39).
    Applied { tx: ServedTx },
    /// The status changed: [`ProjectStatusView`] (without `busy`).
    Status {
        #[schemars(with = "ProjectStatusView")]
        status: Value,
    },
    /// An import took `branch`'s revs from `from_rev` on out of its history: `quarantined`
    /// records were set aside (`own`: some were this server's) and the branch is at
    /// `generation` of database `incarnation` now.
    Rewound {
        branch: String,
        from_rev: u64,
        quarantined: u32,
        own: bool,
        generation: u64,
        incarnation: String,
    },
    /// The database was rebuilt: a new `incarnation`, and every rev read before may hold
    /// something else now.
    Rebuilt { incarnation: String },
    /// A background tick, backup or compaction failed (`fatal`: the engine is gone).
    Error {
        #[schemars(with = "CoreError")]
        error: Value,
        fatal: bool,
    },
    /// The first event after registration when the buffer overflowed: `dropped` events
    /// were lost.
    Lagged { dropped: u64 },
    /// The project file's `collect` flag changed (`default` or `never`).
    Collect { collect: crate::CollectPolicy },
    /// The subtree read-only state (`CHAIN_FORK`, `CONFLICT_COPY`) of `branches` changed:
    /// see `branches[].readOnly` in the status.
    ReadOnlyChanged { branches: Vec<String> },
}

impl EngineEvent {
    /// The event for `e`; `incarnation` is the database's (for `rewound`).
    pub fn from_store(e: &StoreEvent, incarnation: Option<&str>) -> EngineEvent {
        match e {
            StoreEvent::Applied(tx) => EngineEvent::Applied { tx: tx.clone() },
            StoreEvent::Status(status) => EngineEvent::Status {
                status: serde_json::to_value(status).unwrap_or(Value::Null),
            },
            StoreEvent::Rewound {
                branch,
                from_rev,
                quarantined,
                own,
                generation,
            } => EngineEvent::Rewound {
                branch: branch.clone(),
                from_rev: *from_rev,
                quarantined: *quarantined,
                own: *own,
                generation: *generation,
                incarnation: incarnation.unwrap_or_default().to_string(),
            },
            StoreEvent::Rebuilt { incarnation } => EngineEvent::Rebuilt {
                incarnation: incarnation.clone(),
            },
            StoreEvent::Collect(collect) => EngineEvent::Collect { collect: *collect },
            StoreEvent::ReadOnlyChanged { branches } => EngineEvent::ReadOnlyChanged {
                branches: branches.clone(),
            },
        }
    }
}

/// `tx.commit`'s answer as fin-node serves it: the [`CommittedTx`], and on a plan (`dryRun:
/// true`) whose txId is already committed `deduped: true`: the answer is that commit, not a
/// plan (the store notes [`crate::WriteOutcome::Deduped`]; spec 4 §4.9.7 question 10, #617).
/// Absent otherwise, so a commit's answer is the bare `CommittedTx`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommitAnswer {
    #[serde(flatten)]
    pub committed: CommittedTx,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deduped: bool,
    /// A committed tx with `seenRev` (arch D41, #634, the own-records rule): the largest rev `t`
    /// in `[seenRev, rev]` with no other author's record in `(seenRev, t]`, the rev the author's
    /// cursor may move to by the ack rule ([`crate::Store::take_seen_through`]), capped below
    /// the first rev rewound since `seenGeneration` (a cursor past that rewind would refuse the
    /// next write `HISTORY_REWOUND`). Absent for a plan, a refusal, a retry of a committed txId
    /// and a tx without `seenRev`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_through: Option<u64>,
}

/// A project's status as fin-node serves it (`status()`, `takeover()` and the `status` event:
/// `project.status`, `project.takeover`, `project.events`): the store's [`ProjectStatus`] with
/// the server's font summary merged in (`fonts`, and its warnings after the store's; 4C
/// Decision 34) and, from `status()` only, `busy`. fin-node merges the parts as JSON; this type
/// names the result for the schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStatusView {
    #[serde(flatten)]
    pub status: ProjectStatus,
    /// What the project's font pins lack on this server; absent until the server has read the
    /// project's pins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fonts: Option<FontsSummary>,
    /// `status()` only (absent elsewhere): the long call running now, `null` when none is. The
    /// rest is then the status cached after the last tick or long call.
    pub busy: Option<Busy>,
    /// `project.status` only (absent elsewhere; finisherd adds it): the automatic refreshes of a
    /// changed original committed since the project opened on this server, oldest first (the
    /// `system:refresh` records, 6E Task 29).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_refreshed: Option<Vec<Refreshed>>,
}

/// One automatic refresh in a status (`ProjectStatusView::auto_refreshed`): the asset, when it
/// was committed here, its record's txId and the branch id it was written on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Refreshed {
    pub asset: String,
    /// A timestamp (the output conventions, #571): `format: unix-ms`.
    #[schemars(extend("format" = "unix-ms"))]
    pub refreshed_at: i64,
    pub tx_id: String,
    pub branch: String,
}

/// The long call a status was answered during (`status()`'s `busy`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Busy {
    pub operation: String,
    /// Unix ms the call started.
    pub since_ms: i64,
}

/// A project's font summary (fin-node, 4C Decision 34): the pinned files missing on this
/// server, being fetched, and whose fetch failed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FontsSummary {
    pub missing: Vec<FontMissing>,
    pub fetching: Vec<FontFetching>,
    pub failed: Vec<FontFailed>,
}

/// A pinned font file not available: `key` (the face key), its `sha256` and why (`offline`,
/// `notInCatalog`, `notFetched`, `damaged`, `hashMismatch`, or an asset file's problem).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FontMissing {
    pub key: String,
    pub sha256: String,
    pub reason: String,
}

/// A pinned font file being fetched (queued: `bytes` 0): `bytes` of `total` so far.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FontFetching {
    pub key: String,
    pub sha256: String,
    pub bytes: u64,
    pub total: u64,
}

/// A pinned font file whose fetch failed, retried after `retry_at` (unix ms).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FontFailed {
    pub key: String,
    pub sha256: String,
    pub reason: String,
    /// A timestamp (the output conventions, #571): `format: unix-ms`.
    #[schemars(extend("format" = "unix-ms"))]
    pub retry_at: i64,
}

/// `tx.get` for a transaction that is not (or no longer) on its branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TxSetAside {
    pub set_aside: SetAside,
}

/// A record kept in quarantine ([`TxStatus::SetAside`](crate::TxStatus)). `reason`:
/// `SUPERSEDED`, `DIVERGED_TAIL`, `SALVAGED`, `MISSING_FROM_FOLDER`, `STALE_EPOCH`,
/// `MALFORMED`, `CONFLICT_COPY`, `ID_COLLISION`, `IMPORTED`; `origin`: `local`, `folder`,
/// `foreign`, `salvage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetAside {
    pub tx_id: String,
    pub branch: String,
    pub reason: String,
    pub origin: String,
}

/// A branch as listings show it ([`Store::branches`](crate::Store::branches), `branch.list`):
/// `display` is the reference that names it (its name, or `<name>#<id>` for an archived
/// branch or the second holder of a duplicate name); `head` its head seq (its fork seq until
/// its first record). `created_by` (`author` on the wire, #571: `createdBy` is an agent
/// session's creator object) is the author of the record that made it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchView {
    pub id: String,
    pub name: String,
    pub display: String,
    pub parent: Option<String>,
    pub fork_seq: u64,
    pub head: u64,
    pub state: BranchState,
    #[serde(rename = "author")]
    pub created_by: String,
}

/// The answer of [`Store::create_branch`](crate::Store::create_branch): the new branch and
/// its `branch` record on the parent. `dry_run`: planned and rolled back, nothing kept (a
/// retry of a committed create answers with that create, `dry_run` false). The new branch is
/// `branchInfo` on the wire (#571: `branch` names a branch by reference).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchCreated {
    #[serde(rename = "branchInfo")]
    pub branch: BranchView,
    pub record: CommittedTx,
    pub dry_run: bool,
}

/// The answer of a history operation ([`Store::undo`](crate::Store::undo),
/// [`Store::redo`](crate::Store::redo)): the records it committed, in order (or planned and
/// rolled back, `dry_run`; a retry of a committed operation answers with its records,
/// `dry_run` false), and what they act on: the units an undo undoes, the undo a redo
/// reverses, or the merge group a revert reverts. `no_op`: why a cherry-pick or revert
/// committed nothing (`ALREADY_PRESENT`: the target holds the record's origin root;
/// `ALREADY_REVERTED`: the merge group's effect is gone there); absent otherwise.
/// `origins`: the txIds the operation acted on, each with the records its `origin` chain
/// leads to (a copy of a copy), first seen first: an undo's units, a cherry-pick's origin, a
/// reverted group's records; empty (and omitted) for a redo and for nothing done (7A
/// Decision 27).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryResult {
    pub committed: Vec<CommittedTx>,
    pub undone: Vec<String>,
    pub dry_run: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_op: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub origins: Vec<String>,
    /// Where the record put each item back that a ripple restore or move placed (owner
    /// decision 2026-11-09; `fin_core::rebase::placement`): `clean`, or `relocated` with where
    /// and why. Always in the answer (the generated type marks it optional, as `origins`); a
    /// retry answers with what the record stored.
    #[serde(default)]
    pub placements: Vec<Placement>,
}

/// The answer of [`Store::merge`](crate::Store::merge): merge group `merge_id`'s records on
/// the target, in order (or planned and rolled back, `dry_run`); `merged`: the source txIds
/// they copy; `skipped`: the candidates that conflict and were left on the source (with
/// `skipConflicting`; they are offered again by the next merge); `excluded`: source records
/// never offered (`DROPPED`, `UNDOES_TARGET_RECORDS`); `not_included`: the origin roots of the
/// candidates the merge's `include` and `sourceUpTo` left on the source, oldest first (plan 5E
/// Decision 6; omitted when empty); `present`: the source txIds left out as already present
/// because the target's assets hold the values their `asset.hash` and `asset.update` ops set
/// (arch D40, #639; omitted when empty); `source_state`: the source branch's state after
/// the merge; `origins`: `merged` with the records their `origin` chains lead to (a copy of a
/// copy), first seen first (7A Decision 27). A retry of a committed merge answers from the
/// log: its records and their origins, `skipped`, `excluded`, `not_included` and `present` empty,
/// `dry_run` false.
/// Nothing left to merge is an empty answer, not an error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MergeReport {
    pub merge_id: String,
    // Stored records: the output conventions' stored boundary (#740).
    #[schemars(extend("x-stored" = true))]
    pub committed: Vec<CommittedTx>,
    pub merged: Vec<String>,
    pub skipped: Vec<Conflict>,
    pub excluded: Vec<Conflict>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_included: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub present: Vec<String>,
    pub source_state: BranchState,
    pub dry_run: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub origins: Vec<String>,
    /// As [`HistoryResult::placements`], each with its copy's txId, plus the `conflict`
    /// placements of skipped candidates (a retry answers with the copies' stored ones only, as
    /// its `skipped` is empty).
    #[serde(default)]
    pub placements: Vec<Placement>,
}

/// `history.log`: the branch's head rev and a window of its records, oldest first (review
/// batch L; `fin log` summarises them).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryLog {
    pub head: u64,
    /// The branch's generation, read with `head` (#688: `fin log` marks the read cursor at it).
    pub generation: crate::history::Generation,
    // As the log serves them ([`ServedTx`]: a newer record's stored JSON, arch D39); the
    // schema is `CommittedTx`'s.
    pub records: Vec<ServedTx>,
}

/// A branch head as a review plan saw it: the branch id, its head seq and the `txHash` of the
/// record there (absent at a root's start), so a rewind to the same seq is told apart (plan 5E
/// Decision 9); `generation`: the branch's generation, read in the plan's own transaction, so
/// a merge or drop of what the plan listed can pin it (`MergeReq`/`DropReq`
/// `sourceGeneration`, #355). Always set by `review_plan`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewHead {
    pub branch: String,
    pub seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// `branchGeneration` on the wire (#571: `generation` is a policy generation, a number).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "branchGeneration"
    )]
    pub generation: Option<crate::Generation>,
}

/// [`Store::review_plan`](crate::Store::review_plan)'s answer (plan 5E Decision 7): what a
/// merge of `source` into `target` would do at these heads, one entry per candidate and per
/// source record the target already holds, oldest first; `conflicts`: the candidates that
/// conflict (as a `skipConflicting` merge would skip them). At most
/// [`REVIEW_PLAN_MAX`](crate::REVIEW_PLAN_MAX) entries and conflicts, the oldest:
/// `truncated` when there were more.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewPlan {
    /// `sourceHead` and `targetHead` on the wire (#571: `source` and `target` name branches).
    #[serde(rename = "sourceHead")]
    pub source: ReviewHead,
    #[serde(rename = "targetHead")]
    pub target: ReviewHead,
    pub entries: Vec<fin_core::history::ReviewEntry>,
    pub conflicts: Vec<Conflict>,
    pub truncated: bool,
}

/// One group of quarantined records ([`Store::recover_groups`](crate::Store::recover_groups)).
///
/// - `id`: the first record's `txHash`, 12 hex digits (stable on every server);
/// - `records_branch`: the branch the records were on;
/// - `branch`, `fork_seq`, `fork_hash`: the fork `create` uses: an existing branch, the seq
///   and its record; or, with `fork_group`, the branch that group makes (`branch` its name,
///   `fork_hash` absent: its record is written then); none for a group that cannot be made
///   for want of a fork (`NO_COMMON_HISTORY`);
/// - `records` (`recordsTotal` on the wire), `reasons`: how many, and per quarantine reason;
///   `origin`: the first row's;
/// - `server` (`serverId` on the wire): the writer's server id (`unknown` when it cannot be
///   told);
/// - `first_committed_at`: unix ms; `name`: the branch `create` makes (empty for a group
///   that makes none: it has neither records with ops nor checkpoints, and its child groups
///   fork where it does);
/// - `children`: the groups forking from it, or made by its `branch` records;
/// - `recoverable`, `problems`: why `create` leaves it whole (fix each, or dismiss it);
/// - `notes`: rows `create` leaves in quarantine while making the rest (`NAME_TAKEN`,
///   `BRANCH_NOT_FOUND`, …; they come back as a group of their own), and copies whose source
///   is not here (`SOURCE_NOT_FOUND`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecoverGroup {
    pub id: String,
    pub records_branch: String,
    pub branch: String,
    pub fork_seq: u64,
    pub fork_hash: Option<String>,
    pub fork_group: Option<String>,
    #[serde(rename = "recordsTotal")]
    pub records: usize,
    pub reasons: BTreeMap<String, usize>,
    pub origin: String,
    #[serde(rename = "serverId")]
    pub server: String,
    /// Milliseconds since the Unix epoch (`fin`'s output conventions, #571).
    #[schemars(extend("format" = "unix-ms"))]
    pub first_committed_at: i64,
    pub name: String,
    pub children: Vec<String>,
    pub recoverable: bool,
    pub problems: Vec<Conflict>,
    pub notes: Vec<Conflict>,
}

/// A file `import_dir` did not read: its path and why (`not a segment: …`, `another
/// project`, `too large: …`, `unreadable: …`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SkippedFile {
    pub path: String,
    pub reason: String,
}

/// [`Store::recover`](crate::Store::recover)'s answer: the groups as found (before `create`),
/// the branches made and every record written (`branch` records on the parents, the copies,
/// checkpoints, `branchSet` records), in order, for publishing; `imported`: quarantine rows
/// `import_dir` added or made current again, and `skipped_files` the files it did not read;
/// `dismissed`: rows `dismiss` set aside from listing and counting; `manual`: the procedure
/// for a read-only state recovery cannot lift by itself (`CHAIN_FORK`, `CONFLICT_COPY`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecoverReport {
    pub groups: Vec<RecoverGroup>,
    pub created: Vec<BranchView>,
    pub committed: Vec<CommittedTx>,
    pub imported: usize,
    pub skipped_files: Vec<SkippedFile>,
    pub dismissed: usize,
    pub manual: Option<String>,
    pub dry_run: bool,
}

/// [`Store::drop`](crate::Store::drop)'s request (`history.drop`, plan 5E Decision 5).
///
/// - `tx_id`: the idempotency key, the `drop` record's txId;
/// - `author`: the record's author;
/// - `into`: the branch the rejection binds (a reference; the record is written there);
/// - `from`: the source branch (a reference; it may be archived);
/// - `drops`, `undrops`: origin-root txIds of records on `from`'s lineage after its common
///   point with `into`, at least one in all; sorted and deduplicated at write;
/// - `dry_run`: plan against the local database and keep nothing, on a follower too;
/// - `args_hash`: the command input's hash, stored on the record's intent; a retry of the
///   txId with another hash is `IDEM_KEY_REUSED`;
/// - `source_generation`: the generation of `from` the caller planned at (a review plan's
///   `source.generation`, #355): any rewind of `from` since is `HISTORY_REWOUND` and nothing is
///   written (`history::check` from `u64::MAX`). A retry of a written txId answers from the log
///   whatever it says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DropReq {
    pub tx_id: String,
    pub author: String,
    pub into: String,
    pub from: String,
    #[serde(default)]
    pub drops: Vec<String>,
    #[serde(default)]
    pub undrops: Vec<String>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_generation: Option<crate::Generation>,
}
