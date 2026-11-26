//! The in-session seed rebuild (#578; spec 4 §3.8): a server that keeps the project open
//! rebuilds a database whose seed differs from the log without reopening it, and never makes
//! a call fail with `ENGINE_BUSY` for it (§3.10).
//!
//! - **Due** ([`Store::seed_rebuild_due`]): a seed differs (`seedDiffers`), no seed rebuild
//!   failed (`seedRebuildFailed`), every record is exported (an unexported one would go to
//!   quarantine), the project is not `OLD_LAYOUT`, and no earlier try asked to wait
//!   ([`WAIT_CHANGED`], [`WAIT_FOLDER`]). From detection to the swap the affected branches are
//!   read-only, `CATCHING_UP` (`WriteCtx::refuse_catching_up`).
//! - **Build** ([`Store::take_due_seed_rebuild`], then [`SeedRebuild::run`] on any thread):
//!   the store hands out what the build needs and keeps serving calls while the replacement
//!   database is built beside it (`project.fdb.rebuild-<ulid>`, `super::build`: no seed, an
//!   import pass of the whole folder, salvage from the live database on a connection of its
//!   own, verify). [`RebuildCancel`] stops it between steps and interrupts its statements:
//!   `fin-node` cancels it for every long call and never runs it beside the daily backup.
//! - **Swap** ([`Store::finish_seed_rebuild`], under the store's mutex, local work only: no
//!   folder read or write): only if the live database is unchanged since the build began
//!   (this connection's change count and SQLite's `data_version`, which sees every other
//!   connection's commits) and the seed rebuild is still due; then the exclusive `db.lock`
//!   (another store has the database open: wait), the swap (`files::swap`, the old database
//!   kept as `replaced-*`), a new connection, and the next tick's import pass. A changed
//!   database discards the build and tries again after [`WAIT_CHANGED`]; a folder that could
//!   not be read in full (`REBUILD_DEFERRED`, `REBUILD_WOULD_LOSE`) after [`WAIT_FOLDER`]. A
//!   failure of the disk, not of the data (full, or a transient I/O error: [`transient`]),
//!   is tried again after a wait that starts at [`WAIT_DISK_FIRST`] and doubles up to
//!   [`WAIT_DISK_MAX`] (#762, owner ruling 2026-11-25 amending #578); the branches stay
//!   read-only meanwhile. Any other failure is recorded (`seedRebuildFailed`): the branches
//!   stay read-only until `fin project rebuild`, as after a failed rebuild at an open.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use fin_core::CoreError;
use rusqlite::{Connection, InterruptHandle};

use super::build::{self, Prepared};
use super::{Plan, RebuildReport, Why, files};
use crate::open::OpenOptions;
use crate::project_file::ProjectFile;
use crate::storage_kind::StorageKind;
use crate::{ReadOnlyReason, ServerIdentity, Store, StoreError, db, dblock};

/// A build discarded because the database changed meanwhile is tried again after this.
pub const WAIT_CHANGED: Duration = Duration::from_secs(60);
/// A build that found the folder incomplete, or the database in use by another store, is
/// tried again after this.
pub const WAIT_FOLDER: Duration = Duration::from_secs(10 * 60);

/// A build that failed on the disk ([`transient`]) is first tried again after this; each
/// further such failure doubles the wait, up to [`WAIT_DISK_MAX`].
pub const WAIT_DISK_FIRST: Duration = Duration::from_secs(60);
/// The longest wait after a disk failure.
pub const WAIT_DISK_MAX: Duration = Duration::from_secs(30 * 60);

/// The error code of a cancelled build (never recorded: [`SeedRebuildOutcome::Cancelled`]).
const CANCELLED: &str = "REBUILD_CANCELLED";

/// Stops a running [`SeedRebuild`] from another thread ([`RebuildCancel::cancel`]).
#[derive(Default)]
pub struct RebuildCancel {
    /// Shared with the build's import pass and scanner, which check it between segments and
    /// records.
    stop: Arc<AtomicBool>,
    handle: Mutex<Option<InterruptHandle>>,
    /// Test hook: how long a finished build waits before it returns.
    pause_ms: std::sync::atomic::AtomicU64,
}

impl RebuildCancel {
    /// Cancels the build: it stops at its next step, and its running statement is
    /// interrupted.
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.lock().as_ref() {
            h.interrupt();
        }
    }

    /// Whether [`RebuildCancel::cancel`] was called.
    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<InterruptHandle>> {
        self.handle.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The flag the build's import pass checks.
    pub(super) fn flag(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    pub(super) fn attach(&self, conn: &Connection) {
        *self.lock() = Some(conn.get_interrupt_handle());
    }

    /// Test hook: a finished build waits `ms` before it returns (so a test can work, or
    /// cancel, while one runs). Cut short by a cancel.
    #[doc(hidden)]
    pub fn pause_for_test(&self, ms: u64) {
        self.pause_ms.store(ms, Ordering::SeqCst);
    }

    fn test_pause(&self) {
        let ms = self.pause_ms.load(Ordering::SeqCst);
        let until = Instant::now() + Duration::from_millis(ms);
        while !self.cancelled() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// `REBUILD_CANCELLED` once cancelled.
    pub(super) fn check(&self) -> Result<(), StoreError> {
        if self.cancelled() {
            return Err(CoreError::new(CANCELLED, "the seed rebuild was cancelled").into());
        }
        Ok(())
    }
}

/// What the live database looked like when a build began (module docs, "Swap").
/// The rows this store's connection changed in committed transactions (`commits`), and
/// SQLite's `data_version`, which moves with every other connection's commits. Neither moves
/// for a rolled-back transaction (a dry run) or an empty commit (a quiet tick).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fingerprint {
    commits: u64,
    data_version: i64,
}

fn fingerprint(store: &Store) -> Result<Fingerprint, StoreError> {
    if store.phase.commits.blind.load(Ordering::SeqCst) {
        return Err(CoreError::new("DB_ERROR", "the store's changes are not counted").into());
    }
    Ok(Fingerprint {
        commits: store.phase.commits.committed.load(Ordering::SeqCst),
        data_version: store
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))?,
    })
}

/// Row changes of a connection: `pending` in the open transaction, `committed` once it
/// commits (a rollback drops `pending`). A `ROLLBACK TO` is not seen by the hooks: whoever
/// issues one puts `pending` back to what it was at the savepoint ([`rows_pending`],
/// [`restore_rows_pending`]), or its undone rows would count when the transaction commits and
/// discard a build for nothing (#762). Every table has rowids, so the update hook sees each
/// change.
#[derive(Debug, Default)]
pub(crate) struct Commits {
    pending: std::sync::atomic::AtomicU64,
    committed: std::sync::atomic::AtomicU64,
    /// A hook could not be installed: changes are not counted, and no in-session seed
    /// rebuild is handed out (the next open rebuilds).
    blind: AtomicBool,
}

/// The SQL functions through which a savepoint's owner reads and puts back
/// [`Commits::pending`] on a connection that has none of the store's state at hand.
const PENDING_FN: &str = "fin_rows_pending";
const RESTORE_FN: &str = "fin_restore_rows_pending";

/// Counts the rows `conn` changes in committed transactions into `commits` (the store's
/// connection, at open and after every reconnect).
pub(crate) fn watch_commits(conn: &mut Connection, commits: &Arc<Commits>) {
    use rusqlite::functions::FunctionFlags;
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DIRECTONLY;
    let (u, c, r) = (commits.clone(), commits.clone(), commits.clone());
    let (read, put) = (commits.clone(), commits.clone());
    let readable = conn.create_scalar_function(PENDING_FN, 0, flags, move |_| {
        Ok(i64::try_from(read.pending.load(Ordering::SeqCst)).unwrap_or(i64::MAX))
    });
    let restorable = conn.create_scalar_function(RESTORE_FN, 1, flags, move |ctx| {
        let n: i64 = ctx.get(0)?;
        put.pending
            .store(u64::try_from(n).unwrap_or(0), Ordering::SeqCst);
        Ok(n)
    });
    let installed = conn.update_hook(Some(
        move |_: rusqlite::hooks::Action, _: &str, _: &str, _: i64| {
            u.pending.fetch_add(1, Ordering::SeqCst);
        },
    ));
    let committed = conn.commit_hook(Some(move || {
        let n = c.pending.swap(0, Ordering::SeqCst);
        c.committed.fetch_add(n, Ordering::SeqCst);
        false
    }));
    let rolled = conn.rollback_hook(Some(move || {
        r.pending.store(0, Ordering::SeqCst);
    }));
    // Without the hooks nothing is counted: blind. Without the two functions a rolled-back
    // savepoint's rows still count, which only discards a build once more.
    let _ = (readable, restorable);
    if [installed, committed, rolled].iter().any(Result::is_err) {
        commits.blind.store(true, Ordering::SeqCst);
    }
}

/// The rows changed so far in `conn`'s open transaction, if `conn` counts them
/// ([`watch_commits`]; a build's own connection does not).
pub(crate) fn rows_pending(conn: &Connection) -> Option<i64> {
    conn.prepare_cached(&format!("SELECT {PENDING_FN}()"))
        .and_then(|mut q| q.query_row([], |r| r.get(0)))
        .ok()
}

/// After a `ROLLBACK TO` that undid the rows changed since [`rows_pending`] answered `at`.
/// Should this fail, the undone rows still count: a build discarded once more, never one
/// swapped in over a change.
pub(crate) fn restore_rows_pending(conn: &Connection, at: i64) {
    let _ = conn
        .prepare_cached(&format!("SELECT {RESTORE_FN}(?1)"))
        .and_then(|mut q| q.query_row([at], |r| r.get::<_, i64>(0)));
}

/// The in-session seed rebuild, to run off the store (module docs).
pub struct SeedRebuild {
    db_path: PathBuf,
    project_dir: PathBuf,
    folder: Arc<dyn crate::folder::SegmentStore>,
    file: ProjectFile,
    identity: ServerIdentity,
    kind: StorageKind,
    opts: OpenOptions,
    at: Fingerprint,
}

/// What a [`SeedRebuild`] did.
pub enum SeedRebuildOutcome {
    /// The replacement database is built, not swapped in yet.
    Built(Box<Built>),
    /// Cancelled ([`RebuildCancel`]): nothing left behind, due again.
    Cancelled,
    /// It failed: nothing left behind.
    Failed(StoreError),
}

/// A replacement database ready for [`Store::finish_seed_rebuild`].
pub struct Built {
    prep: Prepared,
    report: RebuildReport,
}

impl std::fmt::Debug for SeedRebuildOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SeedRebuildOutcome::Built(b) => write!(f, "Built({})", b.prep.tmp.display()),
            SeedRebuildOutcome::Cancelled => write!(f, "Cancelled"),
            SeedRebuildOutcome::Failed(e) => write!(f, "Failed({e:?})"),
        }
    }
}

impl SeedRebuild {
    /// Builds the replacement database (module docs, "Build").
    pub fn run(&self, cancel: &RebuildCancel) -> SeedRebuildOutcome {
        let plan = Plan {
            db_path: &self.db_path,
            project_dir: &self.project_dir,
            folder: &self.folder,
            file: &self.file,
            identity: &self.identity,
            kind: self.kind,
            opts: &self.opts,
        };
        let result = cancel.check().and_then(|()| {
            let prep = build::prepare(&plan, &Why::SeedDiffers, Some(&self.db_path), Some(cancel))?;
            match build::checked(&plan, &Why::SeedDiffers, &prep, Some(cancel)) {
                Ok(report) => Ok(Built { prep, report }),
                Err(e) => Err(build::settle(&prep, Err(e)).expect_err("an error stays one")),
            }
        });
        cancel.test_pause();
        match result {
            Ok(b) if cancel.cancelled() => {
                files::remove_with_sides(&b.prep.tmp);
                SeedRebuildOutcome::Cancelled
            }
            Ok(b) => SeedRebuildOutcome::Built(Box::new(b)),
            Err(_) if cancel.cancelled() => SeedRebuildOutcome::Cancelled,
            Err(e) => SeedRebuildOutcome::Failed(e),
        }
    }
}

impl SeedRebuildOutcome {
    /// Drops what the build left (a built database not swapped in).
    pub fn discard(self) {
        if let SeedRebuildOutcome::Built(b) = self {
            files::remove_with_sides(&b.prep.tmp);
        }
    }
}

impl Store {
    /// Whether the in-session seed rebuild is due (module docs, "Due").
    pub fn seed_rebuild_due(&self) -> bool {
        if self.read_only() == Some(ReadOnlyReason::OldLayout) {
            return false;
        }
        if self
            .phase
            .seed_rebuild_wait
            .is_some_and(|until| self.ctl.now() < until)
        {
            return false;
        }
        crate::diffs::seed_rebuild_due(&self.conn).unwrap_or(false)
    }

    /// The in-session seed rebuild when it is due ([`Store::seed_rebuild_due`]), to run off
    /// the store ([`SeedRebuild::run`]) and report back ([`Store::finish_seed_rebuild`]).
    pub fn take_due_seed_rebuild(&mut self) -> Option<SeedRebuild> {
        if !self.seed_rebuild_due() {
            return None;
        }
        let file = crate::project_file::read_in(self.folder.as_ref()).ok()?;
        Some(SeedRebuild {
            db_path: self.db_path.clone(),
            project_dir: self.project_dir.clone(),
            folder: self.folder.clone(),
            file,
            identity: ServerIdentity {
                id: self.server_id.clone(),
                renewed: None,
                renewed_reason: None,
                shortcut_ok: false,
            },
            kind: self.storage_kind(),
            opts: OpenOptions::default(),
            at: fingerprint(self).ok()?,
        })
    }

    /// Swaps the built database in, or records why not (module docs, "Swap"). The report
    /// when it was swapped in.
    pub fn finish_seed_rebuild(
        &mut self,
        job: &SeedRebuild,
        outcome: SeedRebuildOutcome,
    ) -> Option<RebuildReport> {
        let built = match outcome {
            SeedRebuildOutcome::Built(b) => b,
            SeedRebuildOutcome::Cancelled => return None,
            SeedRebuildOutcome::Failed(e) => {
                self.seed_rebuild_failed(e);
                return None;
            }
        };
        let unchanged = fingerprint(self).is_ok_and(|now| now == job.at)
            && crate::diffs::seed_rebuild_due(&self.conn).unwrap_or(false);
        if !unchanged {
            files::remove_with_sides(&built.prep.tmp);
            self.phase.seed_rebuild_discarded = self.phase.seed_rebuild_discarded.saturating_add(1);
            self.wait_seed_rebuild(WAIT_CHANGED);
            return None;
        }
        match self.swap_seed_rebuild(*built) {
            Ok(r) => Some(r),
            Err(e) => {
                self.seed_rebuild_failed(e);
                None
            }
        }
    }

    /// Whether the in-session seed rebuild waits before its next try (status
    /// `details.rebuild: "waiting"`), and how many builds were discarded since the last swap.
    pub(crate) fn seed_rebuild_waits(&self) -> (bool, u32) {
        let waits = self
            .phase
            .seed_rebuild_wait
            .is_some_and(|until| self.ctl.now() < until);
        (waits, self.phase.seed_rebuild_discarded)
    }

    fn wait_seed_rebuild(&mut self, wait: Duration) {
        let now: Instant = self.ctl.now();
        self.phase.seed_rebuild_wait = Some(now + wait);
    }

    /// A failed build: one that waits for the folder (or for another store to let go of the
    /// database) is tried again later, one that failed on the disk after a growing wait; any
    /// other is recorded, and the affected branches stay read-only until `fin project rebuild`.
    fn seed_rebuild_failed(&mut self, e: StoreError) {
        if transient(&e) {
            let wait = self.phase.seed_rebuild_backoff.unwrap_or(WAIT_DISK_FIRST);
            self.phase.seed_rebuild_backoff = Some((wait * 2).min(WAIT_DISK_MAX));
            self.wait_seed_rebuild(wait);
            return;
        }
        let code = CoreError::from(e).code;
        if matches!(
            code.as_str(),
            "REBUILD_DEFERRED" | "REBUILD_WOULD_LOSE" | "DB_IN_USE"
        ) {
            self.wait_seed_rebuild(WAIT_FOLDER);
            return;
        }
        // Not recorded: the next due check tries again (a database that cannot be written
        // fails the next write too).
        let _ = db::set_meta(&self.conn, crate::diffs::SEED_REBUILD_FAILED, &code);
    }

    /// The swap under the exclusive `db.lock`, then the store's state for the new database.
    fn swap_seed_rebuild(&mut self, built: Built) -> Result<RebuildReport, StoreError> {
        let Built { prep, mut report } = built;
        let dir = self
            .db_path
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        // Our own shared lock goes first; then nobody else may hold it.
        self.db_lock = None;
        let lock = match dblock::exclusive_now(&dir) {
            Ok(l) => l,
            Err(e) => {
                self.db_lock = Some(dblock::shared(&dir)?);
                files::remove_with_sides(&prep.tmp);
                return Err(e);
            }
        };
        self.disconnect()?;
        let swapped = files::swap(&self.db_path, &prep.tmp, prep.kept.as_deref()).map(|moved| {
            report.corrupt_copy = prep.kept.clone().filter(|_| moved);
            report
        });
        let swapped = build::settle(&prep, swapped);
        drop(lock);
        let db_path = self.db_path.clone();
        self.reconnect(&dir, &db_path)?;
        let report = swapped?;
        // The import state of the old database: its read-only verdict stands until the next
        // tick's pass (no folder work under the mutex).
        let read_only = self.import.read_only();
        self.adopt_rebuilt(Some(report.clone()))?;
        self.import.keep_read_only(read_only);
        self.phase.seed_rebuild_wait = None;
        self.phase.seed_rebuild_backoff = None;
        self.phase.seed_rebuild_discarded = 0;
        self.queue_rebuilt();
        Ok(report)
    }
}

/// `SQLITE_IOERR_DATA` and `SQLITE_IOERR_CORRUPTFS`: I/O errors that report bad data.
const IOERR_DATA: i32 = 10 | (32 << 8);
const IOERR_CORRUPTFS: i32 = 10 | (33 << 8);

/// A failure of the disk, not of the data (module docs): SQLite's disk full (`SQLITE_FULL`)
/// or I/O error (`SQLITE_IOERR` and its extended codes but the two that report bad data), or
/// an OS error that the disk is full (`ENOSPC`, a quota), the device failed (`EIO`) or the
/// call may succeed later (`EAGAIN`, interrupted, timed out). Anything else, a corrupt or
/// unreadable record among it, is not.
fn transient(e: &StoreError) -> bool {
    use std::io::ErrorKind;
    match e {
        // Not `SQLITE_IOERR_DATA` (a checksum failure) or `SQLITE_IOERR_CORRUPTFS`: the data's.
        StoreError::Db(rusqlite::Error::SqliteFailure(f, _)) => {
            f.code == rusqlite::ErrorCode::DiskFull
                || f.code == rusqlite::ErrorCode::SystemIoFailure
                    && !matches!(f.extended_code, IOERR_DATA | IOERR_CORRUPTFS)
        }
        StoreError::Io { source, .. } => {
            matches!(
                source.kind(),
                ErrorKind::StorageFull
                    | ErrorKind::QuotaExceeded
                    | ErrorKind::WouldBlock
                    | ErrorKind::Interrupted
                    | ErrorKind::TimedOut
            ) || cfg!(unix) && source.raw_os_error() == Some(EIO)
        }
        _ => false,
    }
}

/// `EIO` (the same on Linux and macOS).
const EIO: i32 = 5;

#[cfg(test)]
mod tests {
    use super::*;

    fn sqlite(code: i32) -> StoreError {
        StoreError::Db(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(code),
            None,
        ))
    }

    /// A disk's failure waits and retries; an I/O error that reports bad data is the data's.
    #[test]
    fn transient_is_the_disks_not_the_datas() {
        assert!(transient(&sqlite(rusqlite::ffi::SQLITE_FULL)));
        assert!(transient(&sqlite(rusqlite::ffi::SQLITE_IOERR)));
        assert!(transient(&sqlite(rusqlite::ffi::SQLITE_IOERR_WRITE)));
        assert!(!transient(&sqlite(IOERR_DATA)));
        assert!(!transient(&sqlite(IOERR_CORRUPTFS)));
        assert!(!transient(&sqlite(rusqlite::ffi::SQLITE_CORRUPT)));
    }

    /// A savepoint rolled back inside a transaction that commits (a failed replay step or
    /// `diffs::fill`) leaves the store's change count as if it never ran, alone or inside
    /// another transaction: the build's fingerprint still matches and is not discarded (#762).
    #[test]
    fn a_rolled_back_savepoint_does_not_count_as_a_change() {
        let tmp = tempfile::tempdir().unwrap();
        let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
        let s = Store::create(&data, &dir, "Demo", fin_core::Rational::from_int(30), None).unwrap();
        let failing = |key: &str| {
            crate::diffs::savepoint(&s.conn, "t", || -> Result<(), StoreError> {
                crate::db::set_meta(&s.conn, key, "x")?;
                Err(CoreError::new("TEST_FAULT", "undone").into())
            })
            .unwrap_err();
        };
        let at = fingerprint(&s).unwrap();
        failing("alone");
        assert_eq!(fingerprint(&s).unwrap(), at, "a savepoint alone");
        s.conn.execute_batch("BEGIN").unwrap();
        failing("inside");
        s.conn.execute_batch("COMMIT").unwrap();
        assert_eq!(fingerprint(&s).unwrap(), at, "inside a transaction");
        // What stays is counted: one row kept, one undone.
        s.conn.execute_batch("BEGIN").unwrap();
        crate::db::set_meta(&s.conn, "kept", "x").unwrap();
        failing("undone");
        s.conn.execute_batch("COMMIT").unwrap();
        assert_eq!(fingerprint(&s).unwrap().commits, at.commits + 1);
        assert_eq!(crate::db::meta(&s.conn, "undone").unwrap(), None);
        // Nested: the inner one undone and the outer kept counts the outer's row only.
        s.conn.execute_batch("BEGIN").unwrap();
        crate::diffs::savepoint(&s.conn, "outer", || -> Result<(), StoreError> {
            crate::db::set_meta(&s.conn, "outer", "x")?;
            failing("inner");
            Ok(())
        })
        .unwrap();
        s.conn.execute_batch("COMMIT").unwrap();
        assert_eq!(fingerprint(&s).unwrap().commits, at.commits + 2);
        assert_eq!(crate::db::meta(&s.conn, "inner").unwrap(), None);
    }
}
