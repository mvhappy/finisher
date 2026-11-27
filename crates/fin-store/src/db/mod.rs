//! SQLite layout and row access for `project.fdb`.
//!
//! One database per project, at schema [`DB_VERSION`] (older ones are migrated on open,
//! [`crate::migrations`]). `txs` is the op log per branch: each row holds the commit record's
//! exact bytes (`record_bytes`), their hash and the previous record's hash; `snapshots` holds the
//! full project at rev 0 and every [`SNAPSHOT_EVERY`] revs so opening replays at most that many
//! txs; `ids` is the project-global id counter table, updated in the same SQLite transaction as
//! the `txs` insert so a failed commit never consumes ids. `segments`, `lease_state` and
//! `quarantine` belong to the project-folder export (sub-project 4A). `branches` and
//! `record_links` are 4B's derived history tables, and `drops` 5E's index of the origins `drop`
//! records name ([`crate::drops_index`]), all rebuildable from `txs`.

use std::path::Path;

use fin_core::{CoreError, Project};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::StoreError;
pub(crate) use crate::counters::Counters;
use crate::migrations::{APPLICATION_ID, DB_VERSION, MIN_READER_VERSION};

mod committed;
#[cfg(test)]
mod link_tests;
mod records;
pub(crate) use committed::*;
pub use records::replay_record;
pub(crate) use records::*;

/// How many record rows this thread replayed ([`replay_row_partial`], every replay of a
/// stored row goes through it): tests that bound a read's work.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn replays_for_test() -> u64 {
    REPLAYS.with(std::cell::Cell::get)
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    pub(crate) static REPLAYS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static SNAPSHOT_READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many snapshot rows' JSON this thread read into a project or a hash: tests that pin a
/// cached state's check to the index (`crate::basis`).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn snapshot_reads_for_test() -> u64 {
    SNAPSHOT_READS.with(std::cell::Cell::get)
}

/// Counts one snapshot row's JSON read ([`snapshot_reads_for_test`]).
fn snapshot_read() {
    #[cfg(any(test, feature = "test-hooks"))]
    SNAPSHOT_READS.with(|c| c.set(c.get() + 1));
}

/// A snapshot is written at rev 0 and whenever `rev % SNAPSHOT_EVERY == 0`.
pub const SNAPSHOT_EVERY: u64 = 200;

/// The current schema, created directly for a new project (no migrations). Migrations bring an
/// older database to the same tables (`tests/migrations.rs` compares the two): the last columns
/// of `snapshots` are written as migration 0012's `ALTER TABLE` leaves them, and so is its kind index and
/// trigger (`m0012_schema9::SNAPSHOTS_KIND`), and so is migration 0014's present index
/// (`m0014_present_marks::PRESENT_INDEX`).
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS ids (kind TEXT PRIMARY KEY, next INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS id_counters (
    tag TEXT NOT NULL,
    kind TEXT NOT NULL,
    next INTEGER NOT NULL,
    PRIMARY KEY (tag, kind)
);
CREATE TABLE IF NOT EXISTS txs (
    seq INTEGER NOT NULL,
    branch TEXT NOT NULL,
    tx_id TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    record_bytes BLOB NOT NULL,
    tx_hash TEXT NOT NULL,
    parent_hash TEXT,
    epoch INTEGER NOT NULL,
    exported INTEGER NOT NULL,
    diff TEXT NOT NULL,
    schema_version INTEGER NOT NULL,
    author TEXT NOT NULL,
    committed_at INTEGER NOT NULL,
    PRIMARY KEY (branch, seq)
);
CREATE INDEX IF NOT EXISTS txs_unexported ON txs (branch, seq) WHERE exported = 0;
CREATE INDEX IF NOT EXISTS txs_newer ON txs (branch, schema_version, seq);
CREATE TABLE IF NOT EXISTS snapshots (
    branch TEXT NOT NULL,
    seq INTEGER NOT NULL,
    json TEXT NOT NULL, model_version INTEGER, partial INTEGER,
    PRIMARY KEY (branch, seq)
);
CREATE TABLE IF NOT EXISTS segments (
    branch TEXT NOT NULL,
    hash TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    epoch INTEGER NOT NULL,
    first_seq INTEGER NOT NULL,
    last_seq INTEGER NOT NULL,
    pack INTEGER NOT NULL,
    replaces TEXT NOT NULL,
    state TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS lease_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS quarantine (
    id INTEGER PRIMARY KEY,
    tx_hash TEXT NOT NULL UNIQUE,
    branch TEXT NOT NULL,
    origin TEXT NOT NULL,
    reason TEXT NOT NULL,
    detail TEXT NOT NULL,
    record_bytes BLOB NOT NULL,
    added_at INTEGER NOT NULL,
    seen_at INTEGER NOT NULL,
    current INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS branches (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, parent TEXT, fork_seq INTEGER NOT NULL,
    fork_hash TEXT, created_seq INTEGER, created_by TEXT NOT NULL, created_at INTEGER NOT NULL,
    record TEXT, epoch INTEGER NOT NULL, archived INTEGER NOT NULL, merged INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS record_links (
    tx_id TEXT PRIMARY KEY, branch TEXT NOT NULL, seq INTEGER NOT NULL, kind TEXT NOT NULL,
    author TEXT NOT NULL, origin TEXT, origin_hash TEXT, from_branch TEXT, merge_id TEXT,
    targets TEXT, name TEXT, ignored TEXT, recovers TEXT, UNIQUE (branch, seq)
);
CREATE INDEX IF NOT EXISTS record_links_origin ON record_links (origin) WHERE origin IS NOT NULL;
CREATE INDEX IF NOT EXISTS record_links_origin_hash ON record_links (origin_hash) WHERE origin_hash IS NOT NULL;
CREATE INDEX IF NOT EXISTS record_links_merge ON record_links (merge_id) WHERE merge_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS record_links_recovers ON record_links (recovers) WHERE recovers IS NOT NULL;
CREATE TABLE IF NOT EXISTS quarantine_marks (
    tx_hash TEXT PRIMARY KEY, kind TEXT NOT NULL, target TEXT
);
CREATE INDEX IF NOT EXISTS quarantine_marks_target ON quarantine_marks (kind, target) WHERE target IS NOT NULL;
CREATE INDEX IF NOT EXISTS quarantine_counted ON quarantine (current, origin, reason);
CREATE TABLE IF NOT EXISTS drops (
    tx_id TEXT NOT NULL, branch TEXT NOT NULL, seq INTEGER NOT NULL, origin TEXT NOT NULL,
    dropped INTEGER NOT NULL, PRIMARY KEY (tx_id, origin)
);
CREATE INDEX IF NOT EXISTS drops_at ON drops (branch, seq);
";

/// The `main` row of `branches`, as migration 0002 writes it.
const MAIN_BRANCH_ROW: &str =
    "INSERT INTO branches VALUES ('main','main',NULL,0,NULL,NULL,'',0,NULL,0,0,0)";

/// Opens (`create`: creates) the database and sets WAL, `synchronous=FULL` and foreign keys.
pub(crate) fn connect(path: &Path, create: bool) -> Result<Connection, StoreError> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = Connection::open_with_flags(path, flags)?;
    // First: switching to WAL takes an exclusive lock, and two opens may race to do it.
    conn.busy_timeout(BUSY_TIMEOUT)?;
    // The busy handler does not cover a journal-mode switch: retry it briefly by hand.
    let mut tries = 0;
    let mode: String = loop {
        match conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0)) {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DatabaseBusy && tries < 100 =>
            {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            other => break other?,
        }
    };
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(CoreError::new(
            "DB_ERROR",
            format!("could not enable WAL (journal_mode is {mode})"),
        )
        .into());
    }
    conn.execute_batch("PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
    Ok(conn)
}

/// Creates the tables at [`DB_VERSION`] (header `application_id` and `user_version`, the
/// version `meta` keys, the `main` row of `branches`) and stores the rev-0 state of `project`
/// on `branch`.
pub(crate) fn init(
    conn: &mut Connection,
    project: &Project,
    branch: &str,
) -> Result<(), StoreError> {
    let txn = conn.transaction()?;
    txn.execute_batch(SCHEMA)?;
    txn.execute_batch(crate::migrations::m0012_schema9::SNAPSHOTS_KIND)?;
    txn.execute_batch(crate::migrations::m0014_present_marks::PRESENT_INDEX)?;
    txn.execute_batch(crate::migrations::m0016_branch_leases::LEASE_BRANCHES)?;
    txn.execute(MAIN_BRANCH_ROW, [])?;
    txn.pragma_update(None, "application_id", APPLICATION_ID)?;
    txn.pragma_update(None, "user_version", DB_VERSION)?;
    let version = DB_VERSION.to_string();
    let min_reader = MIN_READER_VERSION.to_string();
    let by = written_by();
    let incarnation = crate::history::new_incarnation();
    let genesis = crate::project_file::genesis_hash(&crate::project_file::genesis_of(project));
    for (key, value) in [
        ("incarnation", incarnation.as_str()),
        ("genesisHash", genesis.as_str()),
        ("projectId", project.id.as_str()),
        ("schemaVersion", &project.schema_version.to_string()),
        ("formatVersion", &version),
        ("minReaderVersion", &min_reader),
        ("createdBy", &by),
        ("lastOpenedBy", &by),
        (crate::branch::authority::READY, "1"),
    ] {
        set_meta(&txn, key, value)?;
    }
    Counters::seed(&txn, project)?;
    insert_snapshot(&txn, branch, 0, project)?;
    txn.commit()?;
    Ok(())
}

pub(crate) fn meta(conn: &Connection, key: &str) -> Result<Option<String>, StoreError> {
    Ok(conn
        .query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
            r.get(0)
        })
        .optional()?)
}

pub(crate) fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value WHERE value != excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Removes `key` from `meta` (nothing if it is absent).
pub(crate) fn delete_meta(conn: &Connection, key: &str) -> Result<(), StoreError> {
    conn.execute("DELETE FROM meta WHERE key = ?1", params![key])?;
    Ok(())
}

/// `finisher/<version>`: what `meta.createdBy` and `meta.lastOpenedBy` record. Never a host or
/// user name.
pub(crate) fn written_by() -> String {
    format!("finisher/{}", env!("CARGO_PKG_VERSION"))
}

/// `blake3:<64 lowercase hex>` of `b`.
pub(crate) fn hash_bytes(b: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(b).to_hex())
}

pub(crate) fn to_i64(n: u64) -> Result<i64, StoreError> {
    i64::try_from(n).map_err(|_| {
        CoreError::new("DB_ERROR", format!("value {n} does not fit the database")).into()
    })
}

pub(crate) fn to_u64(n: i64) -> Result<u64, StoreError> {
    u64::try_from(n).map_err(|_| {
        CoreError::new("DB_ERROR", format!("negative value {n} in the database")).into()
    })
}

/// Stores `project` as `branch`'s snapshot at `rev`; returns the hash of the row's JSON (a
/// head built on it names it in its basis, `crate::basis`).
pub(crate) fn insert_snapshot(
    conn: &Connection,
    branch: &str,
    rev: u64,
    project: &Project,
) -> Result<String, StoreError> {
    insert_snapshot_marked(conn, branch, rev, project, None)
}

/// [`insert_snapshot`] of a state this Finisher built only in part (`partial`): a branch's
/// fork snapshot taken from a partial parent, which says so under
/// [`crate::partial::PARTIAL_KEY`] (arch D39). No other snapshot is ever written from a
/// partial state.
pub(crate) fn insert_snapshot_marked(
    conn: &Connection,
    branch: &str,
    rev: u64,
    project: &Project,
    partial: Option<crate::partial::Mark>,
) -> Result<String, StoreError> {
    // The floor rides in the row's JSON when it is below the version (arch D39), marked as
    // `snapshot.get` serves it (`crate::served_project`); otherwise the project's own bytes,
    // unchanged.
    let json =
        if fin_core::upgrade::floor_for(project.schema_version).is_none() && partial.is_none() {
            serde_json::to_string(project)?
        } else {
            let mut v = crate::served_project(project)?;
            if let (serde_json::Value::Object(map), Some(m)) = (&mut v, partial) {
                map.insert(
                    crate::partial::PARTIAL_KEY.into(),
                    serde_json::json!({ "seq": m.since_seq, "schemaVersion": m.schema_version }),
                );
            }
            serde_json::to_string(&v)?
        };
    conn.execute(
        "INSERT INTO snapshots (branch, seq, json, model_version, partial)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            branch,
            to_i64(rev)?,
            json,
            project.schema_version,
            partial.is_some()
        ],
    )?;
    Ok(hash_bytes(json.as_bytes()))
}

/// Every branch that has a snapshot (each branch gets one at its creation).
pub(crate) fn branches(conn: &Connection) -> Result<Vec<String>, StoreError> {
    let mut stmt = conn.prepare("SELECT DISTINCT branch FROM snapshots ORDER BY branch")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The newest rev of `branch` (its latest tx, else its latest snapshot); `None` when the branch
/// does not exist.
pub(crate) fn latest_rev(conn: &Connection, branch: &str) -> Result<Option<u64>, StoreError> {
    let rev: Option<i64> = conn.query_row(
        "SELECT MAX(seq) FROM (SELECT seq FROM txs WHERE branch = ?1
                               UNION ALL SELECT seq FROM snapshots WHERE branch = ?1)",
        params![branch],
        |r| r.get(0),
    )?;
    rev.map(to_u64).transpose()
}

/// The newest snapshot of `branch` with `from <= seq <= through` that this code reads
/// ([`decode_snapshot`]: a newer one that does not decode is passed over for the one before
/// it).
pub(crate) fn latest_snapshot_in(
    conn: &Connection,
    branch: &str,
    from: u64,
    through: u64,
) -> Result<Option<(u64, Project)>, StoreError> {
    Ok(pick_snapshot(conn, branch, from, through)?
        .0
        .map(|p| (p.seq, p.project)))
}

/// One snapshot row a read looked at: its seq and the hash of its JSON.
pub(crate) type SnapRow = (u64, String);

/// The snapshot rows a pick looked at ([`pick_snapshot`]), ascending, and whether every one
/// is plain ([`PLAIN_SNAPSHOT`]; none passed over).
pub(crate) struct Looked {
    pub(crate) rows: Vec<SnapRow>,
    pub(crate) plain: bool,
}

/// The snapshot a read starts from ([`pick_snapshot`]).
pub(crate) struct Picked {
    pub(crate) seq: u64,
    pub(crate) project: Project,
    /// Where it makes the state partial: it dropped something ([`crate::partial`]), or it is
    /// a fork snapshot marked [`crate::partial::PARTIAL_KEY`] above this version.
    pub(crate) mark: Option<crate::partial::Mark>,
}

/// [`latest_snapshot_in`], with what the state built on it carries ([`Picked`]) and every row
/// the pick looked at (the ones passed over and the one taken, [`Looked`]): a state built on
/// it is the same while those rows are (`crate::basis`).
pub(crate) fn pick_snapshot(
    conn: &Connection,
    branch: &str,
    from: u64,
    through: u64,
) -> Result<(Option<Picked>, Looked), StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT seq, json FROM snapshots WHERE branch = ?1 AND seq >= ?2 AND seq <= ?3
         ORDER BY seq DESC",
    )?;
    let through = i64::try_from(through).unwrap_or(i64::MAX);
    let mut rows = stmt.query(params![branch, to_i64(from)?, through])?;
    let mut seen = Vec::new();
    let (mut picked, mut plain) = (None, true);
    while let Some(row) = rows.next()? {
        let (rev, json): (i64, String) = (row.get(0)?, row.get(1)?);
        snapshot_read();
        let seq = to_u64(rev)?;
        seen.push((seq, hash_bytes(json.as_bytes())));
        let (p, row_plain) = decode_picked(seq, &json)?;
        plain &= row_plain;
        if let Some(p) = p {
            picked = Some(p);
            break;
        }
    }
    seen.reverse();
    Ok((picked, Looked { rows: seen, plain }))
}

/// [`decode_snapshot`] of the row at `seq`, as [`Picked`], and whether the row is plain
/// ([`PLAIN_SNAPSHOT`]).
fn decode_picked(seq: u64, json: &str) -> Result<(Option<Picked>, bool), StoreError> {
    let value: serde_json::Value = serde_json::from_str(json)?;
    let plain = value.get(crate::partial::PARTIAL_KEY).is_none()
        && value["schemaVersion"]
            .as_u64()
            .is_none_or(|v| v <= u64::from(fin_core::SCHEMA_VERSION));
    if crate::partial::superseded(&value) {
        return Ok((None, plain));
    }
    let marked = crate::partial::marked(&value, seq);
    let version = value["schemaVersion"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(fin_core::SCHEMA_VERSION);
    match fin_core::upgrade::read_snapshot(value) {
        Ok((project, dropped)) => {
            let own = dropped.then_some(crate::partial::Mark {
                since_seq: seq,
                schema_version: version,
            });
            let picked = Picked {
                seq,
                project,
                mark: crate::partial::earliest(marked, own),
            };
            Ok((Some(picked), plain))
        }
        Err(e) if e.code == "NEWER_FORMAT" && e.details["class"] == "additive" => Ok((None, plain)),
        Err(e) => Err(e.into()),
    }
}

/// SQL: whether a `snapshots` row is **plain**: at or below the model version `?4` and not
/// marked [`crate::partial::PARTIAL_KEY`]. From the row's `model_version` and `partial`
/// (migration 0012) through the index `snapshots_kind`; its JSON is read only for a row
/// written or updated without them.
///
/// Such a row is the state a full replay builds at its seq: no Finisher writes a snapshot of
/// a state it built in part, unless it marks it. So every plain row of a range gives the same
/// state at any seq above it (`crate::basis`).
pub(crate) const PLAIN_SNAPSHOT: &str = "(COALESCE(model_version,
         json_extract(json, '$.schemaVersion'), 0) <= ?4
     AND NOT COALESCE(partial, json_type(json, '$.partialSince') IS NOT NULL))";

/// [`snapshot_rows`], each with whether it is plain ([`PLAIN_SNAPSHOT`]: a state this code
/// builds in full).
pub(crate) fn snapshot_rows_plain(
    conn: &Connection,
    branch: &str,
    from: u64,
    through: u64,
) -> Result<Vec<(SnapRow, bool)>, StoreError> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT seq, json, {PLAIN_SNAPSHOT}
         FROM snapshots WHERE branch = ?1 AND seq >= ?2 AND seq <= ?3 ORDER BY seq"
    ))?;
    let through = i64::try_from(through).unwrap_or(i64::MAX);
    let version = i64::from(fin_core::SCHEMA_VERSION);
    let rows = stmt.query_map(params![branch, to_i64(from)?, through, version], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, bool>(2)?,
        ))
    })?;
    rows.map(|r| {
        let (seq, json, plain) = r?;
        snapshot_read();
        Ok(((to_u64(seq)?, hash_bytes(json.as_bytes())), plain))
    })
    .collect()
}

/// The rows of `branch`'s snapshots with `from <= seq <= through`, ascending, as
/// [`pick_snapshot`] lists them.
pub(crate) fn snapshot_rows(
    conn: &Connection,
    branch: &str,
    from: u64,
    through: u64,
) -> Result<Vec<SnapRow>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT seq, json FROM snapshots WHERE branch = ?1 AND seq >= ?2 AND seq <= ?3
         ORDER BY seq",
    )?;
    let through = i64::try_from(through).unwrap_or(i64::MAX);
    let rows = stmt.query_map(params![branch, to_i64(from)?, through], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    rows.map(|r| {
        let (seq, json) = r?;
        snapshot_read();
        Ok((to_u64(seq)?, hash_bytes(json.as_bytes())))
    })
    .collect()
}

/// A snapshot row's JSON as a project: through `fin_core::upgrade::read_snapshot`, so one a
/// model version up whose floor this code meets decodes leniently (what it dropped marks the
/// branch partial, `crate::partial`). `None` for such a snapshot that does not decode at all
/// (an unknown enum member): derived data, passed over like a missing one (arch D39). Every
/// other failure is the error it is. `None` too for a fork snapshot older code built in part
/// from records this code reads in full ([`crate::partial::superseded`]): a lineage read
/// takes the fork state from the parent instead.
pub(crate) fn decode_snapshot(json: &str) -> Result<Option<Project>, StoreError> {
    let value: serde_json::Value = serde_json::from_str(json)?;
    if crate::partial::superseded(&value) {
        return Ok(None);
    }
    match fin_core::upgrade::read_snapshot(value) {
        Ok((project, _)) => Ok(Some(project)),
        Err(e) if e.code == "NEWER_FORMAT" && e.details["class"] == "additive" => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// How long the store's connection waits for a busy database.
pub(crate) const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// The highest epoch of any record of `branch`, 0 for none (epochs are per branch, spec 4
/// §4.9.3).
pub(crate) fn max_epoch_of(conn: &Connection, branch: &str) -> Result<u64, StoreError> {
    let e: Option<i64> = conn.query_row(
        "SELECT MAX(epoch) FROM txs WHERE branch = ?1",
        [branch],
        |r| r.get(0),
    )?;
    e.map_or(Ok(0), to_u64)
}

/// The snapshot of `branch` at exactly `seq`, if there is one.
pub(crate) fn snapshot_at(
    conn: &Connection,
    branch: &str,
    seq: u64,
) -> Result<Option<Project>, StoreError> {
    let json: Option<String> = conn
        .query_row(
            "SELECT json FROM snapshots WHERE branch = ?1 AND seq = ?2",
            params![branch, to_i64(seq)?],
            |r| r.get(0),
        )
        .optional()?;
    json.is_some().then(snapshot_read);
    Ok(json.map(|j| decode_snapshot(&j)).transpose()?.flatten())
}

/// Hash of the newest record on `branch`: the `parent_hash` of the next one (`None` for the
/// first).
pub(crate) fn tip_hash(conn: &Connection, branch: &str) -> Result<Option<String>, StoreError> {
    Ok(conn
        .query_row(
            "SELECT tx_hash FROM txs WHERE branch = ?1 ORDER BY seq DESC LIMIT 1",
            params![branch],
            |r| r.get(0),
        )
        .optional()?)
}

/// `txHash` of the row at `seq` of `branch` (`None` when there is none, e.g. rev 0).
pub(crate) fn hash_at(
    conn: &Connection,
    branch: &str,
    seq: u64,
) -> Result<Option<String>, StoreError> {
    Ok(conn
        .query_row(
            "SELECT tx_hash FROM txs WHERE branch = ?1 AND seq = ?2",
            params![branch, to_i64(seq)?],
            |r| r.get(0),
        )
        .optional()?)
}
