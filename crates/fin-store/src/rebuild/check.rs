//! Is the file at our own database path damaged (rebuild it) or someone else's (refuse)?
//!
//! - Not an SQLite header (short, or bad magic): damaged.
//! - A valid header with a foreign, non-zero `application_id`: refused (`NOT_A_PROJECT_DB`,
//!   by `migrations::check`), never rebuilt over, unless its `meta.projectId` reads and is
//!   this project's: then only those 4 header bytes are damaged.
//! - Our `application_id`: `DB_TOO_NEW` is refused; SQLite reporting the schema or `meta`
//!   corrupt, or `NOT_A_PROJECT_DB` (the header says it is ours), is damage.
//! - `application_id` 0 (a sub-project 2 database, or any SQLite file): refused unless SQLite
//!   itself reports corruption.
//! - Any other failure (`SQLITE_BUSY`, `SQLITE_CANTOPEN`, an I/O error) is an error the open
//!   reports, never damage: a rebuild would swap a healthy database for one built from the
//!   folder (SYNC-7).
//! - Then `PRAGMA quick_check`, opened read-only (a read-only connection never checkpoints a
//!   WAL into a file that may be kept as the damaged copy).

use std::io::Read;
use std::path::Path;

use rusqlite::{Connection, ErrorCode};

use crate::StoreError;
use crate::migrations::{self, APPLICATION_ID};

const MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// `Some(problem)`: the database at `path` is ours and damaged. `Err`: refused, or the file
/// cannot be read at all.
pub(crate) fn damaged(path: &Path, project_id: &str) -> Result<Option<String>, StoreError> {
    let mut head = [0u8; 100];
    let n = {
        let mut f = std::fs::File::open(path).map_err(StoreError::io(path))?;
        let mut n = 0;
        while n < head.len() {
            match f.read(&mut head[n..]).map_err(StoreError::io(path))? {
                0 => break,
                k => n += k,
            }
        }
        n
    };
    if n < head.len() || &head[..16] != MAGIC {
        return Ok(Some("not an SQLite database header".to_string()));
    }
    let app = u32::from_be_bytes([head[68], head[69], head[70], head[71]]);
    let ours = i64::from(app) == i64::from(APPLICATION_ID);
    if app != 0 && !ours {
        let id = open_read_only(path).ok().and_then(|c| {
            c.query_row("SELECT value FROM meta WHERE key = 'projectId'", [], |r| {
                r.get::<_, String>(0)
            })
            .ok()
        });
        if id.as_deref() == Some(project_id) {
            return Ok(Some(format!(
                "the header's application_id is {app:#x}, but meta.projectId is this project's"
            )));
        }
    }
    match migrations::check(path) {
        Ok(_) => {}
        Err(e) if is_damage(&e, ours) => return Ok(Some(problem(&e))),
        Err(e) => return Err(e),
    }
    quick_check(path)
}

/// Whether a failure to read the schema or `meta` is damage (module docs): SQLite's corrupt or
/// not-a-database, which `migrations::check` reports as `NOT_A_PROJECT_DB` (damage only under
/// our own `application_id`). `DB_TOO_NEW`, BUSY, CANTOPEN and I/O errors are not.
fn is_damage(e: &StoreError, ours: bool) -> bool {
    match e {
        StoreError::Db(e) => is_corruption(e),
        StoreError::Core(c) => ours && c.code == "NOT_A_PROJECT_DB",
        StoreError::Json(_) | StoreError::Io { .. } => false,
    }
}

fn problem(e: &StoreError) -> String {
    match e {
        StoreError::Core(c) => format!("{}: {}", c.code, c.message),
        other => other.to_string(),
    }
}

/// `Some(problem)` when `PRAGMA quick_check` fails (or SQLite reports the file corrupt while
/// checking).
pub(crate) fn quick_check(path: &Path) -> Result<Option<String>, StoreError> {
    let checked = open_read_only(path).and_then(|c| {
        let mut stmt = c.prepare("PRAGMA quick_check(20)")?;
        let rows: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    });
    match checked {
        Ok(rows) if rows == ["ok"] => Ok(None),
        Ok(rows) => Ok(Some(rows.join("; "))),
        Err(e) if is_corruption(&e) => Ok(Some(e.to_string())),
        Err(e) => Err(e.into()),
    }
}

/// A read-only connection that never checkpoints, switches the journal mode or creates
/// `-wal`/`-shm` beside the file ([`migrations::open_inspect`]).
pub(crate) fn open_read_only(path: &Path) -> rusqlite::Result<Connection> {
    migrations::open_inspect(path)
}

/// SQLite says the file is damaged.
pub(crate) fn is_corruption(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _)
        if matches!(f.code, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::ffi;

    fn sqlite(code: i32) -> StoreError {
        StoreError::Db(rusqlite::Error::SqliteFailure(ffi::Error::new(code), None))
    }

    /// SYNC-7: only corruption is damage; a busy or unopenable database is an error.
    #[test]
    fn only_corruption_is_damage() {
        for ours in [true, false] {
            assert!(is_damage(&sqlite(ffi::SQLITE_CORRUPT), ours));
            assert!(is_damage(&sqlite(ffi::SQLITE_NOTADB), ours));
            for code in [
                ffi::SQLITE_BUSY,
                ffi::SQLITE_CANTOPEN,
                ffi::SQLITE_LOCKED,
                ffi::SQLITE_IOERR,
                ffi::SQLITE_NOMEM,
            ] {
                assert!(!is_damage(&sqlite(code), ours), "{code}");
            }
            let core = |code: &'static str| StoreError::Core(fin_core::CoreError::new(code, "x"));
            assert_eq!(is_damage(&core("NOT_A_PROJECT_DB"), ours), ours);
            assert!(!is_damage(&core("DB_TOO_NEW"), ours));
            let io = StoreError::Io {
                path: "x".into(),
                source: std::io::ErrorKind::Other.into(),
            };
            assert!(!is_damage(&io, ours));
        }
    }
}
