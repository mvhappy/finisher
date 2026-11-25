//! The rebuild entry points: [`Store::rebuild`] on an open store, [`rebuild_project`]
//! without one (`fin project rebuild`, plan Task 15).

use std::path::Path;

use fin_core::CoreError;
use rusqlite::Connection;
use rusqlite::hooks::{AuthContext, Authorization};

use super::{Plan, RebuildReport, Why, files, rebuild};
use crate::open::OpenOptions;
use crate::{
    Store, StoreError, db, db_path, dblock, export, history, server_identity, storage_kind,
};

/// Rebuilds the database of the project in `project_dir` from its folder, with no store open
/// on it (`fin project rebuild` while no server has the project open). Refused with
/// `DB_IN_USE` while any store on this server data has it open, and with
/// `REBUILD_WOULD_LOSE` when the folder no longer holds records the database exported.
/// Without a database this is the rebuild an open would do.
pub fn rebuild_project(
    server_data: &Path,
    project_dir: &Path,
) -> Result<RebuildReport, StoreError> {
    let opts = OpenOptions::default();
    let folder = opts.folder_for(project_dir)?;
    let file = crate::project_file::read_in(folder.as_ref())?;
    let db_path = db_path(server_data, &file.id);
    opts.check_local(db_path.parent().unwrap_or(server_data))?;
    let identity = server_identity(server_data)?;
    let kind = storage_kind::resolve(
        project_dir,
        file.storage.as_deref(),
        file.storage_override.as_ref(),
    )
    .0;
    let plan = Plan {
        db_path: &db_path,
        project_dir,
        folder: &folder,
        file: &file,
        identity: &identity,
        kind,
        opts: &opts,
    };
    let dir = db_path.parent().unwrap_or(Path::new("."));
    let lock = dblock::exclusive_now(dir)?;
    let why = if db_path.is_file() {
        Why::Manual
    } else {
        Why::Missing
    };
    rebuild(&plan, why, Some(lock))?
        .ok_or_else(|| CoreError::new("DB_ERROR", "the rebuild did not run").into())
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static FAIL_RECONNECT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test hook: the next reconnect after a swap on this thread fails.
#[cfg(any(test, feature = "test-hooks"))]
pub fn fail_next_rebuild_reconnect_for_test() {
    FAIL_RECONNECT.with(|f| f.set(true));
}

impl Store {
    /// Rebuilds this project's database from the folder (`fin project rebuild`; module docs
    /// of `rebuild`). When this store holds the lease and may write, what is not exported
    /// yet is exported first. Refused with `DB_IN_USE` while another store has the database
    /// open, and with `REBUILD_WOULD_LOSE` (nothing changed) when the folder no longer holds
    /// records this database exported. The old database is kept as
    /// `project.fdb.corrupt-<ts>`. Afterwards an import pass runs, as at open; callers holding
    /// a generation of the old database are refused (`HISTORY_REWOUND`, `REBUILT`).
    ///
    /// On any failure the store keeps working on the database it had. An `OLD_LAYOUT` project
    /// is refused (`PROJECT_READ_ONLY`).
    pub fn rebuild(&mut self) -> Result<RebuildReport, StoreError> {
        // An old layout's folder may not hold its history (a sub-project 2 folder never
        // exported): a rebuild would empty the project (spec 4 §4.9.5 lists what still works).
        if self.read_only() == Some(crate::ReadOnlyReason::OldLayout) {
            return Err(crate::import::read_only_error(
                &self.project_id,
                crate::ReadOnlyReason::OldLayout,
            ));
        }
        let now = self.ctl.now();
        export::export_pending(self, now, true)?;
        let file = crate::project_file::read_in(self.folder.as_ref())?;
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
                return Err(e);
            }
        };
        let identity = crate::ServerIdentity {
            id: self.server_id.clone(),
            renewed: None,
            renewed_reason: None,
            shortcut_ok: false,
        };
        let opts = OpenOptions::default();
        let (db_path, project_dir) = (self.db_path.clone(), self.project_dir.clone());
        let folder = self.folder.clone();
        let plan = Plan {
            db_path: &db_path,
            project_dir: &project_dir,
            folder: &folder,
            file: &file,
            identity: &identity,
            kind: self.storage_kind(),
            opts: &opts,
        };
        self.disconnect()?;
        let rebuilt = rebuild(&plan, Why::Manual, Some(lock));
        self.reconnect(&dir, &db_path)?;
        let report = match rebuilt {
            Ok(Some(r)) => r,
            Ok(None) => {
                return Err(CoreError::new("DB_ERROR", "the rebuild did not run").into());
            }
            Err(e) => {
                // The same database as before: the cached heads still describe it.
                return Err(e);
            }
        };
        self.adopt_rebuilt(Some(report.clone()))?;
        self.queue_rebuilt();
        self.import_pass()?;
        Ok(report)
    }

    /// After a swap (or a failed one), with the exclusive lock released: a database must be
    /// in place before reconnecting (a swap that failed moves the old one back; should it not
    /// have, the newest kept copy returns), then the shared lock and a new connection.
    ///
    /// Should that fail, the store stays on [`Store::disconnect`]'s refusing stand-in, without
    /// the lock, and its ticks fail with `DB_ERROR {reason: DISCONNECTED}` (#762): like a
    /// failed open, the project has to be opened again (fin-node's maintenance makes that error
    /// fatal, so the server does). No empty database answers or takes writes meanwhile.
    pub(super) fn reconnect(&mut self, dir: &Path, db_path: &Path) -> Result<(), StoreError> {
        let reconnected = self.try_reconnect(dir, db_path);
        if reconnected.is_err() {
            self.db_lock = None;
        }
        self.phase.disconnected = reconnected.as_ref().err().map(ToString::to_string);
        reconnected
    }

    fn try_reconnect(&mut self, dir: &Path, db_path: &Path) -> Result<(), StoreError> {
        if !db_path.exists()
            && let Some(newest) = files::copies(dir, files::REPLACED).pop()
        {
            for ext in ["", "-wal", "-shm"] {
                let _ = crate::fsio::rename_noreplace(
                    Path::new(&format!("{}{ext}", newest.display())),
                    Path::new(&format!("{}{ext}", db_path.display())),
                );
            }
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if FAIL_RECONNECT.with(|f| f.replace(false)) {
            return Err(CoreError::new("TEST_FAULT", "injected reconnect failure").into());
        }
        self.db_lock = Some(dblock::shared(dir)?);
        self.conn = db::connect(db_path, false)?;
        super::watch_commits(&mut self.conn, &self.phase.commits);
        crate::branch::authority::ensure(&self.conn)?;
        // Another connection: its change counters say nothing about the last summary.
        *self.quarantine_seen.get_mut() = None;
        // A new database: the next write lists `devices/` and claims again (spec 4 §4.9.1).
        self.namespace = None;
        Ok(())
    }

    /// Closes the connection before a swap (the file is renamed; Windows cannot rename it
    /// while open). Until [`Store::reconnect`] succeeds, a stand-in that refuses every
    /// statement takes its place.
    pub(super) fn disconnect(&mut self) -> Result<(), StoreError> {
        let mut refusing = Connection::open_in_memory()?;
        refusing.authorizer(Some(|_: AuthContext<'_>| Authorization::Deny))?;
        drop(std::mem::replace(&mut self.conn, refusing));
        Ok(())
    }

    /// Why a tick is refused: the database was not reopened after a swap ([`Store::reconnect`]).
    pub(crate) fn disconnected_error(&self) -> Option<StoreError> {
        let why = self.phase.disconnected.as_ref()?;
        Some(
            CoreError::new(
                "DB_ERROR",
                format!("the project database could not be reopened after a rebuild: {why}"),
            )
            .with_details(serde_json::json!({ "reason": "DISCONNECTED" }))
            .with_fix("close the project and open it again")
            .into(),
        )
    }

    /// The rebuild that this store's open (or [`Store::rebuild`]) ran, if any.
    pub fn last_rebuild(&self) -> Option<&RebuildReport> {
        self.rebuilt.as_ref()
    }

    /// After the database file was replaced: forget what was cached about the old one.
    pub(super) fn adopt_rebuilt(
        &mut self,
        report: Option<RebuildReport>,
    ) -> Result<(), StoreError> {
        self.phase.io_gen += 1;
        // A replay step of the old database that failed says nothing about this one.
        self.phase.replay_failed = None;
        history::note_server_id(&self.conn, &self.server_id)?;
        history::ensure_incarnation(&self.conn)?;
        let kind = self.import.kind;
        self.import = crate::import::ImportState::with_kind(kind);
        let heads = self.heads.get_mut();
        heads.clear();
        for branch in db::branches(&self.conn)? {
            crate::refresh(&self.conn, heads, &branch)?;
        }
        self.rebuilt = report;
        Ok(())
    }
}

impl Store {
    /// Stops status reporting `SALVAGE_INCOMPLETE` for the kept copy named `copy` (its file
    /// name in the project's server data); from the next rebuild on it is pruned like any
    /// other copy. `false` when no such incomplete salvage is recorded.
    pub fn acknowledge_salvage(&mut self, copy: &str) -> Result<bool, StoreError> {
        let mut all = super::incomplete(&self.conn);
        let Some(i) = all.iter_mut().find(|i| i.copy == copy && !i.acknowledged) else {
            return Ok(false);
        };
        i.acknowledged = true;
        super::set_incomplete(&self.conn, &all)?;
        Ok(true)
    }

    /// The kept copies whose salvage was incomplete and not acknowledged, with their first
    /// errors (status `SALVAGE_INCOMPLETE`).
    pub(crate) fn unacknowledged_salvages(&self) -> Vec<(String, Vec<String>)> {
        super::incomplete(&self.conn)
            .into_iter()
            .filter(|i| !i.acknowledged)
            .map(|i| (i.copy, i.errors))
            .collect()
    }
}
