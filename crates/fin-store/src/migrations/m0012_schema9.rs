//! Migration 0012: the model-schema-9 version bump (arch D40, plan arch-schema9 Task 8: an
//! asset's `location` in place of its `path`, `contentHash`, `asset.hash`).
//!
//! **Frozen at DB v12.** It writes literal values only, never current constants:
//!
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"12"` (the runner sets
//!   `user_version` 12);
//! - adds the index `txs_newer` on `txs (branch, schema_version, seq)`: whether a branch holds
//!   records above a reader's model version is a probe of it, not a scan of every row (arch
//!   D39: a reader looks for newer records it reads only in part on every cold head);
//! - adds `snapshots.model_version` (the row JSON's `schemaVersion`) and `snapshots.partial`
//!   (1 when the JSON holds `partialSince`), filled for every row here and by every writer of
//!   a row after, with the index `snapshots_kind` on `(branch, seq, model_version, partial)`:
//!   whether a snapshot is one a reader builds in full is a probe of the index, not a read of
//!   its JSON (arch D39: a cached state's basis check, the plain probes). A row whose JSON is
//!   updated in place gets both back to `NULL` (trigger `snapshots_json`), which readers take
//!   as "read the JSON", as they do for a row written without them.
//!
//! No data rewritten: the database now holds model v9 records, and an older binary must
//! refuse it (`DB_TOO_NEW`) rather than fail row by row. A development database migrated to
//! v12 before the two `snapshots` columns were added is not supported: rebuild it
//! (`fin project rebuild`).
//! Old v1–v8 rows stay as written and are upgraded on every read; the roots a `location`
//! names live in `control.db`, so the project database gains no table.

use rusqlite::Transaction;

use crate::StoreError;

/// The index and the trigger of the `snapshots` kind columns (module docs), as a fresh
/// database creates them too (`crate::db`), so both have the same schema.
pub(crate) const SNAPSHOTS_KIND: &str = "
CREATE INDEX IF NOT EXISTS snapshots_kind ON snapshots (branch, seq, model_version, partial);
CREATE TRIGGER IF NOT EXISTS snapshots_json AFTER UPDATE OF json ON snapshots BEGIN
    UPDATE snapshots SET model_version = NULL, partial = NULL
    WHERE branch = NEW.branch AND seq = NEW.seq;
END;
";

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    txn.execute_batch(
        "UPDATE meta SET value = '12' WHERE key IN ('formatVersion', 'minReaderVersion');
         CREATE INDEX IF NOT EXISTS txs_newer ON txs (branch, schema_version, seq);",
    )?;
    // A database set back to 11 may have them already (tests do).
    let has: bool = txn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('snapshots')
                        WHERE name = 'model_version')",
        [],
        |r| r.get(0),
    )?;
    if !has {
        txn.execute_batch(
            "ALTER TABLE snapshots ADD COLUMN model_version INTEGER;
             ALTER TABLE snapshots ADD COLUMN partial INTEGER;",
        )?;
    }
    txn.execute_batch(
        "UPDATE snapshots SET
             model_version = COALESCE(json_extract(json, '$.schemaVersion'), 0),
             partial = json_type(json, '$.partialSince') IS NOT NULL;",
    )?;
    txn.execute_batch(SNAPSHOTS_KIND)?;
    Ok(())
}
