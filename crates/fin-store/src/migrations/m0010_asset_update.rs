//! Migration 0010: the `asset.update` version bump (model schema 8: the `asset.update` op;
//! plan 7G Task 9, Decision 11).
//!
//! **Frozen at schema v10.** It writes literal values only, never current constants:
//!
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"10"` (the runner sets
//!   `user_version` 10).
//!
//! No table changes and no data rewritten: the database now holds model v8 records (with
//! `asset.update` ops), and an older binary must refuse it (`DB_TOO_NEW`) rather than fail row
//! by row. Old v1–v7 rows stay as written and are upgraded on every read.

use rusqlite::Transaction;

use crate::StoreError;

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    txn.execute_batch(
        "UPDATE meta SET value = '10' WHERE key IN ('formatVersion', 'minReaderVersion');",
    )?;
    Ok(())
}
