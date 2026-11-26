//! Migration 0014: the `present` mark's version bump (#639, owner decision 2026-11-26).
//!
//! **Frozen at DB v14.** It writes literal values only, never current constants:
//!
//! - sets `meta` `formatVersion` and `minReaderVersion` to `"14"` (the runner sets
//!   `user_version` 14);
//! - adds the partial indexes `record_links_present` on `record_links (branch, seq)` and
//!   `record_links_present_from` on `record_links (from_branch)`, both for the kind `present`:
//!   the marks along a lineage, and those a source's undo stacks read as merged away, are a
//!   probe, not a scan of the links.
//!
//! No data rewritten. A merge now writes a `present` record (record format 5) and the
//! derived `merged` flags count it as the merge (arch D39: a changed derived computation needs
//! a step), so an older binary must refuse the database (`DB_TOO_NEW`) rather than misread the
//! records or keep the flags its old way. A database made before holds no mark: its flags are
//! what this code derives too, and a branch stuck there recovers on its next merge.

use rusqlite::Transaction;

use crate::StoreError;

/// The indexes (module docs), as a fresh database creates them too (`crate::db`).
pub(crate) const PRESENT_INDEX: &str = "
CREATE INDEX IF NOT EXISTS record_links_present ON record_links (branch, seq) WHERE kind = 'present';
CREATE INDEX IF NOT EXISTS record_links_present_from ON record_links (from_branch) WHERE kind = 'present';
";

pub(super) fn run(txn: &Transaction<'_>) -> Result<(), StoreError> {
    txn.execute_batch(
        "UPDATE meta SET value = '14' WHERE key IN ('formatVersion', 'minReaderVersion');",
    )?;
    txn.execute_batch(PRESENT_INDEX)?;
    Ok(())
}
