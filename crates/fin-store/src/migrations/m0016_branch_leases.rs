//! Migration 0016: U2 stage 3's branch leases (spec 4 §4.9.3, §4.9.5).
//!
//! **Frozen at DB v16.** It writes literal values only, never current constants:
//!
//! - creates `lease_branches(branch TEXT PRIMARY KEY, epoch INTEGER NOT NULL)`: per branch,
//!   the highest lease epoch this database has seen committed under, the floor a new
//!   acquisition of that branch starts above (Task 13b reads and raises it) so an epoch is never
//!   reused across restarts even when the folder's record, claims and segments above it are
//!   gone. No `run` or `released` column: the branch's record in the folder is the authority
//!   for who holds it; the row only remembers how high its epochs went;
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"16"` (the runner sets
//!   `user_version` 16).
//!
//! No data rewritten. An older binary must refuse a stage-3 database (`DB_TOO_NEW`): it would
//! write without raising the floor, and a later stage-3 open could then reuse an epoch.

use rusqlite::Transaction;

use crate::StoreError;

/// The table (module docs), as a fresh database creates it too (`crate::db`).
pub(crate) const LEASE_BRANCHES: &str =
    "CREATE TABLE IF NOT EXISTS lease_branches (branch TEXT PRIMARY KEY, epoch INTEGER NOT NULL);";

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    txn.execute_batch(
        "UPDATE meta SET value = '16' WHERE key IN ('formatVersion', 'minReaderVersion');",
    )?;
    txn.execute_batch(LEASE_BRANCHES)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use fin_core::upgrade::StepClass;
    use rusqlite::Connection;
    use serde_json::json;

    use super::super::{APPLICATION_ID, DB_VERSION, STEPS, version_for};
    use crate::StoreError;

    /// U2 stage 3 (spec 4 §4.9.5): a database at version 15 becomes version 16 by m0016 alone
    /// (no model step), with `lease_branches` as its one new table, so a DB 15 reader answers
    /// `DB_TOO_NEW` and this one opens it.
    #[test]
    fn m0016_adds_lease_branches_and_locks_a_db_15_reader_out() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("p.fdb");
        let mut conn = Connection::open(&path).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 15;
             CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta VALUES ('formatVersion', '15'), ('minReaderVersion', '15');"
        ))
        .unwrap();
        assert_eq!(version_for(&conn, &path, 15).unwrap(), 15);
        let step = STEPS.iter().find(|s| s.from == 15).unwrap();
        assert_eq!((step.class, step.model), (StepClass::Breaking, None));
        let txn = conn.transaction().unwrap();
        (step.run)(&txn).unwrap();
        txn.pragma_update(None, "user_version", 16).unwrap();
        txn.commit().unwrap();

        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(tables, ["lease_branches", "meta"]);
        // (name, type, notnull, pk) of each column: no `run`, no `released`.
        let columns: Vec<(String, String, bool, i64)> = conn
            .prepare("PRAGMA table_info(lease_branches)")
            .unwrap()
            .query_map([], |r| Ok((r.get(1)?, r.get(2)?, r.get(3)?, r.get(5)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            columns,
            [
                ("branch".into(), "TEXT".into(), false, 1),
                ("epoch".into(), "INTEGER".into(), true, 0),
            ]
        );
        let meta = |key: &str| -> String {
            conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(
            (meta("formatVersion"), meta("minReaderVersion")),
            ("16".into(), "16".into())
        );

        let Err(StoreError::Core(e)) = version_for(&conn, &path, 15) else {
            panic!("a DB 15 reader opens a version 16 database")
        };
        assert_eq!(e.code, "DB_TOO_NEW");
        assert_eq!(
            (
                &e.details["dbVersion"],
                &e.details["minReaderVersion"],
                &e.details["supported"]
            ),
            (&json!(16), &json!(16), &json!(15))
        );
        assert_eq!(version_for(&conn, &path, DB_VERSION).unwrap(), 16);
    }
}
