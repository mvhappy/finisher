//! [`Store::patches_page_at`] (arch D50, #320, design review 2026-11-19 P-3 and P-7): a page of
//! a branch's committed records as patches ([`fin_core::patch`]), for `patches.subscribe`'s
//! clients, which keep an id-indexed copy of the project and do not replay ops.

use fin_core::patch::{self, PatchRecord};

use crate::db;
use crate::{Generation, Store, StoreError, branch, branch_not_found, history};

/// A record whose patch is larger than this (its JSON, in bytes) is sent as a `resync` record
/// without values (P-7): the client reads `snapshot.get` instead.
const PATCH_RESYNC_BYTES: u64 = 4 << 20;

/// The raw rows a page reads at a time (S-2): a page cut by `max_bytes` reads at most this
/// many rows past its cut, and decodes none of them.
const ROWS_PER_READ: u64 = 16;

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
    /// compaction). Each record is then replayed as the store replays its history, from its raw
    /// row: no record past the one that does not fit is replayed or decoded, and nothing is
    /// written (no pending diff is filled).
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
            let (mut flat, mut bytes, mut at) = (patch::flatten(&project), 0u64, after);
            'page: while at < through {
                let hi = at.saturating_add(ROWS_PER_READ).min(through);
                for (holder, row) in branch::lineage::rows_between(&self.conn, &id, at, hi)? {
                    // A record's JSON is never empty: a full page takes no more.
                    if !page.is_empty() && bytes >= max_bytes {
                        break 'page;
                    }
                    let (applied, stored) = db::replay_row_record(&project, &holder, &row)?;
                    let next_flat = patch::flatten(&applied.project);
                    let diff = patch::diff(&flat, &next_flat);
                    let mut record = PatchRecord::from_record(&stored, Some(diff));
                    let mut size = json_len(&record)?;
                    if size > PATCH_RESYNC_BYTES {
                        record = PatchRecord::from_record(&stored, None);
                        size = json_len(&record)?;
                    }
                    if !page.is_empty() && bytes.saturating_add(size) > max_bytes {
                        break 'page;
                    }
                    bytes = bytes.saturating_add(size);
                    page.push(record);
                    (project, flat) = (applied.project, next_flat);
                }
                at = hi;
            }
        }
        let generation = history::generation(&txn, &id)?;
        txn.commit()?;
        Ok((generation, page))
    }
}

fn json_len(record: &PatchRecord) -> Result<u64, StoreError> {
    Ok(serde_json::to_vec(record)?.len() as u64)
}
