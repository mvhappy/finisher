//! Migration 0009: the layers version bump (model schema 7: `matte` assets, the `fit` item
//! parameter and `CaptionStyle.animation`; sub-project 6 spec §4.4, plan 6D Task 4).
//!
//! **Frozen at schema v9.** It writes literal values only, never current constants:
//!
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"9"` (the runner sets
//!   `user_version` 9).
//!
//! No table changes and no data rewritten: the database now holds model v7 records and
//! snapshots (`matte` assets, items with `fit`, styles with `animation`), and an older binary
//! must refuse it (`DB_TOO_NEW`) rather than fail row by row. Old v1–v6 rows stay as written
//! and are upgraded on every read.

use rusqlite::Transaction;

use crate::StoreError;

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    txn.execute_batch(
        "UPDATE meta SET value = '9' WHERE key IN ('formatVersion', 'minReaderVersion');",
    )?;
    Ok(())
}
