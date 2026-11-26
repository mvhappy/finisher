//! Migration 0013: U2 stage 2's version bump (spec 4 §4.9.5; owner, 2026-11-23, #298 D1
//! question 2).
//!
//! **Frozen at DB v13.** It writes literal values only, never current constants:
//!
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"13"` (the runner sets
//!   `user_version` 13).
//!
//! No table changes and no data rewritten. Stage 2 moves `branch` and `branchSet` records to
//! the branch's own log (format 4), and a database made before it belongs to a folder that
//! opens read-only `OLD_LAYOUT` (project file 2), which is read, never converted. The branch
//! authority state is derived into `meta` rows (`authority:<branch>`) on every recompute, so
//! it needs no column. An older binary must refuse a stage-2 database (`DB_TOO_NEW`) rather
//! than misread the per-branch logs it indexes.

use rusqlite::Transaction;

use crate::StoreError;

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    txn.execute_batch(
        "UPDATE meta SET value = '13' WHERE key IN ('formatVersion', 'minReaderVersion');",
    )?;
    Ok(())
}
