//! Database versioning (sub-project 4 spec §3.1).
//!
//! - The header carries `application_id` = [`APPLICATION_ID`] and `user_version` = the schema
//!   version; `meta` carries `formatVersion` and `minReaderVersion`.
//! - Version 1 is sub-project 4A ([`m0001_records`]); version 2 adds 4B's derived history
//!   tables ([`m0002_history`]); version 3 is 4C's version bump only ([`m0003_version`]);
//!   version 4 adds 5E's derived `drops` index ([`m0004_drops`]); version 5 is the
//!   stable-keyframe-ids bump (model v3, [`m0005_keyframe_ids`]); version 6 is the graphic
//!   `sourceIn` and fade-offsets bump (model v4, [`m0006_fade_offsets`]); version 7 is the
//!   `VideoInfo` display and `asset.reprobe` bump (model v5, [`m0007_video_display`]); version 8
//!   is the audio effect kinds bump (model v6, [`m0008_audio_effects`]); version 9 is the
//!   layers bump (model v7: `matte` assets, `fit`, caption animation; [`m0009_layers`]);
//!   version 10 is the `asset.update` bump (model v8, [`m0010_asset_update`]); version 11 adds
//!   the per-namespace id counters (U2 stage 1, [`m0011_namespaces`]); version 12 is the
//!   asset-location bump (model v9, arch D40, [`m0012_schema9`]); version 13 is U2 stage 2's
//!   per-branch logs bump (version only, [`m0013_branch_logs`]); version 14 is the `present`
//!   mark's bump (#639, [`m0014_present_marks`]); version 15 is the `track.closeRange` bump
//!   (model v11, #724, [`m0015_close_range`]); version 16 adds U2 stage 3's per-branch lease
//!   floor `lease_branches` ([`m0016_branch_leases`]); version 17 is the merge-source bump
//!   (model v13, #728, [`m0017_merge_source`]); version 18 is the `item.relink` bump (model
//!   v14, 6E Task 28, [`m0018_item_relink`]).
//! - The sub-project 2 layout predates both: `application_id` 0, `user_version` 0, a `meta`
//!   table and a `txs.json` column. It is version 0.
//! - [`check`] reads all of this through a read-only connection, so a database this code
//!   refuses (`DB_TOO_NEW`, `NOT_A_PROJECT_DB`) is never written to.
//! - Each step has a class (arch D39, as the model's steps in `fin_core::upgrade`): a
//!   [`StepClass::Breaking`] step raises `minReaderVersion` to its target, an
//!   [`StepClass::Additive`] one (a new derived table older code does not read) leaves it.
//!   [`check`] refuses `DB_TOO_NEW` only on a `minReaderVersion` above [`DB_VERSION`] (absent:
//!   the `user_version`); a newer `user_version` at a floor this code meets opens as it is,
//!   never migrated or re-stamped. An additive model step adds no migration; a breaking one
//!   adds a version-only breaking migration when it has no table change of its own (as
//!   [`m0003_version`] did), so older binaries fail fast. Every step names the model step it
//!   ships with (`model`), and a test holds the two tables together.
//! - Every step so far is breaking. The first additive step that adds a derived table follows
//!   the spec's D39 rule (#637) first: an older binary writes without maintaining the table, so
//!   the step marks it stale on every change to its sources and the open path catches it up.
//! - [`migrate`] backs the database up once (`VACUUM INTO`, [`crate::backup`]), then runs each
//!   step in its own `IMMEDIATE` transaction that also sets `user_version` to the step's target.
//!   A failed step rolls back whole; earlier steps stay committed.

mod m0001_records;
mod m0002_history;
mod m0003_version;
mod m0004_drops;
mod m0005_keyframe_ids;
mod m0006_fade_offsets;
mod m0007_video_display;
mod m0008_audio_effects;
mod m0009_layers;
mod m0010_asset_update;
mod m0011_namespaces;
pub(crate) mod m0012_schema9;
mod m0013_branch_logs;
pub(crate) mod m0014_present_marks;
mod m0015_close_range;
pub(crate) mod m0016_branch_leases;
mod m0017_merge_source;
mod m0018_item_relink;

use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_core::upgrade::StepClass;
use rusqlite::{
    Connection, ErrorCode, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};
use serde_json::json;

use crate::{StoreError, backup};

/// `PRAGMA application_id` of a Finisher project database: "FIN1".
pub const APPLICATION_ID: i32 = 0x4649_4E31;
/// The database schema version this code writes (`PRAGMA user_version`).
pub const DB_VERSION: u32 = 18;
/// The oldest code (by `DB_VERSION`) that can read what this code writes: the target of the
/// last breaking step.
pub(crate) const MIN_READER_VERSION: u32 = min_reader(STEPS);

/// One migration: the database at `from` → `from + 1`. `run` must not touch `user_version`;
/// the runner raises `minReaderVersion` to `from + 1` after a breaking `run` (the frozen steps
/// also write it themselves). `model`: the model step `n → n + 1` this migration ships with, if
/// any (a version-only migration exists only for one).
struct Step {
    from: u32,
    class: StepClass,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "read by the gate test that ties it to the model steps"
        )
    )]
    model: Option<u32>,
    run: fn(&Transaction<'_>) -> Result<(), StoreError>,
}

const fn breaking(
    from: u32,
    model: Option<u32>,
    run: fn(&Transaction<'_>) -> Result<(), StoreError>,
) -> Step {
    Step {
        from,
        class: StepClass::Breaking,
        model,
        run,
    }
}

const STEPS: &[Step] = &[
    breaking(0, None, m0001_records::run),
    breaking(1, None, m0002_history::run),
    breaking(2, Some(1), m0003_version::run),
    breaking(3, None, m0004_drops::run),
    breaking(4, Some(2), m0005_keyframe_ids::run),
    breaking(5, Some(3), m0006_fade_offsets::run),
    breaking(6, Some(4), m0007_video_display::run),
    breaking(7, Some(5), m0008_audio_effects::run),
    breaking(8, Some(6), m0009_layers::run),
    breaking(9, Some(7), m0010_asset_update::run),
    breaking(10, None, m0011_namespaces::run),
    breaking(11, Some(8), m0012_schema9::run),
    breaking(12, None, m0013_branch_logs::run),
    breaking(13, None, m0014_present_marks::run),
    breaking(14, Some(10), m0015_close_range::run),
    breaking(15, None, m0016_branch_leases::run),
    breaking(16, Some(12), m0017_merge_source::run),
    breaking(17, Some(13), m0018_item_relink::run),
];

const fn min_reader(steps: &[Step]) -> u32 {
    let mut floor = 0;
    let mut i = 0;
    while i < steps.len() {
        if matches!(steps[i].class, StepClass::Breaking) && steps[i].from + 1 > floor {
            floor = steps[i].from + 1;
        }
        i += 1;
    }
    floor
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static FAIL_NEXT_STEP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test hook: the next migration step on this thread fails after its work, before its commit.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn fail_next_migration_step() {
    FAIL_NEXT_STEP.with(|f| f.set(true));
}

/// The version of the database at `path`, read without writing to it. Refuses with
/// `NOT_A_PROJECT_DB` or `DB_TOO_NEW`.
///
/// Without a `-wal` or `-journal` beside it, the main file holds the whole database, so it is
/// opened `immutable=1`: no locks, no `-wal`/`-shm` created. Otherwise (another connection is
/// live, or a crash left a journal), or if the URI open fails, it is opened plainly read-only,
/// which reads through the WAL but may create `-shm`.
pub(crate) fn check(path: &Path) -> Result<u32, StoreError> {
    let side = |ext: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(ext);
        PathBuf::from(name).exists()
    };
    if !side("-wal")
        && !side("-journal")
        && let Some(uri) = immutable_uri(path)
    {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        match Connection::open_with_flags(&uri, flags)
            .map_err(|e| classify(e, path))
            .and_then(|conn| version(&conn, path))
        {
            Err(StoreError::Db(_)) => {} // fall back to a plain read-only open
            other => return other,
        }
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| classify(e, path))?;
    // Another open may be switching the database to WAL right now.
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    version(&conn, path)
}

/// A read-only connection that writes nothing beside the file: with `immutable=1` when there
/// is no `-wal` or `-journal` to read (a plain read-only open of a WAL database creates
/// `-wal`/`-shm`), else a plain read-only open.
pub(crate) fn open_inspect(path: &Path) -> rusqlite::Result<Connection> {
    let side = |ext: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(ext);
        PathBuf::from(name).exists()
    };
    if !side("-wal")
        && !side("-journal")
        && let Some(uri) = immutable_uri(path)
    {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        if let Ok(c) = Connection::open_with_flags(&uri, flags) {
            return Ok(c);
        }
    }
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(c)
}

/// `file:` URI for the absolute `path` with `immutable=1`, every byte outside `[A-Za-z0-9-._~/:]`
/// percent-encoded; Windows separators become `/` (`C:/x` → `file:///C:/x`, UNC `//h/s` →
/// `file:////h/s`). `None` for a path that is not UTF-8.
fn immutable_uri(path: &Path) -> Option<String> {
    let path = std::path::absolute(path).ok()?;
    let text = path.to_str()?;
    let text = if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.to_string()
    };
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:".contains(&b) {
            uri.push(char::from(b));
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri.push_str("?immutable=1");
    Some(uri)
}

/// Brings the database to [`DB_VERSION`]. Before the first step it is backed up to
/// `<project_data>/backups/pre-migrate-<from>-<to>-<ts>.fdb` (the last 3 are kept).
pub(crate) fn migrate(conn: &mut Connection, project_data: &Path) -> Result<(), StoreError> {
    let path = conn
        .path()
        .map_or_else(|| project_data.join("project.fdb"), PathBuf::from);
    let from = version(conn, &path)?;
    // A newer database [`check`] let through is read as it is, never re-stamped.
    if from >= DB_VERSION {
        return Ok(());
    }
    backup::pre_migration(conn, project_data, from, DB_VERSION)?;
    for step in STEPS.iter().filter(|s| s.from >= from) {
        let txn = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another process may have migrated since `from` was read.
        let now = version(&txn, &path)?;
        if now > step.from {
            continue;
        }
        (step.run)(&txn)?;
        if step.class == StepClass::Breaking {
            txn.execute(
                "UPDATE meta SET value = ?1 WHERE key = 'minReaderVersion'",
                [(step.from + 1).to_string()],
            )?;
        }
        txn.pragma_update(None, "user_version", step.from + 1)?;
        #[cfg(any(test, feature = "test-hooks"))]
        if FAIL_NEXT_STEP.with(|f| f.replace(false)) {
            return Err(CoreError::new(
                "TEST_FAULT",
                format!("injected failure in migration step {}", step.from + 1),
            )
            .into());
        }
        txn.commit()?;
    }
    Ok(())
}

/// The schema version of an open database (see the module docs).
fn version(conn: &Connection, path: &Path) -> Result<u32, StoreError> {
    version_for(conn, path, DB_VERSION)
}

/// [`version`] as a reader of database version `supported` judges it.
fn version_for(conn: &Connection, path: &Path, supported: u32) -> Result<u32, StoreError> {
    let read = |sql: &str| -> Result<i64, StoreError> {
        conn.query_row(sql, [], |r| r.get(0))
            .map_err(|e| classify(e, path))
    };
    let app_id = read("PRAGMA application_id")?;
    let user_version = read("PRAGMA user_version")?;
    let has_meta =
        read("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'meta'")? > 0;
    let version = if app_id == i64::from(APPLICATION_ID) {
        u32::try_from(user_version).unwrap_or(u32::MAX)
    } else if app_id == 0
        && user_version == 0
        && has_meta
        && read("SELECT COUNT(*) FROM pragma_table_info('txs') WHERE name = 'json'")? > 0
    {
        0
    } else {
        return Err(not_a_project_db(
            path,
            json!({ "applicationId": app_id, "userVersion": user_version }),
        ));
    };
    // The floor (`minReaderVersion`; absent: the version itself) decides, not the version: a
    // newer database written through additive steps opens (module docs).
    let min_reader: Option<String> = if has_meta {
        conn.query_row(
            "SELECT value FROM meta WHERE key = 'minReaderVersion'",
            [],
            |r| r.get(0),
        )
        .optional()?
    } else {
        None
    };
    let floor = match min_reader {
        Some(min) => min
            .parse::<u64>()
            .map_err(|_| not_a_project_db(path, json!({ "minReaderVersion": min })))?,
        None => u64::from(version),
    };
    if floor > u64::from(supported) {
        return Err(too_new(
            path,
            json!({ "dbVersion": version, "minReaderVersion": floor, "supported": supported }),
        ));
    }
    Ok(version)
}

/// An SQLite error reading the header: "not a database" is `NOT_A_PROJECT_DB`.
fn classify(e: rusqlite::Error, path: &Path) -> StoreError {
    match e.sqlite_error_code() {
        Some(ErrorCode::NotADatabase) => not_a_project_db(path, json!({ "reason": e.to_string() })),
        _ => e.into(),
    }
}

fn not_a_project_db(path: &Path, extra: serde_json::Value) -> StoreError {
    let mut details = json!({ "path": path.to_string_lossy() });
    merge(&mut details, extra);
    CoreError::new(
        "NOT_A_PROJECT_DB",
        format!("{} is not a Finisher project database", path.display()),
    )
    .with_details(details)
    .with_fix("restore project.fdb from a backup in the project's backups folder")
    .into()
}

fn too_new(path: &Path, extra: serde_json::Value) -> StoreError {
    let mut details = json!({ "path": path.to_string_lossy() });
    merge(&mut details, extra);
    CoreError::new(
        "DB_TOO_NEW",
        format!("{} was written by a newer Finisher", path.display()),
    )
    .with_details(details)
    .with_fix("update Finisher to open this project")
    .into()
}

fn merge(into: &mut serde_json::Value, extra: serde_json::Value) {
    if let (Some(a), serde_json::Value::Object(b)) = (into.as_object_mut(), extra) {
        a.extend(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps cover `0..DB_VERSION` with no gap, all shipped breaking (18 / 18 since the
    /// step to model 14).
    #[test]
    fn steps_cover_every_version_and_derive_the_floor() {
        let froms: Vec<u32> = STEPS.iter().map(|s| s.from).collect();
        assert_eq!(froms, (0..DB_VERSION).collect::<Vec<_>>());
        assert!(
            STEPS.iter().all(|s| s.class == StepClass::Breaking),
            "an additive DB step: its derived tables go stale while an older binary writes; \
             follow the D39 rule first (arch spec, #637: mark stale in the migration and \
             db::init's SCHEMA, catch up after migrate, clear in the maintaining write), then \
             update this test"
        );
        assert_eq!((DB_VERSION, MIN_READER_VERSION), (18, 18));
        let additive = Step {
            from: 18,
            class: StepClass::Additive,
            model: None,
            run: m0011_namespaces::run,
        };
        assert_eq!(min_reader(&[additive]), 0);
    }

    /// Arch D39 gate: the model steps that ship a migration are exactly the breaking ones (an
    /// additive model step adds none; a breaking one adds a version-only migration when it has
    /// no table change), and such a migration is breaking itself.
    #[test]
    fn migrations_follow_the_model_steps() {
        for s in STEPS {
            let Some(model) = s.model else { continue };
            assert_eq!(
                fin_core::upgrade::step_class(model),
                Some(StepClass::Breaking),
                "the migration from DB {} ships with model step {model} → {}, which is not \
                 breaking: an additive model step adds no migration",
                s.from,
                model + 1
            );
            assert_eq!(s.class, StepClass::Breaking, "migration from DB {}", s.from);
        }
        let with_migration: Vec<u32> = STEPS.iter().filter_map(|s| s.model).collect();
        let breaking: Vec<u32> = (1..fin_core::SCHEMA_VERSION)
            .filter(|&n| fin_core::upgrade::step_class(n) == Some(StepClass::Breaking))
            .collect();
        assert_eq!(
            with_migration, breaking,
            "every breaking model step ships one migration"
        );
    }

    /// Plan arch-schema9 Task 8.5: a database at version 11 (model 8) becomes version 12 by
    /// m0012 alone, with `minReaderVersion` "12", so a binary with DB 11 semantics (`check`'s
    /// rule with the old constant) answers `DB_TOO_NEW` naming both, and this one opens it.
    #[test]
    fn m0012_locks_a_db_11_reader_out() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("p.fdb");
        let mut conn = Connection::open(&path).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 11;
             CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE txs (seq INTEGER, branch TEXT, schema_version INTEGER);
             CREATE TABLE snapshots (branch TEXT, seq INTEGER, json TEXT);
             INSERT INTO meta VALUES ('formatVersion', '11'), ('minReaderVersion', '11');"
        ))
        .unwrap();
        assert_eq!(version_for(&conn, &path, 11).unwrap(), 11);
        let step = STEPS.iter().find(|s| s.from == 11).unwrap();
        assert_eq!((step.class, step.model), (StepClass::Breaking, Some(8)));
        let txn = conn.transaction().unwrap();
        (step.run)(&txn).unwrap();
        txn.pragma_update(None, "user_version", 12).unwrap();
        txn.commit().unwrap();
        let meta = |key: &str| -> String {
            conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(
            (meta("formatVersion"), meta("minReaderVersion")),
            ("12".into(), "12".into())
        );
        let Err(StoreError::Core(e)) = version_for(&conn, &path, 11) else {
            panic!("a DB 11 reader opens a version 12 database")
        };
        assert_eq!(e.code, "DB_TOO_NEW");
        assert_eq!(
            (
                &e.details["dbVersion"],
                &e.details["minReaderVersion"],
                &e.details["supported"]
            ),
            (&json!(12), &json!(12), &json!(11))
        );
        assert_eq!(version_for(&conn, &path, 12).unwrap(), 12);
    }

    /// U2 stage 2 (spec 4 §4.9.5): a database at version 12 becomes version 13 by m0013 alone, a
    /// frozen version-only step with no model step, so a DB 12 reader answers `DB_TOO_NEW`.
    #[test]
    fn m0013_locks_a_db_12_reader_out() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("p.fdb");
        let mut conn = Connection::open(&path).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 12;
             CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta VALUES ('formatVersion', '12'), ('minReaderVersion', '12');"
        ))
        .unwrap();
        let schema = |c: &Connection| -> Vec<String> {
            c.prepare("SELECT name FROM sqlite_master ORDER BY name")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        let before = schema(&conn);
        let step = STEPS.iter().find(|s| s.from == 12).unwrap();
        assert_eq!((step.class, step.model), (StepClass::Breaking, None));
        let txn = conn.transaction().unwrap();
        (step.run)(&txn).unwrap();
        txn.pragma_update(None, "user_version", 13).unwrap();
        txn.commit().unwrap();
        assert_eq!(schema(&conn), before, "version only");
        let Err(StoreError::Core(e)) = version_for(&conn, &path, 12) else {
            panic!("a DB 12 reader opens a version 13 database")
        };
        assert_eq!(e.code, "DB_TOO_NEW");
        assert_eq!(e.details["minReaderVersion"], json!(13));
        assert_eq!(version_for(&conn, &path, 13).unwrap(), 13);
    }

    /// The `immutable=1` URI opens the database itself for every spelling of its path (spec
    /// §3.13 item 13): characters that need encoding, and on Windows the verbatim `\\?\` form
    /// `canonicalize` returns and a UNC path (the admin share of the same file, where enabled).
    /// A URI that failed would only fall back to a plain read-only open, silently.
    #[test]
    fn immutable_uris_open_every_spelling() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a b%c#d");
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("p.fdb");
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (42);")
            .unwrap();
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut spellings = vec![path.clone(), std::fs::canonicalize(&path).unwrap()];
        #[cfg(windows)]
        {
            let abs = std::path::absolute(&path).unwrap();
            let s = abs.to_str().unwrap();
            let unc = PathBuf::from(format!(r"\\localhost\{}${}", &s[..1], &s[2..]));
            if unc.exists() {
                spellings.push(unc);
            } else {
                eprintln!("no admin share: UNC spelling not checked");
            }
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
        for p in spellings {
            let uri = immutable_uri(&p).unwrap();
            let c = Connection::open_with_flags(&uri, flags)
                .unwrap_or_else(|e| panic!("{} as {uri}: {e}", p.display()));
            let x: i64 = c
                .query_row("SELECT x FROM t", [], |r| r.get(0))
                .unwrap_or_else(|e| panic!("{} as {uri}: {e}", p.display()));
            assert_eq!(x, 42, "{uri}");
        }
    }
}
