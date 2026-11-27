//! What `fin project status` shows (spec §3.7, §3.10) and the events `tick` emits.
//!
//! [`Store::read_only`] combines the import's verdict with the lease (precedence in
//! [`ReadOnlyReason`]). [`Store::status`] adds the branches, export and import state,
//! quarantine and warnings:
//! - `MOUNT_CACHE_UNSAFE`: the project folder's Linux mount (cifs `cache=loose`,
//!   `actimeo`/`closetimeo` above 1 s, `vers=1.0`, ...; NFS `nocto`) lets the client serve the
//!   lease files from a cache longer than the lease's timing allows
//!   (`storage_kind::unsafe_cache_options`; `details`: `fsType`, `options`);
//! - `STORAGE_OVERRIDE`: the `storageOverride` was ignored or weakens a sync folder;
//! - `CLOCK_IGNORES_SLEEP`: this machine's monotonic clock does not count time asleep, so a
//!   machine that slept wakes with its self-fence deadline not yet passed (the record compare
//!   and claims still fence it);
//! - `QUARANTINE`: records set aside, by reason. `DIVERGED_TAIL` rows are this server's own
//!   edits that lost to the folder; their bytes exist nowhere else, so they stay counted
//!   until recovered. Rows recovered (a `recovered-*` branch holds their copies, plan 4B
//!   Decision 5; `crate::recover`) are not counted;
//! - `REWOUND`: an applied line lost to a newer lease epoch and was rewound (`import::rewind`):
//!   the records, their writers and epochs; one per rewind, for 24 h or until
//!   [`Store::acknowledge_rewind`]. `SPLIT_BRAIN_SUSPECTED` instead when the lost records
//!   span more than one segment or more than 30 s of commits (not one late rename, but two
//!   servers writing at once): shown until acknowledged. A descendant branch orphaned with
//!   it (spec 4 §4.9.2) is reported too, as orphaned (`ORPHANED`), and as
//!   an earlier branch once another branch holds its id;
//! - `BRANCH_RECORDS_IGNORED`: `branch` or `branchSet` records in the log that took no effect
//!   (an id collision lost to another server's record, or a record the branch index
//!   refuses; plan 4B Decision 33);
//! - `FOREIGN_FILES`: files under `.finisher/` that are not ours;
//! - `INCOMPLETE_FILES`: a file seen incomplete for more than [`INCOMPLETE_POLLS`] polls on a
//!   local or network root, where every write is atomic, so it cannot be in transit: a crashed
//!   foreign writer or damage;
//! - `LOCKED_FILES`: a file under `.finisher/` that could not be read (held open by another
//!   program, pending deletion while another client holds it, or no permission: a transient
//!   error) and has looked the same for 60 s of this store's clock (`verify::locked_too_long`),
//!   on any kind of folder. A segment that compaction deleted while another client briefly
//!   held it stays quiet;
//! - `SERVER_ID_RENEWED`: the server data was found to be a copy (another directory or
//!   machine than its id was made in), so this server took a new id at open;
//! - `LEASE_CHECK`: the last fencing check could not list `.finisher/` (the lease stands);
//! - `SYNC_ARRIVING`: on a sync folder, segment files are placeholders, incomplete or locked
//!   (they also hold `CATCHING_UP` after an acquisition);
//! - `SEGMENTS_MISSING`: segment files the history needs vanished from the folder. This
//!   server re-wrote them from its database (`export::restore`, listed for 24 h), or the
//!   import has waited for them for [`missing_after`] (60 s, or the folder's directory-cache
//!   window when longer, as on a Linux NFS mount; 10 min on a sync folder, whose client may
//!   still be delivering them) and this server cannot write them;
//! - `COMPACTION_ABANDONED`: a compaction manifest whose packs or segments do not check out
//!   against the folder: nothing it names is deleted;
//! - `PROJECT_FILE_CONFLICT`: a sync conflict copy of `finisher.project.json` sits in the
//!   project folder (warning only: the copy is never read).

mod branches;
mod warnings;

pub(crate) use warnings::missing_after;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::import::{ImportReport, ReadOnlyReason};
use crate::lease::{LeaseState, LostKind};
use crate::scan::NotArrivedWhy;
use crate::storage_kind::StorageKind;
use crate::tick::Gate;
use crate::{Store, StoreError};
use warnings::quarantine_summary;

/// Polls a file may stay incomplete on a non-sync root before it is a warning.
pub const INCOMPLETE_POLLS: u32 = 5;

/// What [`Store::tick`] reports.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "Tx carries optional schema 9 members (seenRev, stack, subject); these values are built once and moved, so boxing buys nothing"
)]
pub enum StoreEvent {
    /// A record imported from the folder (its branch is in the tx), as the follow stream serves
    /// it ([`crate::ServedTx`]: a newer record's stored JSON, arch D39).
    Applied(crate::ServedTx),
    /// The status changed.
    Status(Box<ProjectStatus>),
    /// An import took records out of `branch`'s history: an applied line that lost to a
    /// newer lease epoch, or this server's diverged tail. Revs from `from_rev` on no longer
    /// hold what was reported before; `quarantined` records were set aside (`own`: some were
    /// this server's), and the branch is at `generation` now. Reported before the records
    /// that replace them (`Applied`).
    Rewound {
        branch: String,
        from_rev: u64,
        quarantined: u32,
        own: bool,
        generation: u64,
    },
    /// The database was rebuilt (at open or by [`Store::rebuild`]): it is a new
    /// `incarnation`, and every rev read before may now hold something else. Reported before
    /// the records imported after it.
    Rebuilt { incarnation: String },
    /// The project file's `collect` flag changed (another server set it, or this one did).
    Collect(crate::collect::CollectPolicy),
    /// An import pass changed the subtree read-only state (`CHAIN_FORK`, `CONFLICT_COPY`,
    /// [`crate::scope`]) of `branches` (sorted ids): see `branches[].readOnly` in the status.
    ReadOnlyChanged { branches: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadOnly {
    pub reason: ReadOnlyReason,
    pub fix: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BranchStatus {
    /// The branch id.
    pub branch: String,
    /// Its display name (`main` for `main`; a branch without an index row: its id).
    pub name: String,
    /// The parent's id (`None` for `main`).
    pub parent: Option<String>,
    /// The parent's seq it forks at (0 for `main`).
    pub fork_seq: u64,
    pub state: fin_core::branch::BranchState,
    pub head: u64,
    /// The highest seq in the folder (0: none).
    pub exported_through: u64,
    /// Bumped whenever an import takes records out of this branch's history (a rewind): the
    /// generation's `n`. `rewinds` on the wire (#571: `generation` is the `{incarnation, n}` a
    /// client reads a branch at).
    #[serde(rename = "rewinds")]
    pub generation: u64,
    /// Read-only by its subtree (U2 stage 2: a fork or a conflict copy on it or an ancestor),
    /// with the branch that caused it; absent when writable by subtree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<crate::BranchReadOnly>,
}

/// Records set aside now (`current` quarantine rows).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuarantineSummary {
    pub count: u32,
    /// `folder`, `local`, `foreign`.
    pub origins: Vec<String>,
    /// Count per reason (`STALE_EPOCH`, `MALFORMED`, `DIVERGED_TAIL`, `SUPERSEDED`,
    /// `CONFLICT_COPY`, `ID_COLLISION`, `IMPORTED`, `SALVAGED`, `MISSING_FROM_FOLDER`).
    pub reasons: BTreeMap<String, u32>,
}

/// One status warning (`StatusWarning` in the schema). The store's carry a code and a message; the server's font warnings
/// (fin-node, 4C Decision 34) also `details` and a `fix`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StatusWarning")]
pub struct Warning {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "serde_json::Map<String, Value>")]
    pub details: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub fix: Option<String>,
}

/// `fin project status` (serialised camelCase).
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStatus {
    pub project_id: String,
    pub storage: StorageKind,
    pub storage_warning: Option<String>,
    pub lease: LeaseState,
    /// The last fencing check failed only because `.finisher/` could not be listed.
    pub lease_check: Option<String>,
    pub read_only: Option<ReadOnly>,
    pub branches: Vec<BranchStatus>,
    /// Unix ms of the last export that wrote a segment (this process).
    pub last_export_ms: Option<i64>,
    pub export_error: Option<CoreError>,
    /// The last import pass's error (a record that cannot be applied, an unlistable folder).
    pub import_error: Option<CoreError>,
    pub quarantine: QuarantineSummary,
    /// Foreign files, relative to the project folder.
    pub foreign: Vec<String>,
    /// Missing predecessor segments (gaps): imported once they arrive.
    pub waiting: Vec<String>,
    /// Segments neither imported nor set aside yet (beyond a fork, behind a gap).
    pub pending: Vec<String>,
    /// Folder branch directories waiting for their `branch` record (never read-only).
    pub unknown_branches: Vec<String>,
    pub warnings: Vec<Warning>,
    /// The database's incarnation: with a branch's `generation`, what a caller passes to
    /// commit against what it read (`Generation`). New whenever the database is rebuilt.
    pub incarnation: String,
    /// Pending compaction manifests, the last run, its last problem.
    pub compaction: crate::CompactionStatus,
}

/// What the import passes found, kept for status.
#[derive(Debug, Default)]
pub(crate) struct Follow {
    foreign: Vec<String>,
    waiting: Vec<String>,
    /// When each hash in `waiting` was first seen waiting (the store's clock).
    waiting_since: HashMap<String, std::time::Instant>,
    pending: Vec<String>,
    unknown_branches: Vec<String>,
    import_error: Option<CoreError>,
    /// Incomplete files and the consecutive polls each was seen so.
    incomplete: HashMap<PathBuf, u32>,
    stuck: Vec<String>,
    /// Files that could not be read (`NotArrivedWhy::Locked`) in the last pass.
    locked: Vec<PathBuf>,
    /// Placeholders and incomplete or locked files under `segments/`.
    arriving_files: Vec<String>,
    /// Conflict copies of `finisher.project.json` in the project folder.
    project_file_copies: Vec<String>,
    pub(crate) last_export_ms: Option<i64>,
    last_status: Option<ProjectStatus>,
    /// Events of import passes (and rebuilds) not yet returned by `tick`: every pass queues
    /// its `Rewound` then its `Applied` events, also the passes run outside `tick` (open,
    /// takeover, rebuild).
    pub(crate) queued: Vec<StoreEvent>,
}

/// Conflict copies of the project file in the project folder (none when it cannot be
/// listed; a name that is not a key is not one).
pub(crate) fn project_file_copies(folder: &dyn crate::folder::SegmentStore) -> Vec<String> {
    folder
        .list_names(&crate::folder::FolderKey::root(), false)
        .map(|l| {
            let mut v: Vec<String> = l
                .entries
                .into_iter()
                .filter_map(|e| Some(e.key?.name()?.to_owned()))
                .filter(|n| crate::conflict_names::classify_project_file(n).is_some())
                .collect();
            v.sort();
            v
        })
        .unwrap_or_default()
}

impl Follow {
    pub(crate) fn arriving(&self) -> bool {
        !self.arriving_files.is_empty()
    }

    /// Each waiting segment and how long it has waited, by `now`.
    pub(crate) fn waiting_for(
        &self,
        now: std::time::Instant,
    ) -> impl Iterator<Item = (&str, std::time::Duration)> {
        self.waiting_since
            .iter()
            .map(move |(h, t)| (h.as_str(), now.saturating_duration_since(*t)))
    }

    /// What an import pass `r` that started at `now` found; `copies`:
    /// [`project_file_copies`], read with it.
    pub(crate) fn observe(
        &mut self,
        r: &ImportReport,
        kind: StorageKind,
        project_dir: &Path,
        copies: Vec<String>,
        now: std::time::Instant,
    ) {
        self.import_error = r.error.clone();
        self.project_file_copies = copies;
        if r.error.as_ref().is_some_and(|e| e.code == "IO_ERROR") {
            return; // the folder could not be listed: what it held before still stands
        }
        self.foreign = r
            .foreign
            .iter()
            .map(|f| f.path.to_string_lossy().into_owned())
            .collect();
        self.waiting = r.waiting.clone();
        self.waiting_since = self
            .waiting
            .iter()
            .map(|h| (h.clone(), self.waiting_since.get(h).copied().unwrap_or(now)))
            .collect();
        self.pending = r.pending.clone();
        self.unknown_branches = r.unknown_branches.clone();
        let segments = project_dir.join(".finisher").join("segments");
        self.arriving_files = r
            .not_arrived
            .iter()
            .filter(|(p, why)| {
                matches!(
                    why,
                    NotArrivedWhy::Placeholder | NotArrivedWhy::Incomplete | NotArrivedWhy::Locked
                ) && p.starts_with(&segments)
            })
            .map(|(p, _)| p.to_string_lossy().into_owned())
            .collect();
        self.locked = r
            .not_arrived
            .iter()
            .filter(|(_, why)| *why == NotArrivedWhy::Locked)
            .map(|(p, _)| p.clone())
            .collect();
        let mut seen = HashMap::new();
        for (path, why) in &r.not_arrived {
            if *why == NotArrivedWhy::Incomplete {
                let n = self.incomplete.get(path).copied().unwrap_or(0) + 1;
                seen.insert(path.clone(), n);
            }
        }
        self.incomplete = seen;
        self.stuck = if kind.is_sync() {
            vec![]
        } else {
            let mut v: Vec<String> = self
                .incomplete
                .iter()
                .filter(|(_, n)| **n > INCOMPLETE_POLLS)
                .map(|(p, _)| p.to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
    }
}

impl Store {
    /// Why the project is read-only, if it is (precedence in [`ReadOnlyReason`]): the
    /// project's reasons, then the lease's. A branch's subtree reason is not among them
    /// ([`Store::read_only_for`], U2 stage 2).
    pub fn read_only(&self) -> Option<ReadOnlyReason> {
        // `main`'s subtree is the whole project: a fork or a conflict copy scoped to it is
        // the project's reason too (`status.readOnly`, and the callers that gate on it).
        self.project_read_only()
            .or_else(|| self.import.scopes.get(crate::MAIN).map(|s| s.reason))
            .or_else(|| self.lease_read_only())
    }

    /// Why a write on `branch` is refused, if it is: the project's reason, else its
    /// subtree's (`CHAIN_FORK`, `CONFLICT_COPY` on it or an ancestor, [`crate::scope`]), else
    /// `REMOTE_OWNER` (`crate::branch::authority`), else the lease's (spec 4 §4.9.3
    /// precedence).
    pub fn read_only_for(&self, branch: &str) -> Option<ReadOnlyReason> {
        let id = self.branch_or_raw(branch);
        self.project_read_only()
            .or_else(|| self.branch_read_only(branch).map(|s| s.reason))
            .or_else(|| self.lease_read_only_of(&id))
    }

    /// The branch's own reason, if it has one (`branch` an id or a name): its subtree's,
    /// else `REMOTE_OWNER` (scope: the branch itself).
    pub fn branch_read_only(&self, branch: &str) -> Option<crate::BranchReadOnly> {
        // No database to ask (#762): the project's reason covers every branch, and outranks
        // the rest (project > subtree > `REMOTE_OWNER` > lease).
        if self.phase.disconnected.is_some() {
            return Some(crate::BranchReadOnly {
                reason: ReadOnlyReason::Disconnected,
                scope: branch.to_string(),
            });
        }
        let id = self.branch_or_raw(branch);
        let scopes = &self.import.scopes;
        if let Some(s) = scopes.get(branch).or_else(|| scopes.get(&id)) {
            return Some(s.clone());
        }
        let foreign = self.authority().foreign(&self.conn, &id).ok().flatten();
        foreign.map(|_| crate::BranchReadOnly {
            reason: ReadOnlyReason::RemoteOwner,
            scope: id,
        })
    }

    /// What this folder may append with (`crate::branch::authority`).
    pub(crate) fn authority(&self) -> crate::branch::authority::Authority<'_> {
        crate::branch::authority::Authority {
            home: self.home,
            claims: &self.import.claims,
            own: crate::devices::device_hash(&self.project_id, &self.server_id),
        }
    }

    /// Whether a write could meet a reason that outranks the lease's: a scoped subtree, or a
    /// branch this folder may not append to.
    pub(crate) fn branch_reasons_possible(&self) -> bool {
        // Disconnected: every branch has one, and nothing can be queried (#762).
        if self.phase.disconnected.is_some() {
            return true;
        }
        if !self.import.scopes.is_empty() {
            return true;
        }
        let a = self.authority();
        let ids = crate::db::branches(&self.conn).unwrap_or_default();
        ids.iter()
            .any(|b| a.foreign(&self.conn, b).ok().flatten().is_some())
    }

    /// The project's own reasons: a lost database (#762), the folder's content (import) and
    /// the project file.
    pub(crate) fn project_read_only(&self) -> Option<ReadOnlyReason> {
        // No database to read the rest from (#762): outranks every other reason.
        if self.phase.disconnected.is_some() {
            return Some(ReadOnlyReason::Disconnected);
        }
        if let Some(r) = self.import.read_only() {
            // `ConflictCopy` outranks the project file's reasons, and a newer segment or
            // record (`NewerFormat`) an old project file.
            if matches!(
                r,
                ReadOnlyReason::ConflictCopy | ReadOnlyReason::NewerFormat
            ) || !(self.file_newer || self.file_old)
            {
                return Some(r);
            }
        }
        if self.file_newer {
            return Some(ReadOnlyReason::NewerFormat);
        }
        if self.file_old {
            return Some(ReadOnlyReason::OldLayout);
        }
        None
    }

    /// The lease's reason for the project (`status.readOnly`): `main`'s (until U2 stage 3
    /// Task 8 gives every branch its own in status).
    pub(crate) fn lease_read_only(&self) -> Option<ReadOnlyReason> {
        self.lease_read_only_of(crate::MAIN)
    }

    /// `branch`'s lease reason (spec 4 §4.9.3; U2 stage 3 Task 6). Held: `CATCHING_UP` while
    /// the ordering rule blocks. Not held: what its last attempt found (`LEASE_HELD` held or
    /// stale elsewhere; `LEASE_LOST` lost by evidence, the self-fence, an unreachable folder),
    /// and nothing when it was never taken or was released (the next write takes it).
    pub(crate) fn lease_read_only_of(&self, branch: &str) -> Option<ReadOnlyReason> {
        if self.holds(branch) {
            return self.gate_read_only();
        }
        match self.lease_state_of(branch) {
            LeaseState::HeldElsewhere { .. } | LeaseState::Stale { .. } => {
                Some(ReadOnlyReason::LeaseHeld)
            }
            LeaseState::Lost {
                kind: LostKind::NotTaken | LostKind::Released | LostKind::IdleReleased,
                ..
            } => self.gate_read_only(),
            LeaseState::Lost { .. } => Some(ReadOnlyReason::LeaseLost),
            LeaseState::Held { .. } => self.gate_read_only(),
        }
    }

    /// `CATCHING_UP` while the ordering rule blocks after an acquisition (one gate until U2
    /// stage 3 Task 7).
    pub(crate) fn gate_read_only(&self) -> Option<ReadOnlyReason> {
        match self.ctl.gate() {
            Gate::Open => None,
            Gate::Pending { .. } => Some(ReadOnlyReason::CatchingUp),
        }
    }

    /// The project's storage status (module docs).
    pub fn status(&self) -> ProjectStatus {
        let read_only = self.read_only().map(|reason| ReadOnly {
            reason,
            fix: reason.fix().to_string(),
        });
        let f = &self.follow;
        let quarantine = quarantine_summary(&self.conn, &self.quarantine_seen).unwrap_or_default();
        let compaction = self.compaction_status();
        let warnings = self.status_warnings(&quarantine, &compaction);
        let rel = |p: &String| {
            std::path::Path::new(p)
                .strip_prefix(&self.project_dir)
                .map_or_else(|_| p.clone(), |r| r.to_string_lossy().into_owned())
        };
        ProjectStatus {
            project_id: self.project_id.clone(),
            storage: self.storage_kind(),
            storage_warning: self.storage_warning.clone(),
            lease: self.lease_state(),
            lease_check: self.ctl.check_error.clone(),
            read_only,
            branches: self.branch_status().unwrap_or_default(),
            last_export_ms: f.last_export_ms,
            export_error: self.export.error.clone(),
            import_error: f.import_error.clone(),
            quarantine,
            foreign: f.foreign.iter().map(rel).collect(),
            waiting: f.waiting.clone(),
            pending: f.pending.clone(),
            unknown_branches: f.unknown_branches.clone(),
            warnings,
            incarnation: crate::history::incarnation(&self.conn).unwrap_or_default(),
            compaction,
        }
    }

    /// The status, if it differs from the last one returned here (lease ages ignored).
    pub(crate) fn status_if_changed(&mut self) -> Option<ProjectStatus> {
        let now = self.status();
        let key = stable(&now);
        if self.follow.last_status.as_ref() == Some(&key) {
            return None;
        }
        self.follow.last_status = Some(key);
        Some(now)
    }

    /// Stops status reporting the rewind of `branch` that started `generation` (the
    /// `REWOUND` / `SPLIT_BRAIN_SUSPECTED` warning; the records stay set aside). `false` when
    /// no such rewind is recorded.
    pub fn acknowledge_rewind(
        &mut self,
        branch: &str,
        generation: u64,
    ) -> Result<bool, StoreError> {
        crate::history::acknowledge(&self.conn, branch, generation)
    }
}

/// `status` without what changes on every poll.
fn stable(s: &ProjectStatus) -> ProjectStatus {
    let mut s = s.clone();
    if let LeaseState::HeldElsewhere { age_server_ms, .. } = &mut s.lease {
        *age_server_ms = None;
    }
    s
}
