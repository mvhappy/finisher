//! Migration 0012: the model-schema-9 version bump (arch D40, plan arch-schema9 Task 8: an
//! asset's `location` in place of its `path`, `contentHash`, `asset.hash`).
//!
//! **Frozen at DB v12.** It writes literal values only, never current constants:
//!
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"12"` (the runner sets
//!   `user_version` 12);
//! - adds the index `txs_newer` on `txs (branch, schema_version, seq)`: whether a branch holds
//!   records above a reader's model version is a probe of it, not a scan of every row (arch
//!   D39: a reader looks for newer records it reads only in part on every cold head).
//!
//! No table changes and no data rewritten: the database now holds model v9 records, and an
//! older binary must refuse it (`DB_TOO_NEW`) rather than fail row by row.
//! Old v1–v8 rows stay as written and are upgraded on every read; the roots a `location`
//! names live in `control.db`, so the project database gains no table.

use rusqlite::Transaction;

use crate::StoreError;

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    txn.execute_batch(
        "UPDATE meta SET value = '12' WHERE key IN ('formatVersion', 'minReaderVersion');
         CREATE INDEX IF NOT EXISTS txs_newer ON txs (branch, schema_version, seq);",
    )?;
    Ok(())
}
