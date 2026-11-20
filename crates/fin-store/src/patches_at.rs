//! [`Store::patches_page_at`] (arch D50, #320, design review 2026-11-19 P-3 and P-7): a page of
//! a branch's committed records as patches ([`fin_core::patch`]), for `patches.subscribe`'s
//! clients, which keep an id-indexed copy of the project and do not replay ops.

use fin_core::CommittedTx;
use fin_core::patch::{self, PatchRecord};
use serde_json::json;

use crate::db::{self, RecordRow};
use crate::{Generation, Store, StoreError, branch, branch_not_found, history};

/// A record whose patch is larger than this (its JSON, in bytes) is sent as a `resync` record
/// without values (P-7): the client reads `snapshot.get` instead.
const PATCH_RESYNC_BYTES: u64 = 4 << 20;

impl Store {
    /// At most `limit` committed records on `branch` (a reference) with `rev > after` (revs
    /// `after + 1 ..= after + limit`, as [`Store::ops_page_at`]), each as the patch between the
    /// states either side of its rev, with the branch's generation, read together. The page also
    /// stops before the record that would take its JSON past `max_bytes`, but always holds one
    /// record when there is one. A record whose patch is over 4 MiB of JSON is
    /// [`PatchRecord::resync`]. Below the fork the records are the ancestors' (each `branch`
    /// names the branch that holds it). An empty page: nothing above `after`.
    ///
    /// The state after `after` is [`Store::project_at`]'s, and its errors are this call's:
    /// `REV_UNAVAILABLE {reason: folded}` when the store can no longer rebuild it (after a
    /// compaction). Each record is then replayed as the store replays its history.
    pub fn patches_page_at(
        &self,
        branch: &str,
        after: u64,
        limit: u64,
        max_bytes: u64,
    ) -> Result<(Generation, Vec<PatchRecord>), StoreError> {
        let txn = self.conn.unchecked_transaction()?;
        let id = self.resolve_branch(branch)?;
        if db::latest_rev(&self.conn, &id)?.is_none() {
            return Err(branch_not_found(branch).into());
        }
        let through = after.saturating_add(limit.max(1)).min(self.head_of(&id));
        let mut page = Vec::new();
        if through > after {
            let mut project = self.project_at(&id, after)?;
            let records = branch::lineage::records_between(&self.conn, &id, after, through)?;
            let rows = rows_of(&self.conn, &records)?;
            let (mut flat, mut bytes) = (patch::flatten(&project), 0u64);
            for (c, row) in records.iter().zip(&rows) {
                let next = db::replay_row(&project, &c.tx.branch, row)?.project;
                let next_flat = patch::flatten(&next);
                let mut record = PatchRecord::new(c, patch::diff(&flat, &next_flat));
                let mut size = json_len(&record)?;
                if size > PATCH_RESYNC_BYTES {
                    record = PatchRecord::resync(c);
                    size = json_len(&record)?;
                }
                if !page.is_empty() && bytes.saturating_add(size) > max_bytes {
                    break;
                }
                bytes = bytes.saturating_add(size);
                page.push(record);
                (project, flat) = (next, next_flat);
            }
        }
        let generation = history::generation(&txn, &id)?;
        txn.commit()?;
        Ok((generation, page))
    }
}

/// The stored rows of `records` (a lineage's, in rev order), one read per run of records one
/// branch holds. A row that is not its record's is damage (`DB_ERROR`).
fn rows_of(
    conn: &rusqlite::Connection,
    records: &[CommittedTx],
) -> Result<Vec<RecordRow>, StoreError> {
    let mut rows = Vec::with_capacity(records.len());
    for run in records.chunk_by(|a, b| a.tx.branch == b.tx.branch && b.rev == a.rev + 1) {
        let (first, last) = (&run[0], &run[run.len() - 1]);
        rows.extend(db::record_rows_in(
            conn,
            &first.tx.branch,
            first.rev - 1,
            Some(last.rev),
        )?);
    }
    let mismatch = rows.len() != records.len()
        || rows
            .iter()
            .zip(records)
            .any(|(r, c)| r.0 != c.rev || r.1 != c.tx.tx_id);
    if mismatch {
        return Err(fin_core::CoreError::new(
            "DB_ERROR",
            "the stored rows are not the records the lineage reads",
        )
        .with_details(json!({ "revs": records.iter().map(|c| c.rev).collect::<Vec<_>>() }))
        .with_fix("rebuild the project database (fin project rebuild)")
        .into());
    }
    Ok(rows)
}

fn json_len(record: &PatchRecord) -> Result<u64, StoreError> {
    Ok(serde_json::to_vec(record)?.len() as u64)
}
