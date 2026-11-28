//! Migration 0018: the `item.relink` version bump (model schema 14: an op that repoints an
//! item at another asset; plan 6E Task 28, owner decision OD2d).
//!
//! **Frozen at schema v18.** It writes literal values only, never current constants:
//!
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"18"` (the runner sets
//!   `user_version` 18).
//!
//! No table changes and no data rewritten: the database now holds model v14 records, whose
//! `item.relink` changes the asset of an item an older binary knows, so an older binary must
//! refuse it (`DB_TOO_NEW`) rather than skip the op and show the old asset. Older rows stay as
//! written.

use rusqlite::Transaction;

use crate::StoreError;

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    txn.execute_batch(
        "UPDATE meta SET value = '18' WHERE key IN ('formatVersion', 'minReaderVersion');",
    )?;
    Ok(())
}
