//! `Store::create`: atomic and idempotent.
//!
//! # Create, in order
//!
//! 1. Validate before touching disk: the name (`INVALID_NAME` when empty or whitespace), the
//!    rate (`fin_core::new_project`) and the key.
//! 2. The folder already holds `finisher.project.json`: a retry of this create (the same
//!    `idem` key, hashed in the project file's `createKey`, and the same name and rate) opens and
//!    returns that project; the same key with another name or rate is `IDEM_KEY_REUSED`;
//!    anything else is `PROJECT_EXISTS`.
//! 3. Build the database as `project.fdb.creating-<ulid>` beside where it goes (a fresh id, so
//!    nothing else can look at it), checkpoint and close it, then rename it into place
//!    (never replacing).
//! 4. Write the project file **write-once** ([`fsio::write_once`]): a temp file renamed without
//!    replacing. That rename is the commit point. When it finds a file already there (another
//!    create won the race since step 2), this create's database is removed and step 2 runs
//!    against the winner. Any other failure removes the database too, and the folder when
//!    this create made it: a failed create leaves no orphan database and no half-made folder.
//! 5. Open the database and start the store as `open` does (`.finisher/`, the lease, the
//!    first import pass). `.finisher/` is made only now: a folder holding it makes `open`
//!    wait for a project file that is late to appear (Windows), so it must not exist
//!    without one.
//!
//! A retry (step 2) can land between another create's step 4 and its lease: it waits up to
//! [`CREATOR_LEASE_WAIT`] for the folder's `lease.json` before it opens, so it follows the
//! creator rather than taking the lease from under it.
//!
//! A crash between steps 3 and 4 leaves a database in server data that no project file names.
//! Step 3 marks the database's directory first (`create.pending`, naming the folder) and step 4
//! removes the mark once the project file is in place; the orphan sweep (`crate::orphans`)
//! removes a marked database only when its folder is present and shows that the create never
//! reached its commit point. The database's lock is held from before the mark on.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use fin_core::{CoreError, Rational, new_project};
use serde_json::json;

use crate::folder::{FolderKey, SegmentStore};
use crate::lease::authority::{LeaseAuthority, LeaseScope};
use crate::open::OpenOptions;
use crate::project_file::{self as pf, Genesis, ProjectFile};
use crate::{Head, MAIN, Store, StoreError, copies, db, db_path, fsio, server_identity};

/// The project file's `createKey` for `key` and project `id`: `blake3:<hex>` of the id and the
/// key under a derived key. The folder is shared and synced, so it holds no client's key
/// itself; keyed by the id, the same key in two projects never hashes alike. It lives in the
/// folder, not the database, so a rebuild from the folder alone (or another server) keeps it.
fn hash_create_key(id: &str, key: &str) -> String {
    let mut h = blake3::Hasher::new_derive_key("finisher 2026-11 project create key");
    h.update(id.as_bytes());
    h.update(&[0]);
    h.update(key.as_bytes());
    format!("blake3:{}", h.finalize().to_hex())
}

/// How long a retry waits for the creator's lease (module docs).
const CREATOR_LEASE_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// `INVALID_NAME` for an empty or whitespace-only project name.
pub fn validate_name(name: &str) -> Result<(), CoreError> {
    if name.trim().is_empty() {
        return Err(CoreError::new("INVALID_NAME", "the project name is empty")
            .with_details(json!({ "field": "name", "input": name }))
            .with_fix("give the project a name with at least one visible character"));
    }
    Ok(())
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static FAIL_MARKER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CRASH_AFTER_DB: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DELAY_START: std::cell::Cell<Option<std::time::Duration>> =
        const { std::cell::Cell::new(None) };
    static LEASE_WAIT: std::cell::Cell<Option<std::time::Duration>> =
        const { std::cell::Cell::new(None) };
}

/// Test hook: a create retry on this thread waits at most `d` for the creator's lease
/// (instead of [`CREATOR_LEASE_WAIT`]).
#[cfg(any(test, feature = "test-hooks"))]
pub fn creator_lease_wait_for_test(d: std::time::Duration) {
    LEASE_WAIT.with(|c| c.set(Some(d)));
}

/// Test hook: the next create on this thread pauses for `d` after writing its project file,
/// before it opens the database and takes the lease.
#[cfg(any(test, feature = "test-hooks"))]
pub fn delay_next_create_start_for_test(d: std::time::Duration) {
    DELAY_START.with(|c| c.set(Some(d)));
}

/// Test hook: the next create on this thread fails to write its project file, after its
/// database was moved into place.
#[cfg(any(test, feature = "test-hooks"))]
pub fn fail_next_create_marker_for_test() {
    FAIL_MARKER.with(|f| f.set(true));
}

/// Test hook: the next create on this thread "crashes" right after its database is renamed
/// into place, before its project file is written: it returns `TEST_FAULT` and leaves
/// everything as a crash would (the orphan the sweep removes, `crate::orphans`).
#[cfg(any(test, feature = "test-hooks"))]
pub fn crash_next_create_after_db_rename_for_test() {
    CRASH_AFTER_DB.with(|f| f.set(true));
}

fn crash_point() -> Result<(), StoreError> {
    #[cfg(any(test, feature = "test-hooks"))]
    if CRASH_AFTER_DB.with(|f| f.replace(false)) {
        return Err(CoreError::new("TEST_FAULT", "injected crash after the DB rename").into());
    }
    Ok(())
}

fn write_marker(folder: &dyn SegmentStore, bytes: &[u8]) -> io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    if FAIL_MARKER.with(|f| f.replace(false)) {
        return Err(io::Error::other("injected project file failure"));
    }
    folder.put_once(&FolderKey::project_file(), bytes)
}

fn exists_error(folder: &dyn SegmentStore) -> StoreError {
    let path = folder.describe(&FolderKey::project_file());
    CoreError::new(
        "PROJECT_EXISTS",
        format!(
            "{} already holds a project",
            folder.describe(&FolderKey::root()).display()
        ),
    )
    .with_details(json!({ "path": path.to_string_lossy() }))
    .with_fix("open the existing project, or choose another folder")
    .into()
}

/// The database and folder of a create that did not happen (step 4 of the module docs).
struct Undo<'a> {
    db_dir: &'a Path,
    /// The project folder, when this create made it.
    made_dir: Option<&'a dyn SegmentStore>,
}

impl Undo<'_> {
    fn run(&self) {
        // A fresh id's directory: everything in it is this create's.
        let _ = fs::remove_dir_all(self.db_dir);
        if let Some(folder) = self.made_dir {
            let _ = folder.remove_empty_root(); // only if still empty
        }
    }
}

impl Store {
    /// Creates a project (module docs): a new lowercase-ULID id, the database at
    /// `<server_data>/projects/<id>/project.fdb` with `main` at rev 0, then
    /// `<project_dir>/finisher.project.json` with the project's [`Genesis`], written once,
    /// and `.finisher/`; acquires the lease. `idem`: a key that makes a retry of this create
    /// return the project it made (stored hashed in the project file's `createKey`).
    ///
    /// Errors: `INVALID_NAME`, `PROJECT_EXISTS`, `IDEM_KEY_REUSED` (the key created this
    /// folder's project with another name or rate), `PROJECT_DIR_UNWRITABLE`, a rate error.
    pub fn create(
        server_data: &Path,
        project_dir: &Path,
        name: &str,
        rate: Rational,
        idem: Option<&str>,
    ) -> Result<Store, StoreError> {
        Store::create_with(
            server_data,
            project_dir,
            name,
            rate,
            idem,
            OpenOptions::default(),
        )
    }

    /// [`Store::create`] with [`OpenOptions`].
    pub fn create_with(
        server_data: &Path,
        project_dir: &Path,
        name: &str,
        rate: Rational,
        idem: Option<&str>,
        opts: OpenOptions,
    ) -> Result<Store, StoreError> {
        validate_name(name)?;
        if idem.is_some_and(|k| k.trim().is_empty()) {
            return Err(CoreError::new("INVALID_OP", "the create key is empty")
                .with_details(json!({ "field": "idemKey" }))
                .with_fix("pass a non-empty key, or none")
                .into());
        }
        let genesis = Genesis {
            name: name.to_string(),
            rate,
        };
        let id = ulid::Ulid::new().to_string().to_ascii_lowercase();
        let project = new_project(id.clone(), name.to_string(), rate)?;
        let folder = opts.folder_for(project_dir)?;
        let f = folder.as_ref();
        // Before anything is written: not into the project folder either (review #4).
        opts.check_local(db_path(server_data, &id).parent().unwrap_or(server_data))?;
        if f.stat(&FolderKey::project_file())
            .is_ok_and(|m| m.is_some())
        {
            return existing(server_data, project_dir, f, &genesis, idem, opts);
        }
        let made_dir = !f.is_dir(&FolderKey::root());
        // A fresh folder: made here, or holding neither `.finisher/` nor `assets/` (#363). A
        // stat that fails reads as present: an unreadable folder is never fresh.
        let absent = |k: &FolderKey| matches!(f.stat(k), Ok(None));
        let fresh = absent(&FolderKey::root())
            || (absent(&FolderKey::dot()) && FolderKey::parse("assets").is_ok_and(|k| absent(&k)));
        f.make_dir(&FolderKey::root())
            .map_err(f.unwritable(&FolderKey::root()))?;
        let identity = server_identity(server_data)?;
        crate::orphans::sweep_once(server_data);
        let db_path = db_path(server_data, &id);
        let db_dir = db_path.parent().unwrap_or(server_data).to_path_buf();
        let undo = Undo {
            db_dir: &db_dir,
            made_dir: made_dir.then_some(f),
        };
        let (kind, warning) = (f.kind(), None);
        // Held from before the marker until the store owns it: the orphan sweep never touches
        // a database whose lock it cannot take (`crate::orphans`).
        let mut db_lock = None;
        let built = (|| {
            fs::create_dir_all(&db_dir).map_err(StoreError::io(&db_dir))?;
            db_lock = Some(crate::dblock::shared(&db_dir)?);
            crate::orphans::mark(&db_dir, project_dir).map_err(StoreError::io(&db_dir))?;
            build(&db_path, &project, project_dir, fresh)
        })();
        if let Err(e) = built {
            drop(db_lock.take());
            undo.run();
            return Err(e);
        }
        crash_point()?;
        let mut file = ProjectFile::new(&id, genesis.clone(), kind.to_string());
        file.create_key = idem.map(|k| hash_create_key(&id, k));
        let mut bytes = serde_json::to_vec_pretty(&file)?;
        bytes.push(b'\n');
        match write_marker(f, &bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                drop(db_lock.take());
                undo.run();
                return existing(server_data, project_dir, f, &genesis, idem, opts);
            }
            // The rename may have happened with only the directory fsync failing: then the
            // project file is ours and the create stands.
            Err(_) if pf::read_once_in(f).is_ok_and(|f| f.id == id) => {}
            Err(e) => {
                drop(db_lock.take());
                undo.run();
                return Err(f.unwritable(&FolderKey::project_file())(e));
            }
        }
        crate::orphans::unmark(&db_dir);
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(d) = DELAY_START.with(|c| c.take()) {
            std::thread::sleep(d);
        }
        let conn = db::connect(&db_path, false)?;
        let heads = HashMap::from([(MAIN.to_string(), Head::made(project))]);
        let mut store = Store::new(
            conn,
            id,
            db_path,
            project_dir,
            folder.clone(),
            identity,
            heads,
            (kind, warning),
            &opts,
        );
        store.db_lock = db_lock;
        store.start(None)?;
        Ok(store)
    }
}

/// Step 3 of the module docs: the database, built aside and renamed to `db_path`.
fn build(
    db_path: &Path,
    project: &fin_core::Project,
    project_dir: &Path,
    fresh: bool,
) -> Result<(), StoreError> {
    let dir = db_path.parent().unwrap_or(Path::new("."));
    let tmp = dir.join(format!(
        "project.fdb.creating-{}",
        ulid::Ulid::new().to_string().to_ascii_lowercase()
    ));
    let mut conn = db::connect(&tmp, true)?;
    db::init(&mut conn, project, MAIN)?;
    copies::record(&conn, project_dir)?;
    // A new project in a fresh folder: no other machine can have written to it yet (#363).
    // A folder holding `.finisher/` or `assets/` may hold another's writes: no chain.
    if fresh {
        crate::file_refs::start_chain(&conn)?;
    }
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    drop(conn);
    for ext in ["-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{ext}", tmp.display()));
    }
    fsio::rename_noreplace(&tmp, db_path).map_err(StoreError::io(db_path))?;
    fsio::sync_dir(dir).map_err(StoreError::io(dir))
}

/// Step 2 of the module docs: the folder holds a project already.
fn existing(
    server_data: &Path,
    project_dir: &Path,
    folder: &dyn SegmentStore,
    genesis: &Genesis,
    idem: Option<&str>,
    opts: OpenOptions,
) -> Result<Store, StoreError> {
    let Some(key) = idem else {
        return Err(exists_error(folder));
    };
    let Ok(file) = pf::read_once_in(folder) else {
        return Err(exists_error(folder));
    };
    if file.create_key.as_deref() != Some(hash_create_key(&file.id, key).as_str()) {
        return Err(exists_error(folder));
    }
    if file.genesis.as_ref() != Some(genesis) {
        return Err(CoreError::new(
            "IDEM_KEY_REUSED",
            format!(
                "the create key {key:?} already created project {} with another name or rate",
                file.id
            ),
        )
        .with_details(json!({ "projectId": file.id, "idemKey": key, "genesis": file.genesis }))
        .with_fix("use a new key for a different project, or retry with the same name and rate")
        .into());
    }
    wait_for_creator_lease(&*opts.authority_for(project_dir, None));
    Store::open_with(server_data, project_dir, opts)
}

/// Until the authority has a lease record (the creator took its lease), at most
/// [`CREATOR_LEASE_WAIT`]. Then the lease is the creator's, or the creator is gone and this
/// retry may take it. It only observes: polling with a contender could take or disturb the
/// creator's lease.
fn wait_for_creator_lease(authority: &dyn LeaseAuthority) {
    #[cfg(any(test, feature = "test-hooks"))]
    let wait = LEASE_WAIT.with(|c| c.take()).unwrap_or(CREATOR_LEASE_WAIT);
    #[cfg(not(any(test, feature = "test-hooks")))]
    let wait = CREATOR_LEASE_WAIT;
    let started = std::time::Instant::now();
    let main = LeaseScope::Branch(crate::MAIN.to_string());
    // `leases/main.json` (U2 stage 3 Task 5a); `lease.json` for a creator of an older build.
    let taken = || {
        authority.observe(&main).record_present
            || authority.observe(&LeaseScope::Project).record_present
    };
    while !taken() && started.elapsed() < wait {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
