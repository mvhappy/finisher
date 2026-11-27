//! `Store::open` (plan Task 11); `Store::create` is in `crate::create`.
//!
//! # Open, in order
//!
//! 1. Read `finisher.project.json` (retrying a briefly missing file, [`read_project_file`]).
//! 2. No database: rebuild it from the folder ([`rebuild`]: the file's
//!    [`Genesis`](crate::Genesis) at rev 0, then the whole folder, seeded from a snapshot on
//!    the chain when there is one). Without a genesis: `PROJECT_DB_MISSING`.
//! 3. Take the shared `db.lock` (`crate::dblock`), then check the database read-only:
//!    refused when it is someone else's or newer (`NOT_A_PROJECT_DB`, `DB_TOO_NEW`); a bad
//!    header, an unreadable schema or `meta` of ours, or a failing `PRAGMA quick_check`
//!    means damage (`rebuild::damaged`): a damaged database is rebuilt from the folder, its readable unexported
//!    records salvaged into quarantine, and kept as `project.fdb.corrupt-<ts>` ([`rebuild`];
//!    status warns `DB_REBUILT`). Then `PROJECT_DB_MISMATCH`, and refuse a copy of the project folder (`PROJECT_COPY`) or a folder whose original
//!    cannot be reached to tell (`PROJECT_ORIGINAL_UNREACHABLE`; [`copies`]).
//! 4. Migrate; record `lastOpenedBy` and `projectDir`.
//! 5. Detect the storage kind (`storageOverride` wins).
//! 6. Try to acquire `main`'s lease
//!    ([`BranchContender::try_acquire`](crate::lease::branch::BranchContender::try_acquire)); a
//!    follower keeps its contender for `tick`.
//! 7. Import ([`Store::import`]). The read-only state (fork, conflict copy, newer format, lease
//!    held elsewhere, not caught up) is therefore in place before `open` returns: no commit
//!    can slip in after a restart.
//! 8. Holding the lease and the file has no genesis, or a `storage` to record: backfill
//!    them (the genesis from the database's rev-0 snapshot). Never for an old layout
//!    (`OLD_LAYOUT`, spec §4.9.5), which is never leased or rewritten: a sub-project 2 file
//!    (format 1, no genesis) keeps none, so its project opens only from a server that has
//!    its database (without one, `PROJECT_DB_MISSING`).
//!
//! Unexported records (a crash before their export) are not written by `open` itself: the
//! first `tick` exports them after the export delay, and `close` flushes. That keeps `open`
//! free of segment writes, which can take seconds on a slow share.
//!
//! `open` never blocks on the ordering rule's directory-cache wait: when it applies, the store
//! is `CATCHING_UP` until a `tick` after the wait (at open it practically never does: a
//! single acquisition attempt of `main`'s lease only takes a free lease, this process's own
//! stopped one, or this server's own record left by a process that stopped: the server-data
//! lock `<server-data>/projects/<id>/beat.lock` proves no process of this server data still
//! beats it (the restart shortcut, spec 4 §4.9.3), so a restart is writable at once, at a
//! fresh epoch).
//! The folder I/O is a lease probe, the record read, a claim create, one scan and, while
//! holding, one lease check: tens of milliseconds on a local disk.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fin_core::CoreError;
use fin_core::layout::TextMeasurer;
use serde_json::json;

use crate::folder::{Backends, LocalFolder, SegmentStore};
use crate::lease::authority::{FolderLeaseAuthority, LeaseAuthority};
use crate::lease::{BeatLock, MonoClock, Params, SystemClock};
use crate::project_file::{self, ProjectFile};
use crate::storage_kind::{self, StorageKind};
use crate::{
    Head, MAIN, Store, StoreError, copies, db, db_path, export, import, migrations,
    project_file as pf, rebuild, refresh, server_identity, status, tick,
};

/// How a store is opened. [`OpenOptions::default`] is production: the system's monotonic
/// clock and the spec's lease timing.
#[derive(Clone, Default)]
pub struct OpenOptions {
    /// The monotonic clock of the lease and of the ordering rule's wait (tests: a
    /// [`FakeClock`](crate::lease::FakeClock)).
    pub clock: Option<Arc<dyn MonoClock>>,
    /// How often the heartbeat thread looks at the clock ([`Params::poll`]).
    pub poll: Option<Duration>,
    /// The user says this folder is where the project now lives: the database is moved to
    /// it even though its recorded folder cannot be reached (`PROJECT_ORIGINAL_UNREACHABLE`).
    /// Never set automatically.
    pub relocate: bool,
    /// What edits, history writes and recovery check caption overflow with (plan 4C Task 20;
    /// [`Store::set_measurer`] changes it later). `None` measures nothing. Replay (import,
    /// rebuild) never measures.
    pub measurer: Option<Arc<dyn TextMeasurer>>,
    /// The project the caller checked this folder holds (`finisherd`'s chain read
    /// `finisher.project.json` before authorising): another id is `PROJECT_NOT_FOUND {reason:
    /// changed}` before anything is rebuilt, locked or leased (review of 5A Task 6, finding 6).
    pub expect_id: Option<String>,
    /// Accept project data that is not on a known local filesystem (review #4,
    /// [`crate::locality`]). `None`: [`locality::ALLOW_NONLOCAL_ENV`](crate::locality::ALLOW_NONLOCAL_ENV) decides.
    pub allow_nonlocal: Option<bool>,
    /// Where the project folder's files are (arch D55). `Default`: the folder at the path.
    pub backends: Backends,
}

impl std::fmt::Debug for OpenOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenOptions")
            .field("clock", &self.clock)
            .field("poll", &self.poll)
            .field("relocate", &self.relocate)
            .field("measurer", &self.measurer.as_ref().map(|m| m.fingerprint()))
            .field("expect_id", &self.expect_id)
            .field("allow_nonlocal", &self.allow_nonlocal)
            .field("backends", &self.backends)
            .finish()
    }
}

impl OpenOptions {
    /// Refuses `data_dir` (a project's data folder) unless it is on a known local filesystem.
    pub(crate) fn check_local(&self, data_dir: &Path) -> Result<(), StoreError> {
        let allow = self
            .allow_nonlocal
            .unwrap_or_else(crate::locality::allowed_by_env);
        crate::locality::check(data_dir, "project data", allow)
    }

    /// The folder a store on `project_dir` works on ([`Backends::folder`]). The default lease
    /// authority keeps its files in `project_dir/.finisher`, so a folder that is not that
    /// directory on this machine needs an authority of its own ([`Backends::authority`]):
    /// without one it is refused (`DB_ERROR`).
    pub(crate) fn folder_for(
        &self,
        project_dir: &Path,
    ) -> Result<Arc<dyn SegmentStore>, StoreError> {
        match &self.backends.folder {
            None => Ok(Arc::new(LocalFolder::open(project_dir.to_path_buf()))),
            Some(f) if f.local_root() == Some(project_dir) => Ok(f.clone()),
            Some(f) if self.backends.authority.is_some() => Ok(f.clone()),
            Some(f) => Err(
                CoreError::new("DB_ERROR", "a custom folder needs a lease authority")
                    .with_details(json!({ "folder": format!("{f:?}") }))
                    .into(),
            ),
        }
    }

    /// The lease authority of a store on `project_dir` ([`Backends::authority`]); by default
    /// the branch leases on the files in `project_dir/.finisher/leases/`, for project
    /// `project_id` under the server data's `beat.lock` (none for a store that only observes;
    /// U2 stage 3 Task 5a: the store takes `main`'s lease there, and no `lease.lock`).
    pub(crate) fn authority_for(
        &self,
        project_dir: &Path,
        lock: Option<(Params, String, BeatLock)>,
    ) -> Arc<dyn LeaseAuthority> {
        if let Some(a) = &self.backends.authority {
            return a.clone();
        }
        let dot = project_dir.join(".finisher");
        match lock {
            Some((params, project_id, beat)) => Arc::new(
                FolderLeaseAuthority::new(&dot, params)
                    .for_project(&project_id)
                    .with_beat_lock(beat),
            ),
            None => Arc::new(FolderLeaseAuthority::new(
                &dot,
                self.params(StorageKind::Local),
            )),
        }
    }

    pub(crate) fn params(&self, kind: StorageKind) -> Params {
        let mut p = Params::for_kind(kind);
        p.clock = self
            .clock
            .clone()
            .unwrap_or_else(|| Arc::new(SystemClock) as Arc<dyn MonoClock>);
        if let Some(poll) = self.poll {
            p.poll = poll;
        }
        p
    }
}

impl Store {
    /// Opens the project whose `finisher.project.json` is in `project_dir` (module docs for
    /// the order of work).
    ///
    /// The database is checked read-only first: one written by a newer Finisher is
    /// `DB_TOO_NEW`, anything else that is not a project database `NOT_A_PROJECT_DB`, and
    /// neither is modified. An older one is backed up and migrated to
    /// [`DB_VERSION`](crate::DB_VERSION).
    pub fn open(server_data: &Path, project_dir: &Path) -> Result<Store, StoreError> {
        Store::open_with(server_data, project_dir, OpenOptions::default())
    }

    /// [`Store::open`] with [`OpenOptions`].
    pub fn open_with(
        server_data: &Path,
        project_dir: &Path,
        opts: OpenOptions,
    ) -> Result<Store, StoreError> {
        let folder = opts.folder_for(project_dir)?;
        let file = project_file::read_in(folder.as_ref())?;
        if let Some(want) = &opts.expect_id
            && *want != file.id
        {
            return Err(CoreError::new(
                "PROJECT_NOT_FOUND",
                format!("the folder {} no longer holds project {want}", project_dir.display()),
            )
            .with_details(json!({ "dir": project_dir.to_string_lossy(), "projectId": want, "reason": "changed" }))
            .with_fix("open the project by its folder again")
            .into());
        }
        let db_path = db_path(server_data, &file.id);
        opts.check_local(db_path.parent().unwrap_or(server_data))?;
        let identity = server_identity(server_data)?;
        // The folder names this id: a create mark left by a crash after its commit point goes.
        crate::orphans::unmark(db_path.parent().unwrap_or(server_data));
        crate::orphans::sweep_once(server_data);
        let detected = folder.kind();
        let recorded = file.storage.as_deref();
        let kind = storage_kind::combine(detected, recorded, file.storage_override.as_ref());
        // What `storage` should hold: the sync marker, or the detected kind for a file that
        // records none. Never the override (§3.5).
        let marker = storage_kind::sync_marker(detected, recorded)
            .or_else(|| recorded.is_none().then_some(detected));
        let plan = rebuild::Plan {
            db_path: &db_path,
            project_dir,
            folder: &folder,
            file: &file,
            identity: &identity,
            kind: kind.0,
            opts: &opts,
        };
        let data_dir = db_path.parent().unwrap_or(server_data);
        let mut rebuilt = None;
        if !db_path.is_file() {
            rebuild::genesis(&file, &db_path)?;
            rebuilt = rebuild::rebuild(&plan, rebuild::Why::Missing, None)?;
        }
        let mut db_lock = crate::dblock::shared(data_dir)?;
        if let Some(problem) = rebuild::damaged(&db_path, &file.id)? {
            drop(db_lock);
            rebuilt = rebuild::rebuild(&plan, rebuild::Why::Corrupt(problem), None)?.or(rebuilt);
            db_lock = crate::dblock::shared(data_dir)?;
            migrations::check(&db_path)?;
        }
        let mut conn = db::connect(&db_path, false)?;
        let stored = db::meta(&conn, "projectId")?;
        if stored.as_deref() != Some(file.id.as_str()) {
            return Err(CoreError::new("PROJECT_DB_MISMATCH", format!("{} belongs to another project", db_path.display()))
                .with_details(json!({ "projectId": file.id, "dbProjectId": stored, "path": db_path.to_string_lossy() }))
                .into());
        }
        copies::check(&conn, project_dir, folder.as_ref(), &file.id, opts.relocate)?;
        migrations::migrate(&mut conn, db_path.parent().unwrap_or(server_data))?;
        // A seed found to differ from the log's replay (#384, option B): rebuilt from the log
        // alone. Never fails the open: in use elsewhere, it waits for the next open; a failed
        // build is recorded and not tried again (`diffs::SEED_REBUILD_FAILED`), unless it only
        // waits for the folder (`REBUILD_DEFERRED`, `REBUILD_WOULD_LOSE`: a sync client may
        // still be delivering it).
        if crate::diffs::seed_rebuild_due(&conn).unwrap_or(false) {
            drop(conn);
            drop(db_lock);
            let failed = match crate::dblock::exclusive_now(data_dir) {
                Ok(lock) => match rebuild::rebuild(&plan, rebuild::Why::SeedDiffers, Some(lock)) {
                    Ok(r) => {
                        rebuilt = r.or(rebuilt);
                        None
                    }
                    Err(e) => Some(CoreError::from(e).code)
                        .filter(|c| c != "REBUILD_DEFERRED" && c != "REBUILD_WOULD_LOSE"),
                },
                Err(_) => None,
            };
            db_lock = crate::dblock::shared(data_dir)?;
            conn = db::connect(&db_path, false)?;
            if let Some(code) = failed {
                db::set_meta(&conn, crate::diffs::SEED_REBUILD_FAILED, &code)?;
            }
        }
        db::set_meta(&conn, "lastOpenedBy", &db::written_by())?;
        crate::branch::authority::ensure(&conn)?;
        copies::record(&conn, project_dir)?;
        let mut heads = HashMap::new();
        for branch in db::branches(&conn)? {
            refresh(&conn, &mut heads, &branch)?;
        }
        let mut store = Store::new(
            conn,
            file.id.clone(),
            db_path,
            project_dir,
            folder,
            identity,
            heads,
            kind,
            &opts,
        );
        store.file_newer = file.is_newer();
        store.file_old = file.is_old();
        store.home = file.replica_of.is_none();
        store.sync_marker = marker;
        store.collect = crate::collect::policy_of(&file);
        store.rebuilt = rebuilt;
        store.db_lock = Some(db_lock);
        store.start(Some(file))?;
        Ok(store)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        conn: rusqlite::Connection,
        project_id: String,
        db_path: PathBuf,
        project_dir: &Path,
        folder: Arc<dyn SegmentStore>,
        identity: crate::ServerIdentity,
        heads: HashMap<String, Head>,
        (kind, storage_warning): (StorageKind, Option<String>),
        opts: &OpenOptions,
    ) -> Store {
        let params = opts.params(kind);
        // The server-data lock `<server-data>/projects/<id>/beat.lock` (the branch leases'
        // one beat per server data), for the default authority only; the restart shortcut only
        // where an OS lock means something (local storage). `identity` is what
        // `server_identity` returned after the copy-class renewal, so a copied server data's
        // shortcut serves only its new id (`BeatLock::after_renewal`).
        let lock = opts.backends.authority.is_none().then(|| {
            let data_dir = db_path.parent().unwrap_or(Path::new("."));
            let server_data = data_dir.parent().and_then(Path::parent).unwrap_or(data_dir);
            let local = storage_kind::detect(data_dir, None) == StorageKind::Local
                && storage_kind::local_disk::is_local_disk(data_dir);
            let beat = BeatLock::after_renewal(server_data, data_dir, &identity, local);
            (params.clone(), project_id.clone(), beat)
        });
        let authority = opts.authority_for(project_dir, lock);
        let ctl = tick::LeaseCtl::new(params, authority);
        let commits = Arc::new(crate::rebuild::Commits::default());
        let mut conn = conn;
        crate::rebuild::watch_commits(&mut conn, &commits);
        Store {
            conn,
            project_id,
            db_path,
            project_dir: project_dir.to_path_buf(),
            folder,
            server_id: identity.id().to_string(),
            identity_note: identity.renewed().map(str::to_owned),
            export: export::ExportState::default(),
            import: import::ImportState::with_kind(kind),
            storage_warning,
            mount: storage_kind::mount_facts(project_dir),
            ctl,
            follow: status::Follow::default(),
            file_newer: false,
            file_old: false,
            home: true,
            sync_marker: None,
            collect: crate::collect::CollectPolicy::Default,
            heads: RefCell::new(heads),
            rebuilt: None,
            daily: tick::DailyState::default(),
            due: tick::DueWork::default(),
            db_lock: None,
            damage: RefCell::new(crate::verify::DamageSeen::default()),
            quarantine_seen: RefCell::new(None),
            patch_ends: RefCell::default(),
            compact: crate::compact::CompactState::default(),
            measurer: opts.measurer.clone(),
            write_outcome: None,
            seen_through: None,
            guard: crate::WriteGuard::default(),
            when_lost: fin_core::rebase::placement::WhenLost::default(),
            phase: tick::Phase::counting(commits),
            #[cfg(any(test, feature = "test-hooks"))]
            fail_after_apply: false,
            #[cfg(any(test, feature = "test-hooks"))]
            hooks: Default::default(),
            writes: Default::default(),
            namespace: None,
        }
    }

    /// Steps 6–8 of the module docs; `file` is the project file read at open (`None` at
    /// create, whose file is complete).
    pub(crate) fn start(&mut self, file: Option<ProjectFile>) -> Result<(), StoreError> {
        // An old layout (`OLD_LAYOUT`) is never written to: no `.finisher/`, no lease, no
        // project file rewrite (`crate::newer`). A sub-project 2 folder without one stays so.
        if !self.file_old {
            // Failing to make it (a read-only share) only means the lease cannot be acquired:
            // the store follows.
            let _ = self.folder.make_dir(&crate::folder::FolderKey::dot());
        }
        if crate::server_id::copied(self.device().server_data, &self.server_id) {
            crate::history::forget_past_server_ids(&self.conn, &self.server_id)?;
        }
        crate::history::note_server_id(&self.conn, &self.server_id)?;
        crate::history::ensure_incarnation(&self.conn)?;
        crate::project_file::db_genesis_hash(&self.conn)?;
        self.note_unexported_at_rest();
        // Leases are acquired on demand (spec 4 §4.9.3): an open takes only the restart
        // shortcut's re-takes (our own records of an earlier run with rows unexported); a
        // create takes `main`'s, as any new branch's creator takes its lease.
        if !self.file_old && !self.newer_format() && self.shared_refusal().is_none() {
            self.acquire_at_open(file.is_none());
        }
        if self.rebuilt.is_some() {
            self.queue_rebuilt();
        }
        self.import_pass()?;
        if let Some(file) = file
            && (file.genesis.is_none() || self.sync_marker.is_some())
            && !file.is_newer()
            && !file.is_old()
            // A write of the project file: under `main`'s lease, taken for it (and the block
            // that arms lifted, as after a write's acquisition).
            && self.acquire_lifting(&[MAIN.to_string()], false)?[0].1.is_ok()
        {
            self.backfill_genesis(file)?;
        }
        Ok(())
    }

    /// Writes the genesis of a sub-project 2 project into its file (module docs, step 8), and
    /// `storage`: a sync kind detected here into a file that records none (D1, SYNC-4;
    /// [`storage_kind::sync_marker`]), or the detected kind into a file with no `storage`. A failure is not fatal: the next open by the holder
    /// tries again.
    fn backfill_genesis(&mut self, mut file: ProjectFile) -> Result<(), StoreError> {
        if file.genesis.is_none() {
            let Some(rev0) = db::snapshot_at(&self.conn, MAIN, 0)? else {
                return Ok(());
            };
            let Some(genesis) = project_file::genesis_from(&self.project_id, &rev0) else {
                return Ok(());
            };
            file.genesis = Some(genesis);
            file.format_version = Some(project_file::FORMAT_VERSION);
            file.min_reader_version = Some(project_file::MIN_READER_VERSION);
        }
        // The marker (a detected sync kind, or the detected kind where the file had none), else
        // what the file records. Never `storageOverride` (§3.5).
        if let Some(k) = self.sync_marker {
            file.storage = Some(k.to_string());
        }
        let _ = pf::write(self.folder.as_ref(), &file);
        Ok(())
    }
}
