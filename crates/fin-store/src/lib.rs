//! Finisher's local store: one SQLite op log per project at
//! `<server-data>/projects/<id>/project.fdb`, with rebase-on-commit (spec §6.1, D27).
//!
//! The project folder holds `finisher.project.json` ([`ProjectFile`]) and `.finisher/`: the
//! lease (one writer per folder), and under `segments/` the write-once export of the
//! committed records; the live database never lives there. [`Store::open`] acquires the lease
//! when it can and imports what other servers exported before it returns; [`Store::tick`]
//! then follows the folder, exports, and retries or re-checks the lease. One `Store` is the
//! single writer for its project database.

mod backup;
mod basis;
mod branch;
pub mod chain;
mod collect;
mod commit;
mod compact;
pub mod conflict_names;
mod copies;
mod counters;
mod create;
mod db;
mod dblock;
mod derived;
pub mod devices;
mod diffs;
mod drops_index;
mod export;
pub mod file_refs;
pub mod folder;
pub mod fsio;
mod guard;
mod heads;
mod history;
mod history_ops;
pub mod identity;
mod import;
pub mod lease;
mod link_records;
mod localdate;
pub mod locality;
mod migrations;
pub mod names;
mod newer;
mod open;
pub mod orphans;
mod partial;
mod patches_at;
mod paths;
mod placed_mattes;
mod present_marks;
mod project_at;
pub mod project_file;
mod rebuild;
mod recover;
mod reserved;
pub mod scan;
mod scope;
pub mod segment;
mod served;
pub mod server_id;
pub mod snapfile;
mod status;
pub mod storage_kind;
mod store_debug;
mod tick;
mod verify;
pub mod wire;
mod write;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use fin_core::{CommittedTx, CoreError, Project};
pub(crate) use heads::{Head, refresh};
use serde_json::json;

pub use backup::{BackupCancel, BackupOutcome, DailyBackup};
pub use branch::create::{At, BranchCreate, BranchSet};
pub use collect::{CollectPolicy, policy_of};
pub use commit::{CommitOpts, head_moved};
#[cfg(any(test, feature = "test-hooks"))]
pub use compact::CompactFail;
pub use compact::{
    CompactReport, CompactionStatus, PendingCompaction, TRIGGER as COMPACT_TRIGGER,
    grace as compaction_grace,
};
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use copies::mount_root_for_test as copies_mount_root_for_test;
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use copies::unmount_for_test as copies_unmount_for_test;
pub use create::validate_name;
#[cfg(any(test, feature = "test-hooks"))]
pub use create::{
    crash_next_create_after_db_rename_for_test, creator_lease_wait_for_test,
    delay_next_create_start_for_test, fail_next_create_marker_for_test,
};
pub use db::{SNAPSHOT_EVERY, replay_record};
#[cfg(any(test, feature = "test-hooks"))]
pub use db::{replays_for_test, snapshot_reads_for_test};
pub use export::ExportReport;
#[cfg(any(test, feature = "test-hooks"))]
pub use export::FailPoint;
pub use fin_core::upgrade::served_project;
pub use guard::{WriteGuard, credential_ended, end_credential, live_credential};
#[cfg(any(test, feature = "test-hooks"))]
pub use heads::cold_heads_for_test;
pub use history::Generation;
pub use history_ops::checkpoint::CheckpointReq;
pub use history_ops::drop_many::{DropManyReport, DropManyReq, MAX_DROP_GROUP_IDS};
pub use history_ops::merge::MergeReq;
pub use history_ops::pick::{CherryPickReq, RevertReq};
pub use history_ops::review_plan::REVIEW_PLAN_MAX;
pub use history_ops::undo::HistoryReq;
pub use import::{ForeignFile, ImportReport, ReadOnlyReason, Rewind};
#[cfg(any(test, feature = "test-hooks"))]
pub use migrations::fail_next_migration_step;
pub use migrations::{APPLICATION_ID, DB_VERSION};
pub use open::OpenOptions;
pub use paths::{PROJECT_FILE, db_path, project_file, server_data_dir};
pub use project_file::{Genesis, ProjectFile, read_project_file};
pub use rebuild::{
    Built as SeedRebuildBuilt, RebuildCancel, RebuildReport, SeedRebuild, SeedRebuildOutcome,
    rebuild_project,
};
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use rebuild::{fail_next_rebuild_reconnect_for_test, fail_next_rebuild_swap_for_test};
pub use recover::{RecoverReq, RecoverSel};
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use reserved::fail_link_checks_for_test;
pub use scope::BranchReadOnly;
pub use served::ServedTx;
pub use server_id::{ServerIdentity, server_id, server_identity};
pub use status::{
    BranchStatus, INCOMPLETE_POLLS, ProjectStatus, QuarantineSummary, ReadOnly, StoreEvent, Warning,
};
#[cfg(any(test, feature = "test-hooks"))]
pub use tick::hooks::{TickHooks, TickPoint};
pub use tick::{DueWork, StoreAccess, TickOptions, TickReport};
pub use verify::{Check, VerifyReport};
pub use wire::{
    BranchCreated, BranchView, Busy, CommitAnswer, DropReq, EngineEvent, FontFailed, FontFetching,
    FontMissing, FontsSummary, HistoryLog, HistoryResult, MergeReport, ProjectStatusView,
    RecoverGroup, RecoverReport, ReviewHead, ReviewPlan, SetAside, SkippedFile, TxSetAside,
};
pub use write::WriteOutcome;

/// Wall-clock unix ms, for the device warnings' 24 h window.
pub(crate) fn devices_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The root branch, which every project has.
pub const MAIN: &str = fin_core::branch::MAIN;

/// A store failure. Converts to the one `CoreError` shape: `PROJECT_EXISTS`,
/// `PROJECT_NOT_FOUND`, `PROJECT_INVALID`, `PROJECT_DB_MISSING`, `PROJECT_DB_MISMATCH`,
/// `BRANCH_NOT_FOUND`, `BASE_REV_AHEAD`, `DB_TOO_NEW`, `NOT_A_PROJECT_DB`, `PROJECT_COPY`,
/// `PROJECT_READ_ONLY`, `LEASE_TAKEOVER_REFUSED`, `PROJECT_DIR_UNWRITABLE` (the user's project
/// folder), `IO_ERROR` (server data), `DB_ERROR`, or a `fin-core` code
/// (`CONFLICT`, validation codes) passed through.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("stored data does not decode: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl StoreError {
    pub fn code(&self) -> &str {
        match self {
            StoreError::Core(e) => &e.code,
            StoreError::Db(_) | StoreError::Json(_) => "DB_ERROR",
            StoreError::Io { .. } => "IO_ERROR",
        }
    }

    pub(crate) fn io(path: &Path) -> impl FnOnce(std::io::Error) -> StoreError + '_ {
        move |source| StoreError::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

impl From<StoreError> for CoreError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Core(e) => e,
            StoreError::Db(e) => CoreError::new("DB_ERROR", e.to_string()),
            StoreError::Json(e) => {
                CoreError::new("DB_ERROR", format!("stored data does not decode: {e}"))
            }
            StoreError::Io { path, source } => CoreError::new("IO_ERROR", source.to_string())
                .with_details(json!({ "path": path.to_string_lossy() })),
        }
    }
}

/// A failure writing into the user's project folder (as opposed to server data): the caller chose
/// the folder, so it is a fixable input error, not an internal one.
pub(crate) fn unwritable(path: &Path) -> impl FnOnce(std::io::Error) -> StoreError + '_ {
    move |source| {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        CoreError::new(
            "PROJECT_DIR_UNWRITABLE",
            format!("cannot write {}: {source}", path.display()),
        )
        .with_details(json!({ "path": path.to_string_lossy(), "reason": source.to_string() }))
        .with_fix("choose a writable folder for the project")
        .into()
    }
}

/// What became of a `txId` ([`Store::tx_status`]).
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "Tx carries optional schema 9 members (seenRev, stack, subject); these values are built once and moved, so boxing buys nothing"
)]
pub enum TxStatus {
    /// On its branch's history, as `tx.get` serves it ([`ServedTx`]: a newer record's stored
    /// JSON).
    Committed(ServedTx),
    /// Set aside in quarantine (`reason`: `SUPERSEDED` for an applied record whose line lost
    /// to a newer lease epoch, `DIVERGED_TAIL`, `STALE_EPOCH`, `MALFORMED`, `CONFLICT_COPY`;
    /// `origin`: `local`, `folder`, `foreign`). Its bytes are kept.
    SetAside {
        branch: String,
        reason: String,
        origin: String,
    },
    /// Not known here.
    Unknown,
}

/// The op log of one project. Not `Sync`; callers serialise access (one writer per project).
pub struct Store {
    conn: rusqlite::Connection,
    project_id: String,
    db_path: PathBuf,
    /// The user's project folder, which receives the export.
    project_dir: PathBuf,
    /// Its files (arch D55): every read, write and listing of the project folder.
    folder: std::sync::Arc<dyn folder::SegmentStore>,
    /// This server's id ([`server_id()`]), the `writerId` of exported segments.
    server_id: String,
    /// Why this server's id was renewed at open (its server data is a clone).
    identity_note: Option<String>,
    export: export::ExportState,
    import: import::ImportState,
    storage_warning: Option<String>,
    /// What the mount table says about the project folder's mount (`storage_kind::mount_facts`).
    mount: storage_kind::MountFacts,
    /// The lease as this store drives it: acquisition, re-checks, the ordering rule.
    ctl: tick::LeaseCtl,
    /// What the last import passes found, for status.
    follow: status::Follow,
    /// `finisher.project.json` needs a newer Finisher (`NEWER_FORMAT`).
    file_newer: bool,
    /// `finisher.project.json` is in an older layout (`OLD_LAYOUT`, `crate::newer`).
    file_old: bool,
    /// The project file has no `replicaOf`: this folder is `main`'s home (spec 4 §4.9.4).
    home: bool,
    /// The detected kind the holder writes into the project file's `storage`: a sync kind the
    /// file does not record yet (`storage_kind::sync_marker`, D1, SYNC-4), or the detected kind
    /// where the file has no `storage`. Never the override.
    sync_marker: Option<storage_kind::StorageKind>,
    /// Its `collect` flag as last read (`collect.rs`).
    collect: collect::CollectPolicy,
    /// Branch heads, cached. Another `Store` (or process) on the same database may commit, so
    /// every read and commit first checks the newest rev in the database and catches up.
    heads: RefCell<HashMap<String, Head>>,
    /// The rebuild this store's open (or `Store::rebuild`) ran.
    rebuilt: Option<rebuild::RebuildReport>,
    /// The local date of the last daily backup taken or found, or `(date, ms)` of the last
    /// failed attempt (retried after [`tick::BACKUP_RETRY_MS`]).
    daily: tick::DailyState,
    /// Heavy work a tick left to `run_due_backup` / `run_due_compaction_step_phased`.
    due: tick::DueWork,
    /// The shared `db.lock` this store holds while it has the database open (`dblock`).
    db_lock: Option<std::fs::File>,
    /// Damaged folder files and since when they look unchanged (verify's 60 s rule).
    damage: RefCell<verify::DamageSeen>,
    /// Compaction manifests seen and their grace periods.
    compact: compact::CompactState,
    /// The last quarantine summary and the database version it was read at (status polls).
    quarantine_seen: RefCell<Option<((i64, u64), QuarantineSummary)>>,
    /// The last pages' end states, where the next pages start (`patches_at`, #366).
    patch_ends: RefCell<patches_at::PageEnds>,
    /// What writes check caption overflow with ([`OpenOptions::measurer`]).
    measurer: Option<std::sync::Arc<dyn fin_core::layout::TextMeasurer>>,
    /// What the last write did ([`Store::take_write_outcome`]).
    write_outcome: Option<WriteOutcome>,
    /// The last committed write's `seenThrough` ([`Store::take_seen_through`]).
    seen_through: Option<u64>,
    /// The id namespace this device claimed, once a real write needed it ([`devices`]).
    namespace: Option<devices::Namespace>,
    /// What writes check their target branch against ([`Store::with_guard`]).
    guard: WriteGuard,
    /// What history writes do with an item whose neighbours are both gone
    /// ([`Store::with_when_lost`]).
    when_lost: fin_core::rebase::placement::WhenLost,
    /// The phased tick's state: one tick at a time, and what its unlocked I/O revalidates.
    phase: tick::Phase,
    #[cfg(any(test, feature = "test-hooks"))]
    fail_after_apply: bool,
    /// Test hook ([`Store::before_next_commit_for_test`]).
    #[cfg(any(test, feature = "test-hooks"))]
    before_commit: Option<Box<dyn FnOnce() + Send>>,
}

impl Store {
    /// What later writes check caption overflow with (plan 4C Task 20): edits, stale commits,
    /// undo, redo, merge, cherry-pick, revert and recovery re-runs. `None` measures nothing;
    /// replay (import, rebuild, open) never measures.
    pub fn set_measurer(&mut self, m: Option<std::sync::Arc<dyn fin_core::layout::TextMeasurer>>) {
        self.measurer = m;
    }

    /// The storage kind in use: the project's `storageOverride`, else detected at open.
    pub fn storage_kind(&self) -> storage_kind::StorageKind {
        self.import.kind
    }

    /// Why a `storageOverride` in the project file was ignored, if it was.
    pub fn storage_warning(&self) -> Option<&str> {
        self.storage_warning.as_deref()
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    /// Path of the live database.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// The project folder.
    pub fn project_dir(&self) -> &Path {
        &self.project_dir
    }

    /// The project folder's files ([`folder::SegmentStore`]).
    pub fn folder(&self) -> &std::sync::Arc<dyn folder::SegmentStore> {
        &self.folder
    }

    /// This server's id, the `writerId` of the segments it exports.
    pub fn server_id(&self) -> &str {
        &self.server_id
    }

    /// This device's current id namespace `(n, tag)` (spec 4 §4.9.1), once this store has
    /// claimed it or `meta` caches it; `None` before the first write.
    pub fn namespace(&self) -> Option<(u32, String)> {
        self.namespace
            .clone()
            .or_else(|| devices::cached(&self.conn, &self.project_id, &self.server_id))
            .map(|ns| (ns.n, ns.tag))
    }

    /// Who this store is as a device ([`devices`]).
    /// This server's device hash in the project (`devices::device_hash`): its writer id in
    /// the folder (spec 4 §4.9.2 "Privacy").
    pub(crate) fn device_hash(&self) -> String {
        devices::device_hash(&self.project_id, &self.server_id)
    }

    pub(crate) fn device(&self) -> devices::Device<'_> {
        devices::Device {
            folder: self.folder.as_ref(),
            project_id: &self.project_id,
            server_id: &self.server_id,
            now: devices_now(),
            server_data: self
                .db_path
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
                .unwrap_or(&self.db_path),
        }
    }

    /// The id a branch reference names ([`Store::resolve_branch`]), else `r` itself (for
    /// reads that answer a default for an unknown branch).
    fn branch_or_raw(&self, r: &str) -> String {
        self.resolve_branch(r).unwrap_or_else(|_| r.to_string())
    }

    /// The head revision of `branch` (a branch reference: an id, an active name or
    /// `<name>#<id>`; 0 for a branch that does not exist). Catches up with commits made
    /// through another `Store`; if the database cannot be read, the cached head is returned.
    pub fn head(&self, branch: &str) -> u64 {
        self.head_of(&self.branch_or_raw(branch))
    }

    /// [`Store::head`] of a branch id.
    pub(crate) fn head_of(&self, id: &str) -> u64 {
        let mut heads = self.heads.borrow_mut();
        let _ = refresh(&self.conn, &mut heads, id);
        heads.get(id).map_or(0, |h| h.rev)
    }

    /// The head revision of `branch` (a reference) and the project at it.
    pub fn snapshot(&self, branch: &str) -> Result<(u64, Project), StoreError> {
        let id = self.resolve_branch(branch)?;
        let mut heads = self.heads.borrow_mut();
        refresh(&self.conn, &mut heads, &id)?;
        let head = heads.get(&id).ok_or_else(|| branch_not_found(branch))?;
        Ok((head.rev, head.project.clone()))
    }

    /// Committed txs on `branch` (a reference) with `rev > after`, in rev order. Below the
    /// branch's fork they are its ancestors' (each `tx.branch` names the branch that holds
    /// it).
    pub fn ops_since(&self, branch: &str, after: u64) -> Result<Vec<CommittedTx>, StoreError> {
        let id = self.resolve_branch(branch)?;
        if db::latest_rev(&self.conn, &id)?.is_none() {
            return Err(branch_not_found(branch).into());
        }
        branch::lineage::records_since(&self.conn, &id, after)
    }

    /// `history.log` (review batch L): the branch head and its last `limit` committed txs below
    /// rev `before` (default: through the head), oldest first; below the fork they are its
    /// ancestors' (each `tx.branch` names the branch that holds it).
    pub fn log(
        &self,
        branch: &str,
        before: Option<u64>,
        limit: u64,
    ) -> Result<HistoryLog, StoreError> {
        let id = self.resolve_branch(branch)?;
        if db::latest_rev(&self.conn, &id)?.is_none() {
            return Err(branch_not_found(branch).into());
        }
        let head = self.head_of(&id);
        let through = before.map_or(head, |b| b.saturating_sub(1).min(head));
        let after = through.saturating_sub(limit);
        let records = branch::lineage::records_between(&self.conn, &id, after, through)?;
        Ok(HistoryLog { head, records })
    }

    /// Committed txs on `branch` with `rev > after`, with the branch's generation, read
    /// together: a caller that later commits with [`Store::commit_at_generation`] passes it.
    /// As the op stream serves them ([`ServedTx`]: a newer record's stored JSON).
    pub fn ops_since_at(
        &self,
        branch: &str,
        after: u64,
    ) -> Result<(Generation, Vec<ServedTx>), StoreError> {
        let txn = self.conn.unchecked_transaction()?;
        let id = self.resolve_branch(branch)?;
        if db::latest_rev(&self.conn, &id)?.is_none() {
            return Err(branch_not_found(branch).into());
        }
        let ops = branch::lineage::records_since_served(&self.conn, &id, after, true)?;
        let generation = history::generation(&txn, &id)?;
        txn.commit()?;
        Ok((generation, ops))
    }

    /// [`Store::ops_since_at`] a page at a time (NODE-2): at most `limit` committed txs on
    /// `branch` with `rev > after` (revs `after + 1 ..= after + limit`; a lineage's revs are
    /// contiguous), with the branch's generation, read together. An empty page: nothing above
    /// `after`.
    pub fn ops_page_at(
        &self,
        branch: &str,
        after: u64,
        limit: u64,
    ) -> Result<(Generation, Vec<ServedTx>), StoreError> {
        let txn = self.conn.unchecked_transaction()?;
        let id = self.resolve_branch(branch)?;
        if db::latest_rev(&self.conn, &id)?.is_none() {
            return Err(branch_not_found(branch).into());
        }
        let through = after.saturating_add(limit.max(1)).min(self.head_of(&id));
        let ops = if through > after {
            branch::lineage::records_between(&self.conn, &id, after, through)?
        } else {
            vec![]
        };
        let generation = history::generation(&txn, &id)?;
        txn.commit()?;
        Ok((generation, ops))
    }

    /// The rewind count of `branch` in this database: bumped whenever an import takes
    /// records out of its history (module `history`). 0 when it cannot be read. Callers that
    /// commit against it hold [`Store::generation_token`], which names the database too.
    pub fn generation(&self, branch: &str) -> u64 {
        history::current(&self.conn, &self.branch_or_raw(branch)).unwrap_or(0)
    }

    /// The [`Generation`] of `branch` (this database's incarnation and the rewind count), as
    /// [`Store::commit_at_generation`] takes it.
    pub fn generation_token(&self, branch: &str) -> Generation {
        history::generation(&self.conn, &self.branch_or_raw(branch)).unwrap_or(Generation {
            incarnation: String::new(),
            n: 0,
        })
    }

    /// The `genesisHash` every segment and snapshot of this project names
    /// ([`project_file::genesis_hash`] of the rev-0 genesis).
    pub fn genesis_hash(&self) -> String {
        project_file::db_genesis_hash(&self.conn).unwrap_or_default()
    }

    /// This database's incarnation (module `history`): new whenever it is rebuilt.
    pub fn incarnation(&self) -> String {
        history::incarnation(&self.conn).unwrap_or_default()
    }

    /// Takes today's daily backup (`<project-data>/backups/daily-YYYY-MM-DD.fdb`, the local
    /// calendar day of unix ms `now_ms`) unless that day has one, keeping the last 7. `tick`
    /// calls it; returns the new backup.
    pub fn daily_backup(&mut self, now_ms: i64) -> Result<Option<PathBuf>, StoreError> {
        let dir = self
            .db_path
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        backup::daily(&self.conn, &dir, now_ms, None)
    }

    /// What became of `tx_id` (`tx.get`): committed, set aside (a superseded record is
    /// `SetAside { reason: "SUPERSEDED" }`), or unknown.
    pub fn tx_status(&self, tx_id: &str) -> Result<TxStatus, StoreError> {
        history::tx_status(&self.conn, tx_id)
    }

    /// Test hook: `(txHash, reason, origin)` of the records set aside now, by `txHash`.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn quarantined_for_test(&self) -> Vec<(String, String, String)> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT tx_hash, reason, origin FROM quarantine WHERE current = 1 ORDER BY tx_hash",
            )
            .expect("prepare");
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("rows")
    }

    /// What the last write did (plan D, Decision 22), cleared by the call: `Written`,
    /// `Deduped` (a retry of a committed txId) or `Planned` (a dry run); `None` when no write
    /// was reached since the last call, or the last one failed. Take it before a call (to
    /// clear it) and after, with no other call on this store in between.
    pub fn take_write_outcome(&mut self) -> Option<WriteOutcome> {
        self.write_outcome.take()
    }

    /// The last commit's `seenThrough` (arch D41, #634; `branch::seen_window`), cleared by the
    /// call and at the start of every commit: set only when it committed a tx with `seenRev`
    /// (capped below a rewind since its `seenGeneration`), never for a plan, a retry of a
    /// committed txId (however it was answered) or a refusal. Read as [`Store::take_write_outcome`].
    pub fn take_seen_through(&mut self) -> Option<u64> {
        self.seen_through.take()
    }

    /// Test hook: the next `commit` fails after applying and writing its rows but before the
    /// SQLite commit, as if the process died there.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn fail_next_commit_after_apply(&mut self) {
        self.fail_after_apply = true;
    }
}

pub(crate) fn branch_not_found(branch: &str) -> CoreError {
    CoreError::new(
        "BRANCH_NOT_FOUND",
        format!("branch {branch:?} does not exist"),
    )
    .with_details(json!({ "branch": branch }))
    .with_fix(format!("use branch {MAIN:?}"))
}
