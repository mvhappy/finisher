//! Migration 0010: device namespaces (spec 4 §4.9.1 and §4.9.5, U2 stage 1; model schema 8).
//!
//! **Frozen at DB v10.** It writes literal values only, never current constants:
//!
//! - creates `id_counters (tag, kind, next)`: the id counters per namespace, keyed by the
//!   device tag (`''` for bare ids). A new table, by m0002's create-only rule; the old `ids`
//!   table stays and is no longer read;
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"10"` (the runner sets
//!   `user_version` 10).
//!
//! `meta` `namespaceN` and `namespaceTag` (the current namespace, a cache of the folder's
//! claims) are written when the device first claims, not here. No rows are copied from
//! `ids`: a database made before stage 1 belongs to a folder that opens `OLD_LAYOUT`, which
//! allocates nothing.

use rusqlite::Transaction;

use crate::StoreError;

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    // The table text matches `db::SCHEMA`'s, so fresh and migrated schemas compare equal.
    txn.execute_batch(
        "CREATE TABLE IF NOT EXISTS id_counters (
    tag TEXT NOT NULL,
    kind TEXT NOT NULL,
    next INTEGER NOT NULL,
    PRIMARY KEY (tag, kind)
);
UPDATE meta SET value = '10' WHERE key IN ('formatVersion', 'minReaderVersion');",
    )?;
    Ok(())
}
