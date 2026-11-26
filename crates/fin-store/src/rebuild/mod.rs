//! Building a project database from the project folder (sub-project 4 spec §3.8).
//!
//! # When
//!
//! - **Missing:** a server with no database for a project whose file carries its [`Genesis`]
//!   (`Store::open`).
//! - **Corrupt:** the file at our own database path is damaged ([`check::damaged`]: a bad
//!   header, an unreadable schema or `meta` under our `application_id`, or a failing
//!   `PRAGMA quick_check`). A file that is someone else's (a foreign `application_id`,
//!   `NOT_A_PROJECT_DB`) or newer (`DB_TOO_NEW`) is never rebuilt over.
//! - **Manual:** [`Store::rebuild`], or [`rebuild_project`] without an open store
//!   (`fin project rebuild`).
//!
//! # How ([`rebuild`]), holding `<project-data>/db.lock` exclusively
//!
//! Every open store holds that lock shared (`crate::dblock`), so no other store has the file
//! open while it is replaced: a manual rebuild is refused with `DB_IN_USE`, an open's
//! automatic rebuild waits briefly for a racing open first.
//! 1. Re-check under the lock: another open may have rebuilt meanwhile (the database exists,
//!    or is no longer damaged); then its database is used.
//! 2. The rev-0 state: the old database's rev-0 snapshot when it reads (the history was built
//!    on it), else `new_project` of the file's genesis; neither is `DB_CORRUPT`. Every
//!    segment in the folder names the genesis it was written under (`genesisHash`): one that
//!    does not match the rev 0 used is `GENESIS_MISMATCH`, and nothing is built. A file
//!    genesis that does not describe a readable old rev 0 is reported
//!    ([`RebuildReport::genesis_mismatch`]).
//! 3. Build `project.fdb.rebuild-<ulid>` beside the database: the schema with a fresh
//!    incarnation (`crate::history`), rev 0, then one import pass of the whole folder
//!    ([`Store::import`], through a store on the new file that holds no lease), offered the
//!    folder's snapshots as seeds: one seeds only if its `txHash` is on the resolved chain and
//!    its `genesisHash` matches (`import::apply`, step 3; others are ignored). An import error
//!    or a fork stops the branch where the folder does, as on any open.
//! 4. Salvage ([`salvage`]) from the old database, from every kept damaged copy
//!    (`project.fdb.corrupt-*`) that the old database does not list as salvaged already
//!    (`meta` `salvagedFrom`; a crash between the swap's two renames leaves the old database
//!    only there), and from unfinished builds. Every record the new database lacks goes to
//!    quarantine (`SALVAGED`, or `MISSING_FROM_FOLDER` for exported ones). Whatever could not
//!    be read is reported ([`RebuildReport::salvage_complete`], status `SALVAGE_INCOMPLETE`).
//! 5. A manual rebuild of a database the folder no longer fully holds (it exported records
//!    the new database lacks) is refused, `REBUILD_WOULD_LOSE`: nothing is swapped. An
//!    automatic rebuild of a damaged database whose import pass reported an error is
//!    deferred, `REBUILD_DEFERRED`: nothing is swapped, and the next open tries again. A
//!    missing database is still rebuilt (there is nothing to keep), as is a manual one.
//! 6. Verify the new database with the checks that need no replay (`crate::verify`): the
//!    import just replayed everything a seed did not cover. Mismatches are reported, never
//!    fatal.
//! 7. Swap ([`files::swap`]): the old database is renamed to `project.fdb.corrupt-<UTC ts>`
//!    with its `-wal` and `-shm` (so SQLite never replays that WAL onto the new file, and the
//!    kept copy still opens with it); without an old database an orphan `-wal` is renamed to
//!    `project.fdb.orphan-<ts>-wal`. The new file is then linked into place without replacing
//!    anything; if that fails, the old file is moved back. Then unfinished builds are
//!    removed. Kept copies: `corrupt-*` (a damaged database) and `replaced-*` (a healthy one
//!    replaced by a manual rebuild), the newest 3 of each; a copy whose salvage could not read
//!    everything is never pruned and status reports it (`SALVAGE_INCOMPLETE`, persisted in
//!    `meta` `salvageIncomplete`) until `Store::acknowledge_salvage`.
//!
//! A crash at any step leaves the old database in place, or the new one, or neither with
//! the old one kept as `corrupt-*`: the next open rebuilds again and salvages that copy.
//! Two opens racing share the first one's database.
//!
//! Long-running (it imports the whole folder): `fin-node` runs it, and [`Store::verify`], on
//! the per-engine worker thread (plan Decision 7, Task 14). The in-session rebuild of a
//! differing seed (#578) builds off the store and swaps under its mutex instead ([`live`]).
//!
//! Files: `build` (steps 2 to 6), `live` (the in-session seed rebuild), `files` (the swap and
//! kept copies), `salvage`, `seeds`, `check` (damage), `store` (the entry points).

mod build;
mod check;
mod files;
mod live;
mod salvage;
mod seeds;
mod store;

use std::path::{Path, PathBuf};
use std::time::Duration;

use fin_core::CoreError;
use serde::Serialize;
use serde_json::json;

pub(crate) use check::damaged;
#[cfg(any(test, feature = "test-hooks"))]
pub use files::fail_next_rebuild_swap_for_test;
pub use live::{Built, RebuildCancel, SeedRebuild, SeedRebuildOutcome};
pub(crate) use live::{Commits, restore_rows_pending, rows_pending, watch_commits};
pub(crate) use salvage::{incomplete, set_incomplete};
#[cfg(any(test, feature = "test-hooks"))]
pub use store::fail_next_rebuild_reconnect_for_test;
pub use store::rebuild_project;

use crate::open::OpenOptions;
use crate::project_file::{Genesis, ProjectFile};
use crate::storage_kind::StorageKind;
use crate::verify::VerifyReport;
use crate::{ServerIdentity, StoreError, db, dblock};

/// How long an open's automatic rebuild waits for another store to let go of the database.
const OPEN_WAITS: Duration = Duration::from_secs(30);

/// What a rebuild did.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RebuildReport {
    /// `missing`, `corrupt`, `manual` or `seedDiffers`.
    pub reason: String,
    /// What made the old database count as damaged (`corrupt`).
    pub problem: Option<String>,
    /// Records in the new database (`recordsTotal` on the wire, #571).
    #[serde(rename = "recordsTotal")]
    pub records: u64,
    /// Rows salvaged into quarantine: records the new database lacks (`SALVAGED`,
    /// `MISSING_FROM_FOLDER`) and the old databases' own quarantine rows.
    pub salvaged: u32,
    /// Of those, exported records the folder no longer yields (`MISSING_FROM_FOLDER`).
    pub missing_from_folder: u32,
    /// The head of `main` in the new database.
    pub rebuilt_through: u64,
    /// Everything in the old databases could be read.
    pub salvage_complete: bool,
    /// What could not be read.
    pub salvage_errors: Vec<String>,
    /// The seq of the folder snapshot the rebuild was seeded from.
    pub seeded_from_snapshot: Option<u64>,
    /// Where the old database was kept (`project.fdb.corrupt-<ts>`, or
    /// `project.fdb.replaced-<ts>` after a manual rebuild).
    pub corrupt_copy: Option<PathBuf>,
    /// Earlier kept copies salvaged too.
    pub salvaged_copies: Vec<String>,
    /// Kept copies whose salvage could not read everything and that are not acknowledged:
    /// never pruned (`Store::acknowledge_salvage`).
    pub kept_for_recovery: Vec<String>,
    /// The project file's genesis does not describe the old database's rev 0 (that rev 0
    /// was used).
    pub genesis_mismatch: bool,
    /// Why the import stopped early (it stopped where any open would).
    pub import_error: Option<CoreError>,
    /// The checks of the new database that need no replay.
    pub verify: VerifyReport,
}

/// Why a rebuild runs.
#[derive(Debug, Clone)]
pub(crate) enum Why {
    Missing,
    Corrupt(String),
    Manual,
    /// A seed differed from the log's replay (#384): rebuilt from the log alone at an open.
    SeedDiffers,
}

impl Why {
    fn name(&self) -> &'static str {
        match self {
            Why::Missing => "missing",
            Why::Corrupt(_) => "corrupt",
            Why::Manual => "manual",
            Why::SeedDiffers => "seedDiffers",
        }
    }
}

/// What a rebuild works from.
pub(crate) struct Plan<'a> {
    pub(crate) db_path: &'a Path,
    pub(crate) project_dir: &'a Path,
    /// The project folder's files (`Store::folder`).
    pub(crate) folder: &'a std::sync::Arc<dyn crate::folder::SegmentStore>,
    pub(crate) file: &'a ProjectFile,
    pub(crate) identity: &'a ServerIdentity,
    pub(crate) kind: StorageKind,
    pub(crate) opts: &'a OpenOptions,
}

/// The genesis of `file`, or `PROJECT_DB_MISSING` when the file has none (a sub-project 2
/// project whose database was never opened by sub-project 4).
pub(crate) fn genesis(file: &ProjectFile, db_path: &Path) -> Result<Genesis, StoreError> {
    file.genesis.clone().ok_or_else(|| missing(file, db_path))
}

fn missing(file: &ProjectFile, db_path: &Path) -> StoreError {
    CoreError::new(
        "PROJECT_DB_MISSING",
        format!("the database for project {} is missing", file.id),
    )
    .with_details(json!({ "projectId": file.id, "path": db_path.to_string_lossy() }))
    .with_fix("restore project.fdb into the server data dir: this project's folder does not record how to rebuild it (open it once with the server that has its database)")
    .into()
}

fn corrupt_unrecoverable(plan: &Plan, why: &Why) -> StoreError {
    let problem = match why {
        Why::Corrupt(p) => p.clone(),
        _ => String::new(),
    };
    CoreError::new(
        "DB_CORRUPT",
        format!(
            "the database of project {} is damaged and cannot be rebuilt: neither it nor the project file records the project's rev 0",
            plan.file.id
        ),
    )
    .with_details(json!({ "path": plan.db_path.to_string_lossy(), "problem": problem }))
    .with_fix("restore project.fdb from <server-data>/projects/<id>/backups (daily-*.fdb), or open the project once with a server whose database is intact")
    .into()
}

/// The `genesisHash`es of the folder's segments that are not `expected` (step 2).
/// `cancel`: an in-session build's flag (the scan stops between files once it is raised).
fn foreign_genesis(
    folder: &dyn crate::folder::SegmentStore,
    expected: &str,
    cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
) -> Vec<String> {
    let mut scanner = crate::scan::Scanner::new();
    scanner.cancel = cancel;
    let mut found: Vec<String> = scanner
        .scan_folder(folder)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| match e {
            crate::scan::Entry::Segment { seg, .. } if seg.header.genesis_hash != expected => {
                Some(seg.header.genesis_hash.clone())
            }
            _ => None,
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Rebuilds the database at `plan.db_path` (module docs). `held`: the exclusive `db.lock`,
/// when the caller already took it. `None`: another open rebuilt it meanwhile, and that
/// database is used.
pub(crate) fn rebuild(
    plan: &Plan,
    why: Why,
    held: Option<std::fs::File>,
) -> Result<Option<RebuildReport>, StoreError> {
    let dir = plan.db_path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(StoreError::io(dir))?;
    let _lock = match held {
        Some(l) => l,
        None => match why {
            Why::Manual | Why::SeedDiffers => dblock::exclusive_now(dir)?,
            Why::Missing => {
                match dblock::exclusive_within(dir, OPEN_WAITS, || plan.db_path.exists())? {
                    Some(l) => l,
                    None => return Ok(None),
                }
            }
            Why::Corrupt(_) => dblock::exclusive_within(dir, OPEN_WAITS, || false)?
                .expect("only `done` gives None"),
        },
    };
    let old = match &why {
        Why::Missing if plan.db_path.exists() => return Ok(None),
        Why::Missing => None,
        Why::Corrupt(_) if damaged(plan.db_path, &plan.file.id)?.is_none() => return Ok(None),
        Why::SeedDiffers if !seed_rebuild_due_at(plan.db_path) => return Ok(None),
        Why::Corrupt(_) | Why::Manual | Why::SeedDiffers => Some(plan.db_path),
    };
    let prep = build::prepare(plan, &why, old, None)?;
    let result = build::checked(plan, &why, &prep, None).and_then(|mut report| {
        let moved = files::swap(plan.db_path, &prep.tmp, prep.kept.as_deref())?;
        report.corrupt_copy = prep.kept.clone().filter(|_| moved);
        Ok(report)
    });
    build::settle(&prep, result).map(Some)
}

/// Under the lock: whether the database at `path` still waits for its seed rebuild (another
/// open may have rebuilt it meanwhile).
fn seed_rebuild_due_at(path: &Path) -> bool {
    db::connect(path, false)
        .ok()
        .and_then(|c| crate::diffs::seed_rebuild_due(&c).ok())
        .unwrap_or(false)
}

/// Step 5: an automatic rebuild of a damaged database whose import pass failed would swap in
/// a history cut short where the folder could not be read (SYNC-7). Nothing is swapped: the
/// open fails, and the next one tries again.
fn deferred(plan: &Plan, problem: &str, error: &CoreError) -> StoreError {
    CoreError::new(
        "REBUILD_DEFERRED",
        format!(
            "the database of project {} is damaged, and its rebuild waits: the project folder could not be read in full ({})",
            plan.file.id, error.code
        ),
    )
    .with_details(json!({
        "projectId": plan.file.id,
        "path": plan.db_path.to_string_lossy(),
        "problem": problem,
        "importError": error,
    }))
    .with_fix("make the project folder readable again (details.importError says what failed), then open the project again; or restore project.fdb from <server-data>/projects/<id>/backups (daily-*.fdb); fin project rebuild rebuilds from the folder as it is")
    .into()
}

fn would_lose(r: &RebuildReport, exported_through: u64) -> StoreError {
    CoreError::new(
        "REBUILD_WOULD_LOSE",
        format!(
            "the project folder no longer holds {} record(s) this database exported: a rebuild from it would lose them",
            r.missing_from_folder
        ),
    )
    .with_details(json!({
        "missing": r.missing_from_folder,
        "exportedThrough": exported_through,
        "rebuiltThrough": r.rebuilt_through,
    }))
    .with_fix("restore the missing segment files under .finisher/segments (fin project verify lists them), or keep this database: it is intact")
    .into()
}
