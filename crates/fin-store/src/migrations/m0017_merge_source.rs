//! Migration 0017: the merge-source version bump (model schema 13: a merged caption has no
//! source, and `caption.merge`'s internal `keepSource` for merges stored before; #728).
//!
//! **Frozen at schema v17.** It writes literal values only, never current constants:
//!
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"17"` (the runner sets
//!   `user_version` 17).
//!
//! No table changes and no data rewritten: the database now holds model v13 records (whose
//! `caption.merge` drops the source, where an older binary would keep one), and an older binary
//! must refuse it (`DB_TOO_NEW`) rather than replay a merge to another caption. Older rows stay
//! as written and are upgraded on every read (their merges gain `keepSource`).

use rusqlite::Transaction;

use crate::StoreError;

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    txn.execute_batch(
        "UPDATE meta SET value = '17' WHERE key IN ('formatVersion', 'minReaderVersion');",
    )?;
    Ok(())
}
