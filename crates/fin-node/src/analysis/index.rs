//! The analysis cache's index (plan 8C Task 14): `cache/analysis/index.db`, SQLite in WAL with
//! one writer (the cache thread, `fin-node` only). Tables:
//! - `entries {ref PK, kind, fingerprint, recipe, bytes, content_blake3, duration_ms,
//!   created_at, last_use_at}`: `recipe` is the recipe's canonical JSON, `bytes` the artifact
//!   file's size;
//! - `entry_projects {ref, project_id}`: the projects an artifact serves (reach: an artifact
//!   serves a project only once a commit or `serve` names it);
//! - `pins {ref, holder}`: holders `job:<id>` (a running job's input), `project:<id>` (an
//!   artifact an open project's captions cite) and `refresh:<branch>:<txId>` (every artifact of the old
//!   fingerprint of an automatic refresh that may still be undone, `pin_fingerprint`; spec 6
//!   §31.2); a pinned entry is never evicted. Pins do not outlive a server run:
//!   [`Index::clear_pins`] at open.
//!
//! Rows of `entry_projects` and `pins` go with their entry (`ON DELETE CASCADE`). A damaged
//! database (`SQLITE_NOTADB`, `SQLITE_CORRUPT`) or one of another schema version is replaced by
//! an empty one, and the adoption at start rebuilds the rows from the files on disk; any other
//! failure to open is `CACHE_IO {reason: index}` and the file is kept (as the media cache's).

use std::path::Path;
use std::time::Duration;

use fin_core::CoreError;
use fin_core::analysis::{ArtifactKind, ArtifactRef};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::json;

/// The index's schema version (`PRAGMA user_version`).
pub const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = "
CREATE TABLE entries (
    ref TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    recipe TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    content_blake3 TEXT NOT NULL,
    duration_ms INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    last_use_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX entries_lru ON entries (last_use_at, ref);
CREATE INDEX entries_fingerprint ON entries (fingerprint, kind);
CREATE TABLE entry_projects (
    ref TEXT NOT NULL REFERENCES entries (ref) ON DELETE CASCADE,
    project_id TEXT NOT NULL,
    PRIMARY KEY (ref, project_id)
) WITHOUT ROWID;
CREATE INDEX entry_projects_project ON entry_projects (project_id);
CREATE TABLE pins (
    ref TEXT NOT NULL REFERENCES entries (ref) ON DELETE CASCADE,
    holder TEXT NOT NULL,
    PRIMARY KEY (ref, holder)
) WITHOUT ROWID;
CREATE INDEX pins_holder ON pins (holder);
";

const COLUMNS: &str =
    "ref, kind, fingerprint, recipe, bytes, content_blake3, duration_ms, created_at, last_use_at";

/// An I/O failure of the analysis cache (its index included): `CACHE_IO {reason}`.
pub fn cache_io(reason: &str, message: impl Into<String>) -> CoreError {
    CoreError::new("CACHE_IO", message)
        .with_details(json!({ "reason": reason, "cache": "analysis" }))
        .with_fix(
            "check the volume that holds the server data (free space, permissions), then retry",
        )
}

fn db(e: rusqlite::Error) -> CoreError {
    cache_io("index", format!("the analysis cache index failed: {e}"))
}

/// One cached artifact, as the index holds it (fin-core's wire value).
pub use fin_core::analysis::AnalysisEntry as Entry;

fn entry(r: &Row<'_>) -> rusqlite::Result<Entry> {
    let bad = |i: usize, e: String| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into())
    };
    let artifact: String = r.get(0)?;
    let kind: String = r.get(1)?;
    let recipe: String = r.get(3)?;
    Ok(Entry {
        artifact: ArtifactRef::parse(&artifact).map_err(|e| bad(0, e.message))?,
        kind: ArtifactKind::parse(&kind).map_err(|e| bad(1, e))?,
        fingerprint: r.get(2)?,
        recipe: serde_json::from_str(&recipe).map_err(|e| bad(3, e.to_string()))?,
        bytes: r.get::<_, i64>(4)? as u64,
        content_blake3: r.get(5)?,
        duration_ms: r.get::<_, i64>(6)? as u64,
        created_at: r.get(7)?,
        last_use_at: r.get(8)?,
    })
}

/// A row in eviction order.
#[derive(Debug, Clone)]
pub struct Lru {
    pub artifact: String,
    pub bytes: u64,
}

pub struct Index {
    conn: Connection,
}

enum OpenError {
    Replace(String),
    Fail(String),
}

impl From<rusqlite::Error> for OpenError {
    fn from(e: rusqlite::Error) -> OpenError {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        match e.sqlite_error_code() {
            Some(NotADatabase | DatabaseCorrupt) => OpenError::Replace(e.to_string()),
            _ => OpenError::Fail(e.to_string()),
        }
    }
}

fn open_conn(path: &Path) -> Result<Connection, OpenError> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(OpenError::Fail(format!("journal mode {mode}, not WAL")));
    }
    // A lost tail after a power cut is a missing row (the adoption at start puts it back) or a
    // lost delete: a commit syncs the index before it places files (`Index::sync`, #509).
    conn.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version != SCHEMA_VERSION {
        let tables: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
            [],
            |r| r.get(0),
        )?;
        if tables > 0 {
            return Err(OpenError::Replace(format!("schema version {version}")));
        }
        conn.execute_batch(&format!(
            "BEGIN; {SCHEMA} PRAGMA user_version = {SCHEMA_VERSION}; COMMIT;"
        ))?;
    }
    Ok(conn)
}

fn remove_db(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let mut p = path.as_os_str().to_owned();
        p.push(suffix);
        let _ = std::fs::remove_file(p);
    }
}

impl Index {
    /// Opens `path` (module docs); returns whether a damaged or foreign file was replaced.
    pub fn open(path: &Path) -> Result<(Index, bool), CoreError> {
        let fail = |e: String| {
            cache_io(
                "index",
                format!(
                    "the analysis cache index {} did not open: {e}",
                    path.display()
                ),
            )
        };
        match open_conn(path) {
            Ok(conn) => Ok((Index { conn }, false)),
            Err(OpenError::Fail(e)) => Err(fail(e)),
            Err(OpenError::Replace(_)) => {
                remove_db(path);
                match open_conn(path) {
                    Ok(conn) => Ok((Index { conn }, true)),
                    Err(OpenError::Fail(e)) => Err(fail(e)),
                    Err(OpenError::Replace(why)) => Err(cache_io(
                        "index",
                        format!("the analysis cache index is still unusable once replaced: {why}"),
                    )),
                }
            }
        }
    }

    pub fn get(&self, artifact: &str) -> Result<Option<Entry>, CoreError> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM entries WHERE ref = ?1"),
                [artifact],
                entry,
            )
            .optional()
            .map_err(db)
    }

    /// Makes every committed transaction durable (`PRAGMA wal_checkpoint(FULL)`: the WAL synced,
    /// then the database): a commit calls it before it places files, so a power loss can never
    /// bring back a deleted row over them (#509). A busy checkpoint is `CACHE_IO {reason: index}`.
    pub fn sync(&self) -> Result<(), CoreError> {
        let busy: i64 = self
            .conn
            .query_row("PRAGMA wal_checkpoint(FULL)", [], |r| r.get(0))
            .map_err(db)?;
        if busy != 0 {
            return Err(cache_io(
                "index",
                "the analysis cache index could not be synced (busy)",
            ));
        }
        Ok(())
    }

    pub fn contains(&self, artifact: &str) -> Result<bool, CoreError> {
        self.conn
            .query_row("SELECT 1 FROM entries WHERE ref = ?1", [artifact], |_| {
                Ok(())
            })
            .optional()
            .map(|r| r.is_some())
            .map_err(db)
    }

    /// Inserts the entry and the projects it serves, in one transaction.
    pub fn insert(&mut self, e: &Entry, projects: &[String]) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db)?;
        tx.execute(
            &format!("INSERT INTO entries ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"),
            params![
                e.artifact.to_string(),
                e.kind.as_str(),
                e.fingerprint,
                e.recipe.canonical_json(),
                e.bytes as i64,
                e.content_blake3,
                e.duration_ms as i64,
                e.created_at,
                e.last_use_at,
            ],
        )
        .map_err(db)?;
        add_projects(&tx, &e.artifact.to_string(), projects)?;
        tx.commit().map_err(db)
    }

    pub fn add_projects(&mut self, artifact: &str, projects: &[String]) -> Result<(), CoreError> {
        let tx = self.conn.transaction().map_err(db)?;
        add_projects(&tx, artifact, projects)?;
        tx.commit().map_err(db)
    }

    pub fn serves(&self, artifact: &str, project: &str) -> Result<bool, CoreError> {
        self.conn
            .query_row(
                "SELECT 1 FROM entry_projects WHERE ref = ?1 AND project_id = ?2",
                [artifact, project],
                |_| Ok(()),
            )
            .optional()
            .map(|r| r.is_some())
            .map_err(db)
    }

    pub fn projects_of(&self, artifact: &str) -> Result<Vec<String>, CoreError> {
        let mut st = self
            .conn
            .prepare("SELECT project_id FROM entry_projects WHERE ref = ?1 ORDER BY project_id")
            .map_err(db)?;
        let rows = st.query_map([artifact], |r| r.get(0)).map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    pub fn touch(&self, artifact: &str, now: i64) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE entries SET last_use_at = ?2 WHERE ref = ?1",
                params![artifact, now],
            )
            .map(drop)
            .map_err(db)
    }

    pub fn delete(&self, artifact: &str) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM entries WHERE ref = ?1", [artifact])
            .map(drop)
            .map_err(db)
    }

    /// Every row's ref (for the adoption's check that each has its file).
    pub fn refs(&self) -> Result<Vec<String>, CoreError> {
        let mut st = self.conn.prepare("SELECT ref FROM entries").map_err(db)?;
        let rows = st.query_map([], |r| r.get(0)).map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// The entries of `kind` made from `fingerprint`, newest first (ties by ref).
    pub fn of_fingerprint(
        &self,
        fingerprint: &str,
        kind: &ArtifactKind,
    ) -> Result<Vec<Entry>, CoreError> {
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT {COLUMNS} FROM entries WHERE fingerprint = ?1 AND kind = ?2 \
                 ORDER BY created_at DESC, ref"
            ))
            .map_err(db)?;
        let rows = st
            .query_map(params![fingerprint, kind.as_str()], entry)
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// The entries made from any of `fingerprints`, and those serving `project` (each
    /// unordered).
    pub fn listing(
        &self,
        fingerprints: &[String],
        project: Option<&str>,
    ) -> Result<(Vec<Entry>, Vec<Entry>), CoreError> {
        let mut out = Vec::new();
        let mut served = Vec::new();
        let mut by_fp = self
            .conn
            .prepare(&format!(
                "SELECT {COLUMNS} FROM entries WHERE fingerprint = ?1"
            ))
            .map_err(db)?;
        for fp in fingerprints {
            let rows = by_fp.query_map([fp], entry).map_err(db)?;
            out.extend(rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?);
        }
        if let Some(p) = project {
            let mut st = self
                .conn
                .prepare(&format!(
                    "SELECT {COLUMNS} FROM entries WHERE ref IN \
                     (SELECT ref FROM entry_projects WHERE project_id = ?1)"
                ))
                .map_err(db)?;
            let rows = st.query_map([p], entry).map_err(db)?;
            served.extend(rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?);
        }
        Ok((out, served))
    }

    /// Unpinned entries, least recently used first (ties by ref).
    pub fn eviction_order(&self) -> Result<Vec<Lru>, CoreError> {
        let mut st = self
            .conn
            .prepare(
                "SELECT ref, bytes FROM entries \
                 WHERE ref NOT IN (SELECT ref FROM pins) ORDER BY last_use_at, ref",
            )
            .map_err(db)?;
        let rows = st
            .query_map([], |r| {
                Ok(Lru {
                    artifact: r.get(0)?,
                    bytes: r.get::<_, i64>(1)? as u64,
                })
            })
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// `(entries, bytes, pinned entries)`.
    pub fn usage(&self) -> Result<(u64, u64, u64), CoreError> {
        let (n, bytes): (i64, i64) = self
            .conn
            .query_row(
                "SELECT count(*), coalesce(sum(bytes), 0) FROM entries",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db)?;
        let pinned: i64 = self
            .conn
            .query_row("SELECT count(DISTINCT ref) FROM pins", [], |r| r.get(0))
            .map_err(db)?;
        Ok((n as u64, bytes as u64, pinned as u64))
    }

    /// `(kind, entries)` of every kind with an entry, the kind's full name as stored.
    pub fn count_by_kind(&self) -> Result<Vec<(String, u64)>, CoreError> {
        let mut st = self
            .conn
            .prepare("SELECT kind, count(*) FROM entries GROUP BY kind ORDER BY kind")
            .map_err(db)?;
        let rows = st
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// Pins `artifact` for `holder`; false when there is no such entry.
    pub fn pin(&self, artifact: &str, holder: &str) -> Result<bool, CoreError> {
        if !self.contains(artifact)? {
            return Ok(false);
        }
        self.conn
            .execute(
                "INSERT OR IGNORE INTO pins (ref, holder) VALUES (?1, ?2)",
                params![artifact, holder],
            )
            .map_err(db)?;
        Ok(true)
    }

    /// Pins every entry made from `fingerprint` for `holder`; how many it did not hold already.
    pub fn pin_fingerprint(&self, fingerprint: &str, holder: &str) -> Result<u64, CoreError> {
        let n = self
            .conn
            .execute(
                "INSERT OR IGNORE INTO pins (ref, holder) \
                 SELECT ref, ?2 FROM entries WHERE fingerprint = ?1",
                params![fingerprint, holder],
            )
            .map_err(db)?;
        Ok(n as u64)
    }

    /// Removes `holder`'s pin of `artifact`, or with `None` every pin of `holder`; how many.
    pub fn unpin(&self, artifact: Option<&str>, holder: &str) -> Result<u64, CoreError> {
        let n = match artifact {
            Some(a) => self.conn.execute(
                "DELETE FROM pins WHERE ref = ?1 AND holder = ?2",
                params![a, holder],
            ),
            None => self
                .conn
                .execute("DELETE FROM pins WHERE holder = ?1", [holder]),
        }
        .map_err(db)?;
        Ok(n as u64)
    }

    pub fn pinned(&self, artifact: &str) -> Result<Vec<String>, CoreError> {
        let mut st = self
            .conn
            .prepare("SELECT holder FROM pins WHERE ref = ?1 ORDER BY holder")
            .map_err(db)?;
        let rows = st.query_map([artifact], |r| r.get(0)).map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    pub fn clear_pins(&self) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM pins", [])
            .map(drop)
            .map_err(db)
    }
}

fn add_projects(
    tx: &rusqlite::Transaction<'_>,
    artifact: &str,
    projects: &[String],
) -> Result<(), CoreError> {
    for p in projects {
        tx.execute(
            "INSERT OR IGNORE INTO entry_projects (ref, project_id) VALUES (?1, ?2)",
            params![artifact, p],
        )
        .map_err(db)?;
    }
    Ok(())
}
