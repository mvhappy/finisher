//! DB versioning: `application_id`/`user_version`, refusals that leave the file untouched,
//! pre-migration backups and migration 0001 (the sub-project 2 layout → hashed records).

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{Rational, RecordKind, SCHEMA_VERSION, Tx, resolve_ops, upcast_record};
use fin_store::{APPLICATION_ID, DB_VERSION, MAIN, OpenOptions, Store, StoreError, db_path};
use rusqlite::{Connection, OpenFlags};
use tempfile::TempDir;

const FIXTURE_ID: &str = "01m6kvqb80p491nh8nfcg5bx1s";

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sp2")
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            fs::copy(entry.path(), dest).unwrap();
        }
    }
}

/// A private copy of the SP2 fixture (the committed `.fdb` is never opened in place).
struct Sp2 {
    tmp: TempDir,
}

impl Sp2 {
    fn new() -> Sp2 {
        let tmp = tempfile::tempdir().unwrap();
        copy_dir(&fixture_dir(), tmp.path());
        Sp2 { tmp }
    }
    fn data(&self) -> PathBuf {
        self.tmp.path().join("server-data")
    }
    fn folder(&self) -> PathBuf {
        self.tmp.path().join("folder")
    }
    fn db(&self) -> PathBuf {
        db_path(&self.data(), FIXTURE_ID)
    }
    fn backups(&self) -> PathBuf {
        self.db().parent().unwrap().join("backups")
    }
    fn open(&self) -> Result<Store, StoreError> {
        Store::open(&self.data(), &self.folder())
    }
    /// Puts the untouched SP2 database back, as if the project had never been migrated.
    fn reset_db(&self) {
        let db = self.db();
        for side in ["project.fdb-wal", "project.fdb-shm"] {
            let _ = fs::remove_file(db.with_file_name(side));
        }
        fs::copy(
            fixture_dir().join(format!("server-data/projects/{FIXTURE_ID}/project.fdb")),
            &db,
        )
        .unwrap();
    }
}

fn hash(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

fn read_only(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn pragma(conn: &Connection, name: &str) -> i64 {
    conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get(0))
        .unwrap()
}

fn columns(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn schema(conn: &Connection) -> Vec<(String, String)> {
    let mut stmt = conn
        .prepare("SELECT name, COALESCE(sql, '') FROM sqlite_master ORDER BY name")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .ok()
}

/// Every pre-migration backup file name, sorted.
fn backup_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("pre-migrate-"))
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

/// A fresh project (at `DB_VERSION`), closed, with its database path.
fn fresh() -> (TempDir, PathBuf, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("server-data");
    let dir = tmp.path().join("Проект 1");
    let store = Store::create(&data, &dir, "Demo", Rational::from_int(30), None).unwrap();
    let db = store.db_path().to_path_buf();
    drop(store);
    (tmp, data, dir, db)
}

fn code(r: Result<Store, StoreError>) -> String {
    r.map(|_| ()).unwrap_err().code().to_string()
}

#[test]
fn sp2_fixture_migrates_to_identical_state() {
    let sp2 = Sp2::new();
    let expected: serde_json::Value =
        serde_json::from_slice(&fs::read(sp2.tmp.path().join("expected_v2.json")).unwrap())
            .unwrap();
    let store = sp2.open().unwrap();
    let (rev, head) = store.snapshot(MAIN).unwrap();
    assert_eq!(rev, expected["rev"].as_u64().unwrap());
    assert_eq!(
        serde_json::to_value(&head).unwrap(),
        current(&expected["project"])
    );
    drop(store);

    let conn = read_only(&sp2.db());
    assert_eq!(pragma(&conn, "user_version"), i64::from(DB_VERSION));
    assert_eq!(pragma(&conn, "application_id"), i64::from(APPLICATION_ID));
    assert!(!columns(&conn, "txs").contains(&"json".to_string()));
    // Migrations 0002 to 0018 run after 0001.
    assert_eq!(meta(&conn, "formatVersion").as_deref(), Some("18"));
    assert_eq!(meta(&conn, "minReaderVersion").as_deref(), Some("18"));
    assert!(
        meta(&conn, "lastOpenedBy")
            .unwrap()
            .starts_with("finisher/")
    );
    let mut stmt = conn
        .prepare(
            "SELECT seq, branch, tx_id, kind, record_bytes, tx_hash, parent_hash, epoch, exported,
                    schema_version, author, committed_at FROM txs ORDER BY seq",
        )
        .unwrap();
    let rows: Vec<_> = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Vec<u8>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, i64>(11)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len() as u64, rev);
    let mut parent: Option<String> = None;
    for (i, row) in rows.iter().enumerate() {
        let (
            seq,
            branch,
            tx_id,
            kind,
            bytes,
            tx_hash,
            parent_hash,
            epoch,
            exported,
            sv,
            author,
            at,
        ) = row;
        assert_eq!(*seq, i as i64 + 1);
        assert_eq!(branch, MAIN);
        assert_eq!(kind, "edit");
        assert_eq!(*tx_hash, hash(bytes), "seq {seq}");
        assert_eq!(*parent_hash, parent, "seq {seq}");
        assert_eq!((*epoch, *exported), (0, 0));
        // The bytes stay as 0001 wrote them (schema 1, `clip.*` ops); readers upcast them.
        let raw: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(raw["schemaVersion"], 1);
        let record = upcast_record(raw.clone()).unwrap();
        assert_eq!(
            raw["intent"]["ops"].as_array().unwrap().len(),
            record.intent.ops.len()
        );
        assert_eq!(record.tx_id, *tx_id);
        assert_eq!(record.seq, *seq as u64);
        assert_eq!(record.kind, RecordKind::Edit);
        // Sub-project 2 wrote schema 1; the bytes stay as written (read as v2 by upcasting).
        assert_eq!(record.schema_version, SCHEMA_VERSION);
        assert_eq!(*sv, 1);
        assert_eq!(record.parent_hash, parent);
        assert_eq!(record.author, "fixture");
        assert_eq!(record.author, *author);
        assert_eq!(record.committed_at, *at);
        assert!(*at > 1_700_000_000_000, "committed_at is unix millis");
        assert_eq!(record.intent.tx_id, *tx_id);
        assert_eq!(
            record.resolved,
            resolve_ops(&record.intent.ops, &record.bindings).unwrap()
        );
        assert!(!record.inverse.is_empty());
        parent = Some(tx_hash.clone());
    }
    assert_eq!(rows[0].6, None);
}

/// U2 stage 1 re-bless of `commit_after_migration_continues_the_chain`: a migrated database
/// belongs to an old layout (every migration meets one, spec §4.9.5), so a commit after the
/// migration is refused `OLD_LAYOUT` and the chain stays as migrated. The chain of a current
/// project is `store.rs`'s.
#[test]
fn commit_after_migration_is_refused_old_layout() {
    let sp2 = Sp2::new();
    let mut store = sp2.open().unwrap();
    let (rev, _) = store.snapshot(MAIN).unwrap();
    let err = store
        .commit(Tx {
            tx_id: "01JD0000000000000000000001".into(),
            author: "test".into(),
            branch: MAIN.into(),
            base_rev: rev,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![
                fin_core::AssetAdd::media(
                    "$a",
                    fin_core::AssetLocation::project("media/b.mov"),
                    Rational::from_int(5),
                    None,
                    Some(fin_core::AudioInfo {
                        sample_rate: 48_000,
                        channels: 2,
                    }),
                    "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
                )
                .into(),
            ],
        })
        .unwrap_err();
    let err = fin_core::CoreError::from(err);
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "OLD_LAYOUT");
    drop(store);
    let conn = read_only(&sp2.db());
    let max: i64 = conn
        .query_row("SELECT MAX(seq) FROM txs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(max as u64, rev, "nothing appended");
    drop(conn);
    // Reopening replays the whole history again.
    let store = sp2.open().unwrap();
    assert_eq!(store.head(MAIN), rev);
}

#[test]
fn fresh_and_migrated_schemas_match() {
    let (_tmp, _data, _dir, fresh_db) = fresh();
    let sp2 = Sp2::new();
    drop(sp2.open().unwrap());
    let a = read_only(&fresh_db);
    let b = read_only(&sp2.db());
    assert_eq!(schema(&a), schema(&b));
    assert_eq!(pragma(&a, "application_id"), i64::from(APPLICATION_ID));
    assert_eq!(pragma(&a, "user_version"), i64::from(DB_VERSION));
    for table in ["segments", "lease_state", "quarantine"] {
        assert!(!columns(&a, table).is_empty(), "{table}");
    }
    assert_eq!(meta(&a, "formatVersion").as_deref(), Some("18"));
    assert_eq!(meta(&a, "minReaderVersion").as_deref(), Some("18"));
    let created_by = meta(&a, "createdBy").unwrap();
    assert_eq!(
        created_by,
        format!("finisher/{}", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(meta(&a, "lastOpenedBy"), Some(created_by));
}

#[test]
fn migration_backs_up_first() {
    let sp2 = Sp2::new();
    assert!(backup_names(&sp2.backups()).is_empty());
    drop(sp2.open().unwrap());
    let names = backup_names(&sp2.backups());
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].starts_with("pre-migrate-0-18-"), "{names:?}");
    assert!(names[0].ends_with(".fdb"), "{names:?}");
    // The backup is the database as it was before the first step.
    let conn = read_only(&sp2.backups().join(&names[0]));
    assert_eq!(pragma(&conn, "user_version"), 0);
    assert!(columns(&conn, "txs").contains(&"json".to_string()));
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM txs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 205);
    // Opening an up-to-date database takes no backup.
    drop(sp2.open().unwrap());
    assert_eq!(backup_names(&sp2.backups()).len(), 1);
}

#[test]
fn fresh_project_has_no_backups() {
    let (_tmp, data, dir, db) = fresh();
    drop(Store::open(&data, &dir).unwrap());
    assert!(backup_names(&db.parent().unwrap().join("backups")).is_empty());
}

fn sidecars(db: &Path) -> Vec<String> {
    ["project.fdb-wal", "project.fdb-shm", "project.fdb-journal"]
        .into_iter()
        .filter(|side| db.with_file_name(side).exists())
        .map(String::from)
        .collect()
}

/// A fresh project whose database is switched to `journal` mode and then changed by `sql`,
/// opened once per mode: the refusal must leave the file byte-identical and create no
/// `-wal`/`-shm`. In `DELETE` mode a read-write open would rewrite header bytes 18–19 (WAL).
fn refused(sql: &str) -> Vec<fin_core::CoreError> {
    ["DELETE", "WAL"]
        .into_iter()
        .map(|journal| {
            let (_tmp, data, dir, db) = fresh();
            let conn = Connection::open(&db).unwrap();
            let mode: String = conn
                .query_row(&format!("PRAGMA journal_mode = {journal}"), [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert!(mode.eq_ignore_ascii_case(journal));
            conn.execute_batch(sql).unwrap();
            drop(conn);
            assert_eq!(sidecars(&db), Vec::<String>::new(), "{journal}");
            let before = fs::read(&db).unwrap();
            let err = Store::open(&data, &dir).unwrap_err();
            assert!(fs::read(&db).unwrap() == before, "{journal}: file changed");
            assert_eq!(sidecars(&db), Vec::<String>::new(), "{journal}");
            assert!(backup_names(&db.parent().unwrap().join("backups")).is_empty());
            fin_core::CoreError::from(err)
        })
        .collect()
}

/// Arch D39 (plan arch-schema9 Task 4): a newer database whose `minReaderVersion` this code
/// meets opens as it is (its newer tables are ones this code does not read): never migrated,
/// backed up or re-stamped.
#[test]
fn newer_db_with_a_readable_floor_opens_untouched() {
    for newer in [DB_VERSION + 1, 99] {
        let (_tmp, data, dir, db) = fresh();
        // What an additive step adds: a derived table this code does not read, with a row.
        Connection::open(&db)
            .unwrap()
            .execute_batch(&format!(
                "PRAGMA user_version = {newer};
                 CREATE TABLE future_index (k TEXT PRIMARY KEY, v TEXT NOT NULL);
                 INSERT INTO future_index VALUES ('sentinel', 'kept');"
            ))
            .unwrap();
        let s = Store::open(&data, &dir).unwrap();
        drop(s);
        let c = read_only(&db);
        assert_eq!(pragma(&c, "user_version"), i64::from(newer));
        let kept: String = c
            .query_row("SELECT v FROM future_index WHERE k = 'sentinel'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(kept, "kept");
        assert_eq!(meta(&c, "minReaderVersion"), Some(DB_VERSION.to_string()));
        assert_eq!(meta(&c, "formatVersion"), Some(DB_VERSION.to_string()));
        assert!(backup_names(&db.parent().unwrap().join("backups")).is_empty());
    }
}

/// A newer database whose floor is above this code is `DB_TOO_NEW` naming both, untouched.
#[test]
fn newer_db_with_a_floor_above_is_refused() {
    let up = DB_VERSION + 1;
    for e in refused(&format!(
        "PRAGMA user_version = {up}; UPDATE meta SET value = '{up}' WHERE key = 'minReaderVersion'"
    )) {
        assert_eq!(e.code, "DB_TOO_NEW");
        assert_eq!(e.details["dbVersion"], up);
        assert_eq!(e.details["minReaderVersion"], up);
        assert_eq!(e.details["supported"], DB_VERSION);
        assert!(e.fix.is_some());
    }
    // No floor at all: the floor is the version.
    for e in refused(&format!(
        "PRAGMA user_version = {up}; DELETE FROM meta WHERE key = 'minReaderVersion'"
    )) {
        assert_eq!(e.code, "DB_TOO_NEW");
        assert_eq!(
            (&e.details["dbVersion"], &e.details["minReaderVersion"]),
            (&up.into(), &up.into())
        );
    }
}

#[test]
fn min_reader_too_new_is_refused() {
    for e in refused("UPDATE meta SET value = '99' WHERE key = 'minReaderVersion'") {
        assert_eq!(e.code, "DB_TOO_NEW");
        assert_eq!(e.details["minReaderVersion"], 99);
        assert_eq!(e.details["dbVersion"], DB_VERSION);
        assert_eq!(e.details["supported"], DB_VERSION);
    }
}

#[test]
fn foreign_application_id_is_refused() {
    // Another application's database that happens to have our tables: refused untouched.
    for e in refused(
        "PRAGMA application_id = 1234; UPDATE meta SET value = 'someone-else' WHERE key = 'projectId'",
    ) {
        assert_eq!(e.code, "NOT_A_PROJECT_DB");
    }
    // Our own database whose 4 application-id header bytes are damaged (its meta still says
    // it is this project's): rebuilt, the old file kept (plan Task 12 re-review).
    let (_tmp, data, dir, db) = fresh();
    Connection::open(&db)
        .unwrap()
        .execute_batch("PRAGMA application_id = 1234")
        .unwrap();
    let s = Store::open(&data, &dir).unwrap();
    assert_eq!(s.last_rebuild().unwrap().reason, "corrupt");
}

#[test]
fn foreign_sqlite_is_refused() {
    let (_tmp, data, dir, db) = fresh();
    for side in ["project.fdb-wal", "project.fdb-shm"] {
        let _ = fs::remove_file(db.with_file_name(side));
    }
    fs::remove_file(&db).unwrap();
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch("CREATE TABLE notes (body TEXT); INSERT INTO notes VALUES ('hi');")
        .unwrap();
    drop(conn);
    let before = fs::read(&db).unwrap();
    let e = Store::open(&data, &dir).unwrap_err();
    assert_eq!(e.code(), "NOT_A_PROJECT_DB", "{e}");
    assert!(fs::read(&db).unwrap() == before, "file changed");
    assert_eq!(sidecars(&db), Vec::<String>::new());

    // Not SQLite at all, at our own database path: damage, so it is rebuilt from the folder
    // and the file kept as it was (plan Task 12 review).
    let junk = b"definitely not a database, just some bytes in a file";
    fs::write(&db, junk).unwrap();
    let s = Store::open(&data, &dir).unwrap();
    let r = s.last_rebuild().expect("rebuilt");
    assert_eq!(r.reason, "corrupt");
    assert_eq!(fs::read(r.corrupt_copy.as_ref().unwrap()).unwrap(), junk);
}

/// A database another connection holds open in WAL mode (its `-wal` has frames not yet in the
/// main file) is read through the WAL: a refusal written only to the WAL is still seen.
#[test]
fn refusal_sees_uncheckpointed_wal() {
    let (_tmp, data, dir, db) = fresh();
    let holder = Connection::open(&db).unwrap();
    holder
        .execute_batch(
            "PRAGMA wal_autocheckpoint = 0; PRAGMA user_version = 99;
             UPDATE meta SET value = '99' WHERE key = 'minReaderVersion';",
        )
        .unwrap();
    assert!(db.with_file_name("project.fdb-wal").exists());
    assert_eq!(code(Store::open(&data, &dir)), "DB_TOO_NEW");
    drop(holder);
}

#[test]
fn corrupt_record_bytes_are_invalid_format() {
    let sp2 = Sp2::new();
    drop(sp2.open().unwrap());
    Connection::open(sp2.db())
        .unwrap()
        .execute(
            "UPDATE txs SET record_bytes = X'7B6E6F74206A736F6E' WHERE seq = 204",
            [],
        )
        .unwrap();
    let e = fin_core::CoreError::from(sp2.open().unwrap_err());
    assert_eq!(e.code, "INVALID_FORMAT");
    assert_eq!(e.details["seq"], 204);
    assert_eq!(e.details["kind"], "record");
}

#[test]
fn failed_step_rolls_back() {
    let sp2 = Sp2::new();
    let before = schema(&read_only(&sp2.db()));
    fin_store::fail_next_migration_step();
    assert_eq!(code(sp2.open()), "TEST_FAULT");
    let conn = read_only(&sp2.db());
    assert_eq!(pragma(&conn, "user_version"), 0);
    assert_eq!(pragma(&conn, "application_id"), 0);
    assert_eq!(schema(&conn), before);
    assert!(columns(&conn, "txs").contains(&"json".to_string()));
    assert_eq!(meta(&conn, "formatVersion"), None);
    drop(conn);
    // Without the fault, the same database migrates.
    let store = sp2.open().unwrap();
    assert_eq!(store.head(MAIN), 205);
}

#[test]
fn pre_migration_backups_keep_three() {
    let sp2 = Sp2::new();
    let mut seen = Vec::new();
    for _ in 0..4 {
        sp2.reset_db();
        let before = backup_names(&sp2.backups());
        drop(sp2.open().unwrap());
        let after = backup_names(&sp2.backups());
        let new: Vec<_> = after
            .iter()
            .filter(|n| !before.contains(n))
            .cloned()
            .collect();
        assert_eq!(new.len(), 1, "{before:?} -> {after:?}");
        seen.push(new[0].clone());
    }
    let mut newest = seen[1..].to_vec();
    newest.sort();
    assert_eq!(backup_names(&sp2.backups()), newest);
}

/// Backups dated in the future (a clock that was ahead) never cause the one just taken to be
/// pruned; names that are not strict pre-migration backups are never touched.
#[test]
fn prune_never_deletes_the_new_backup() {
    let sp2 = Sp2::new();
    let dir = sp2.backups();
    fs::create_dir_all(&dir).unwrap();
    let future = [
        "pre-migrate-0-1-20990101T000000000Z.fdb",
        "pre-migrate-0-1-20990102T000000000Z.fdb",
        "pre-migrate-0-1-20990103T000000000Z.fdb",
    ];
    let foreign = [
        "pre-migrate-0-1-junk.fdb",
        "pre-migrate-0-1-19990101T000000000Z.fdb.bak",
        "pre-migrate-x-1-19990101T000000000Z.fdb",
        "pre-migrate-0-1-1999010T1000000000Z.fdb",
        // Valid UTF-8, 19 bytes, a non-ASCII timestamp character (review #37: a panic).
        "pre-migrate-1-2-1234567\u{e9}123456789Z.fdb",
        "notes.txt",
    ];
    for name in future.iter().chain(&foreign) {
        fs::write(dir.join(name), b"").unwrap();
    }
    drop(sp2.open().unwrap());
    let left = backup_names(&dir);
    let new: Vec<_> = left
        .iter()
        .filter(|n| !future.contains(&n.as_str()) && !foreign.contains(&n.as_str()))
        .collect();
    assert_eq!(new.len(), 1, "{left:?}");
    // The new one plus the two newest others.
    assert!(!dir.join(future[0]).exists(), "{left:?}");
    assert!(dir.join(future[1]).exists() && dir.join(future[2]).exists());
    for name in foreign {
        assert!(dir.join(name).exists(), "{name}");
    }
}

/// Once the new backup is durable, failing to prune an old one does not fail the migration.
#[test]
fn prune_failure_does_not_abort_migration() {
    let sp2 = Sp2::new();
    let dir = sp2.backups();
    // A directory with a backup's name cannot be removed as a file.
    fs::create_dir_all(dir.join("pre-migrate-0-1-20000101T000000000Z.fdb")).unwrap();
    for name in [
        "pre-migrate-0-1-20000102T000000000Z.fdb",
        "pre-migrate-0-1-20000103T000000000Z.fdb",
    ] {
        fs::write(dir.join(name), b"").unwrap();
    }
    let store = sp2.open().unwrap();
    assert_eq!(store.head(MAIN), 205);
    assert!(dir.join("pre-migrate-0-1-20000101T000000000Z.fdb").is_dir());
}

/// Temp files a crashed backup left behind are removed at the next migration once they are
/// older than ten minutes; younger ones may belong to a backup in progress.
#[test]
fn stale_backup_temps_are_cleaned() {
    let sp2 = Sp2::new();
    let dir = sp2.backups();
    fs::create_dir_all(&dir).unwrap();
    let old = dir.join(".~fin-01JC0000000000000000000000.tmp");
    let young = dir.join(".~fin-01JC0000000000000000000001.tmp");
    fs::write(&old, b"partial").unwrap();
    fs::write(&young, b"partial").unwrap();
    let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(hour_ago)
        .unwrap();
    drop(sp2.open().unwrap());
    assert!(!old.exists());
    assert!(young.exists());
}

/// Migration 0001 is frozen at schema v1: its output for the fixture is pinned. The final
/// `tx_hash` covers every record's bytes through the `parentHash` chain.
#[test]
fn migration_0001_output_is_pinned() {
    let sp2 = Sp2::new();
    drop(sp2.open().unwrap());
    let conn = read_only(&sp2.db());
    let last: String = conn
        .query_row(
            "SELECT tx_hash FROM txs ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(last, GOLDEN_LAST_TX_HASH);
}

const GOLDEN_LAST_TX_HASH: &str =
    "blake3:4e6755bc3ae846cec660a6bef924520123073bca9042aa95d3f35f39409c2139";

/// The frozen migration's records are the SP2 rows: up to 4B a 4A commit wrote them byte
/// for byte (`encode_record`); from 4C, which writes schema 2, each migrated record read as
/// every reader reads it (`upcast_record`) equals the SP2 row upcast the same way (its tx,
/// inverse, bindings and time in a v1 record), and its `resolved` is its intent resolved.
#[test]
fn migration_0001_matches_encode_record() {
    let sp2 = Sp2::new();
    let old = read_only(&sp2.db());
    let mut stmt = old
        .prepare("SELECT rev, json, inverse, bindings, committed_at FROM txs ORDER BY rev")
        .unwrap();
    let rows: Vec<(i64, String, String, String, i64)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    drop(stmt);
    drop(old);
    drop(sp2.open().unwrap());
    let conn = read_only(&sp2.db());
    let mut stmt = conn
        .prepare("SELECT record_bytes FROM txs ORDER BY seq")
        .unwrap();
    let got: Vec<Vec<u8>> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(got.len(), rows.len());
    for (bytes, (rev, json, inverse, bindings, committed_at)) in got.iter().zip(rows) {
        let raw: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        let intent: serde_json::Value = serde_json::from_str(&json).unwrap();
        let v1 = serde_json::json!({
            "txId": intent["txId"], "seq": rev, "kind": "edit", "schemaVersion": 1,
            "parentHash": raw["parentHash"], "author": intent["author"],
            "committedAt": committed_at, "intent": intent, "resolved": raw["resolved"],
            "inverse": serde_json::from_str::<serde_json::Value>(&inverse).unwrap(),
            "bindings": serde_json::from_str::<serde_json::Value>(&bindings).unwrap(),
        });
        let want = upcast_record(v1).unwrap();
        let up = upcast_record(raw).unwrap();
        assert_eq!(up, want, "seq {rev}");
        assert_eq!(
            up.resolved,
            resolve_ops(&up.intent.ops, &up.bindings).unwrap()
        );
    }
}

/// The read-only check builds a `file:` URI: spaces, non-ASCII, `#` and `%` in the server
/// data path still open the right file, and nothing is created beside it.
#[test]
fn check_handles_awkward_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("Sërver data #1 %41 Мой");
    let dir = tmp.path().join("Проект 1");
    let db = Store::create(&data, &dir, "Demo", Rational::from_int(30), None)
        .unwrap()
        .db_path()
        .to_path_buf();
    Connection::open(&db)
        .unwrap()
        .execute_batch(
            "PRAGMA user_version = 99; UPDATE meta SET value = '99' WHERE key = 'minReaderVersion'",
        )
        .unwrap();
    assert_eq!(sidecars(&db), Vec::<String>::new());
    assert_eq!(code(Store::open(&data, &dir)), "DB_TOO_NEW");
    assert_eq!(sidecars(&db), Vec::<String>::new());
}

/// Every row of `table`, each column as text, in rowid order.
fn rows(conn: &Connection, table: &str) -> Vec<Vec<Option<String>>> {
    let n = columns(conn, table).len();
    let mut stmt = conn
        .prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))
        .unwrap();
    stmt.query_map([], |r| {
        (0..n)
            .map(|i| {
                Ok(match r.get_ref(i)? {
                    rusqlite::types::ValueRef::Null => None,
                    rusqlite::types::ValueRef::Integer(v) => Some(v.to_string()),
                    rusqlite::types::ValueRef::Real(v) => Some(v.to_string()),
                    rusqlite::types::ValueRef::Text(t) | rusqlite::types::ValueRef::Blob(t) => {
                        Some(hash(t))
                    }
                })
            })
            .collect()
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// What the frozen migrations from a fixture's database leave (plan 4C Decision 3, plan 5E
/// Decision 4, spec §5.12.2, §5.13): the fixture opened, migrated from `from` to version 18:
/// `user_version` 18, the version `meta` keys `"18"`, the tables of before plus `added` only, and
/// every stored record, diff, snapshot and branch row as stored.
fn assert_frozen_from(data: &Path, folder: &Path, from: i64, added: &[&str]) {
    let id = fin_store::read_project_file(folder).unwrap().id;
    let db = db_path(data, &id);
    let before = read_only(&db);
    assert_eq!(pragma(&before, "user_version"), from);
    let (schema_before, txs, snapshots, branches) = (
        schema(&before),
        rows(&before, "txs"),
        rows(&before, "snapshots"),
        rows(&before, "branches"),
    );
    drop(before);
    let opts = OpenOptions {
        relocate: true,
        ..OpenOptions::default()
    };
    drop(Store::open_with(data, folder, opts).unwrap());
    let conn = read_only(&db);
    assert_eq!(pragma(&conn, "user_version"), 18);
    assert_eq!(meta(&conn, "formatVersion").as_deref(), Some("18"));
    assert_eq!(meta(&conn, "minReaderVersion").as_deref(), Some("18"));
    let mut want: Vec<String> = schema_before.iter().map(|(n, _)| n.clone()).collect();
    want.extend(added.iter().map(|n| n.to_string()));
    want.sort();
    let have: Vec<String> = schema(&conn).into_iter().map(|(n, _)| n).collect();
    assert_eq!(have, want, "only the drops index is added");
    for (name, sql) in &schema_before {
        // 0012 adds the kind columns of `snapshots` (as a fresh database has them).
        let sql = if name == "snapshots" {
            sql.replace(
                "json TEXT NOT NULL,",
                "json TEXT NOT NULL, model_version INTEGER, partial INTEGER,",
            )
        } else {
            sql.clone()
        };
        assert!(
            schema(&conn).contains(&(name.clone(), sql)),
            "{name} unchanged"
        );
    }
    assert_eq!(rows(&conn, "txs"), txs, "records and diffs as stored");
    let stored: Vec<Vec<Option<String>>> = rows(&conn, "snapshots")
        .into_iter()
        .map(|mut r| {
            let kind = r.split_off(3);
            assert!(kind.iter().all(Option::is_some), "kind columns filled");
            r
        })
        .collect();
    assert_eq!(stored, snapshots, "snapshots as stored");
    assert_eq!(rows(&conn, "branches"), branches);
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM drops", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0, "no drop record before 5E");
    let names = backup_names(&db.parent().unwrap().join("backups"));
    let prefix = format!("pre-migrate-{from}-18-");
    assert!(
        names.len() == 1 && names[0].starts_with(&prefix),
        "{names:?}"
    );
}

/// What 0004 and 0011 add (5E's drops, U2 stage 1's per-namespace counters), 0012 (the
/// index of records by model version, the index and trigger of the snapshots' kind columns),
/// 0014 (the `present` indexes) and 0016 (U2 stage 3's `lease_branches`).
const ADDED: &[&str] = &[
    "drops",
    "drops_at",
    "id_counters",
    "lease_branches",
    "sqlite_autoindex_lease_branches_1",
    "snapshots_json",
    "snapshots_kind",
    "sqlite_autoindex_drops_1",
    "record_links_present",
    "record_links_present_from",
    "sqlite_autoindex_id_counters_1",
    "txs_newer",
];

/// Migrations 0003 (4C's version bump), 0004 (5E's `drops` index), 0005 (the
/// stable-keyframe-ids bump), 0006 (the model-v4 bump), 0007 (the model-v5 bump), 0008 (the
/// model-v6 bump), 0009 (the model-v7 bump), 0010 (the model-v8 bump), 0011 (U2's
/// namespaces), 0012 (the model-v9 bump), 0013 (U2 stage 2), 0014 (#639), 0015 (the
/// model-v11 bump), 0016 (U2 stage 3) and 0017 (the model-v13 bump) are frozen: on the 4B fixture (a v2 database) they
/// add exactly the tables and indexes in `ADDED` and change nothing else.
#[test]
fn migrations_0003_to_0018_are_frozen() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, folder) = integration_support::fixture_4b(tmp.path());
    assert_frozen_from(&data, &folder, 2, ADDED);
}

/// Migrations 0004 to 0018 are frozen: on the 4C fixture (a v3 database) they add exactly
/// the tables and indexes in `ADDED` and change nothing else.
#[test]
fn migrations_0004_to_0018_are_frozen() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, folder) = integration_support::fixture_4c(tmp.path());
    assert_frozen_from(&data, &folder, 3, ADDED);
}

/// Migrations 0005 to 0018: a 5E database (version 4) becomes version 18 with only the
/// version keys changed.
#[test]
fn migration_0005_from_a_v4_database() {
    bump_only_from(4);
}

/// Migrations 0006 to 0018 (spec §5.13): a keyframe-ids database (version 5) becomes version
/// 18 with only the version keys changed.
#[test]
fn migration_0006_from_a_v5_database() {
    bump_only_from(5);
}

/// Migrations 0007 to 0018 (plan 6B-1 Task 11): a model-v4 database (version 6) becomes
/// version 18 with only the version keys changed.
#[test]
fn migration_0007_from_a_v6_database() {
    bump_only_from(6);
}

/// Migrations 0008 to 0018 (plan 6C Task 5): a model-v5 database (version 7) becomes version
/// 18 with only the version keys changed.
#[test]
fn migration_0008_from_a_v7_database() {
    bump_only_from(7);
}

/// Migrations 0009 to 0018 (plan 6D Task 4): a model-v6 database (version 8) becomes version
/// 18 with only the version keys changed (a database with `id_counters` already, as a fresh one
/// has it).
#[test]
fn migration_0009_from_a_v8_database() {
    bump_only_from(8);
}

/// Migrations 0010 to 0018 (plan 7G Task 9, version only): a model-v7 database (version 9)
/// becomes version 18 with only the version keys changed.
#[test]
fn migration_0010_from_a_v9_database() {
    bump_only_from(9);
}

/// Migrations 0011 to 0018 (U2 stage 1, spec 4 §4.9.5): an `asset.update` database (version
/// 10) becomes version 18.
#[test]
fn migration_0011_from_a_v10_database() {
    bump_only_from(10);
}

/// Migrations 0012 to 0018 (plan arch-schema9 Task 8): a model-v8 database (version 11)
/// becomes version 18 with only the version keys changed (a fresh database has `txs_newer`).
#[test]
fn migration_0012_from_a_v11_database() {
    bump_only_from(11);
}

/// Migrations 0013 (U2 stage 2, spec 4 §4.9.5, version only), 0014, 0015 and 0016: a model-v9
/// database (version 12) becomes version 18 with only the version keys changed (a fresh
/// database has `record_links_present` and `lease_branches`).
#[test]
fn db_version_only_migration() {
    bump_only_from(12);
}

/// Migration 0014 (#639, the `present` mark): a version-13 database becomes version 18 with the
/// version keys and the partial index `record_links_present`, nothing else; the marks along a
/// lineage are read through it.
#[test]
fn migration_0014_adds_the_present_index() {
    bump_only_from(13);
    let (_tmp, data, dir, db) = fresh();
    Connection::open(&db)
        .unwrap()
        .execute_batch(
            "DROP INDEX record_links_present; DROP INDEX record_links_present_from; \
             PRAGMA user_version = 13; \
             UPDATE meta SET value = '13' WHERE key IN ('formatVersion', 'minReaderVersion');",
        )
        .unwrap();
    drop(Store::open(&data, &dir).unwrap());
    let conn = read_only(&db);
    assert_eq!(pragma(&conn, "user_version"), 18);
    let plan: Vec<String> = conn
        .prepare(
            "EXPLAIN QUERY PLAN SELECT targets FROM record_links
             WHERE kind = 'present' AND branch = ?1 AND seq > ?2 AND seq <= ?3 ORDER BY seq",
        )
        .unwrap()
        .query_map(rusqlite::params!["main", 0, 10], |r| r.get::<_, String>(3))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(
        plan.iter().any(|p| p.contains("record_links_present")),
        "{plan:?}"
    );
    let from: Vec<String> = conn
        .prepare(
            "EXPLAIN QUERY PLAN SELECT branch, targets FROM record_links
             WHERE kind = 'present' AND from_branch = ?1",
        )
        .unwrap()
        .query_map(rusqlite::params!["br1"], |r| r.get::<_, String>(3))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(
        from.iter().any(|p| p.contains("record_links_present_from")),
        "{from:?}"
    );
}

/// Fourth review of arch-schema9 batch 1 (P2): a database at version 12 has `txs_newer`,
/// fresh or migrated from 11, and the probe for a branch's records above this model version
/// (`branch::lineage::read_mark`) reads it instead of every row of the branch.
#[test]
fn a_db_12_database_indexes_records_by_model_version() {
    let (_tmp, data, dir, db) = fresh();
    let has = |c: &rusqlite::Connection| -> bool {
        c.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'txs_newer'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
            == 1
    };
    assert!(has(&read_only(&db)), "a fresh database");
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "DROP INDEX txs_newer; PRAGMA user_version = 11; \
             UPDATE meta SET value = '11' WHERE key IN ('formatVersion', 'minReaderVersion');",
        )
        .unwrap();
    }
    drop(Store::open(&data, &dir).unwrap());
    let conn = read_only(&db);
    assert!(has(&conn), "migrated from 11");
    let plan: Vec<String> = conn
        .prepare(
            "EXPLAIN QUERY PLAN SELECT seq, record_bytes FROM txs WHERE branch = ?1
             AND schema_version > ?4 AND +seq > ?2 AND +seq <= ?3 ORDER BY seq",
        )
        .unwrap()
        .query_map(rusqlite::params!["main", 0, 10, 9], |r| {
            r.get::<_, String>(3)
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(plan.iter().any(|p| p.contains("txs_newer")), "{plan:?}");
}

/// A fresh database set back to version `from` (header and `meta`) opens at version 18, with
/// its tables and rows as they were and a `pre-migrate-<from>-18-` backup.
fn bump_only_from(from: u32) {
    let (_tmp, data, dir, db) = fresh();
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA user_version = {from}; \
             UPDATE meta SET value = '{from}' WHERE key IN ('formatVersion', 'minReaderVersion');"
        ))
        .unwrap();
    }
    let before = read_only(&db);
    let (schema_before, txs, snapshots) = (
        schema(&before),
        rows(&before, "txs"),
        rows(&before, "snapshots"),
    );
    drop(before);
    drop(Store::open(&data, &dir).unwrap());
    let conn = read_only(&db);
    assert_eq!(pragma(&conn, "user_version"), 18);
    assert_eq!(meta(&conn, "formatVersion").as_deref(), Some("18"));
    assert_eq!(meta(&conn, "minReaderVersion").as_deref(), Some("18"));
    assert_eq!(schema(&conn), schema_before);
    assert_eq!(rows(&conn, "txs"), txs);
    assert_eq!(rows(&conn, "snapshots"), snapshots);
    let names = backup_names(&db.parent().unwrap().join("backups"));
    assert!(
        names
            .iter()
            .any(|n| n.starts_with(&format!("pre-migrate-{from}-18-"))),
        "{names:?}"
    );
}

/// Migration 0015 (#724, `track.closeRange`, version only): a version-14 database becomes
/// version 18 with only the version keys changed.
#[test]
fn migration_0015_from_a_v14_database() {
    bump_only_from(14);
}

/// Migration 0017 (#728, the merge-source bump, version only): a version-16 database becomes
/// version 18 with only the version keys changed.
#[test]
fn migration_0017_from_a_v16_database() {
    bump_only_from(16);
}

/// Migration 0018 (6E Task 28, the `item.relink` bump, version only): a version-17 database
/// becomes version 18 with only the version keys changed.
#[test]
fn migration_0018_from_a_v17_database() {
    bump_only_from(17);
}

/// Migration 0016 (U2 stage 3, spec 4 §4.9.5): a version-15 database becomes version 18 (0017 and 0018
/// after it) with the version keys and the table `lease_branches(branch TEXT PRIMARY KEY, epoch INTEGER NOT
/// NULL)`, empty, nothing else (no `run`, no `released`: the folder's record is the authority).
#[test]
fn migration_0016_adds_lease_branches() {
    assert_eq!(DB_VERSION, 18);
    bump_only_from(15);
    let (_tmp, data, dir, db) = fresh();
    let fresh_schema = schema(&read_only(&db));
    let table = |s: &[(String, String)]| -> Option<String> {
        s.iter()
            .find(|(n, _)| n == "lease_branches")
            .map(|(_, sql)| sql.clone())
    };
    assert_eq!(
        table(&fresh_schema).as_deref(),
        Some("CREATE TABLE lease_branches (branch TEXT PRIMARY KEY, epoch INTEGER NOT NULL)")
    );
    Connection::open(&db)
        .unwrap()
        .execute_batch(
            "DROP TABLE lease_branches; PRAGMA user_version = 15; \
             UPDATE meta SET value = '15' WHERE key IN ('formatVersion', 'minReaderVersion');",
        )
        .unwrap();
    drop(Store::open(&data, &dir).unwrap());
    let conn = read_only(&db);
    assert_eq!(pragma(&conn, "user_version"), 18);
    assert_eq!(meta(&conn, "minReaderVersion").as_deref(), Some("18"));
    assert_eq!(schema(&conn), fresh_schema, "as a fresh database has it");
    assert_eq!(columns(&conn, "lease_branches"), ["branch", "epoch"]);
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM lease_branches", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0, "no floor before stage 3");
}

/// A database with the `item.relink` bump (6E Task 28) says `user_version` 18 and
/// `minReaderVersion` "18", so a reader before it (N = 17) refuses it (`DB_TOO_NEW`, untouched;
/// `migrations::m0016_branch_leases::tests` pins an earlier step with its old constant). Shown
/// here one version up, through the refusal helper: this reader (N = 18) refuses a breaking
/// version 19. Since arch D39 the floor decides, not the version: a version 19 at floor 18
/// opens (`newer_db_with_a_readable_floor_opens_untouched`).
#[test]
fn db_v18_is_refused_by_a_v17_reader() {
    let (_tmp, _data, _dir, db) = fresh();
    let conn = read_only(&db);
    assert_eq!(pragma(&conn, "user_version"), 18);
    assert_eq!(meta(&conn, "minReaderVersion").as_deref(), Some("18"));
    drop(conn);
    assert_eq!(DB_VERSION, 18);
    for e in refused(
        "PRAGMA user_version = 19; UPDATE meta SET value = '19' WHERE key = 'minReaderVersion'",
    ) {
        assert_eq!(e.code, "DB_TOO_NEW");
        assert_eq!(
            (
                e.details["dbVersion"].clone(),
                e.details["minReaderVersion"].clone(),
                e.details["supported"].clone()
            ),
            (19.into(), 19.into(), 18.into())
        );
    }
    for e in refused("UPDATE meta SET value = '19' WHERE key = 'minReaderVersion'") {
        assert_eq!(e.code, "DB_TOO_NEW");
        assert_eq!(e.details["minReaderVersion"], 19);
    }
}

/// A v2 golden project as this Finisher reads it: upcast to the current model (the fixtures
/// stay as written; spec §5.12.2).
fn current(v: &serde_json::Value) -> serde_json::Value {
    serde_json::to_value(fin_core::upcast_snapshot(v.clone()).unwrap()).unwrap()
}
