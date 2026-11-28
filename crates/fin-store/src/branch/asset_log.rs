//! The records of a branch that name one asset (6E Task 29, spec 6 §31.2): an automatic
//! refresh's aftermath and `fin asset refresh --undo` read an asset's refreshes, and the undos,
//! redos and reverts of them, from its log, back to its `asset.add`. `history.log` serves every
//! record; on a long project that is thousands of records parsed for one asset. This reads
//! only the rows whose stored record or diff holds the asset's id as a JSON string (an op's
//! `id`, an add's binding, a diff's change, an undo's inverse ops all name it so; a record
//! that names it elsewhere, a clip's `asset`, is read too, and the caller looks closer).
//!
//! As `history.log` (`Store::log`): the newest `limit` such records below rev `before`
//! (default: through the head), oldest first, across the fork into the branch's ancestors
//! (`lineage`), as the read surfaces serve them, pending diffs filled first; each lineage
//! branch's rows are checked contiguous by their keys (`DB_ERROR` for a gap), without
//! reading them.

use rusqlite::{Connection, params};

use super::lineage::{check_contiguous, lineage};
use crate::db::{self, to_i64};
use crate::{ServedTx, StoreError};

/// The rows of `branch`'s lineage with `seq <= through` naming `asset` (module docs), newest
/// first, at most `limit`.
fn naming_through(
    conn: &Connection,
    branch: &str,
    asset: &str,
    through: u64,
    limit: u64,
) -> Result<Vec<ServedTx>, StoreError> {
    let needle = serde_json::to_string(asset)?;
    let mut out: Vec<ServedTx> = vec![];
    for seg in lineage(conn, branch)? {
        let hi = seg.through.map_or(through, |t| t.min(through));
        if hi <= seg.after {
            continue;
        }
        if db::count_in(conn, &seg.branch, seg.after, hi)? != hi - seg.after {
            check_contiguous(
                &seg.branch,
                seg.after,
                Some(hi),
                seqs(conn, &seg.branch, seg.after, hi)?.into_iter(),
            )?;
        }
        if crate::diffs::pending(conn, &seg.branch)?.is_some_and(|p| p > seg.after) {
            crate::diffs::fill(conn, &seg.branch)?;
        }
        let left = limit - out.len() as u64;
        out.extend(db::txs_naming_in(
            conn,
            &seg.branch,
            seg.after,
            hi,
            &needle,
            left,
        )?);
        if out.len() as u64 >= limit {
            break;
        }
    }
    Ok(out)
}

/// The seqs `branch` holds with `after < seq <= through`, in order (a gap's report).
fn seqs(conn: &Connection, branch: &str, after: u64, through: u64) -> Result<Vec<u64>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT seq FROM txs WHERE branch = ?1 AND seq > ?2 AND seq <= ?3 ORDER BY seq",
    )?;
    let rows = stmt.query_map(params![branch, to_i64(after)?, to_i64(through)?], |r| {
        r.get::<_, i64>(0)
    })?;
    rows.map(|r| db::to_u64(r?)).collect()
}

impl crate::Store {
    /// The records of `branch` that name `asset` (module docs): its head, and the newest
    /// `limit` of them below rev `before` (default: through the head), oldest first.
    pub fn log_of_asset(
        &self,
        branch: &str,
        asset: &str,
        before: Option<u64>,
        limit: u64,
    ) -> Result<crate::HistoryLog, StoreError> {
        let id = self.resolve_branch(branch)?;
        if db::latest_rev(&self.conn, &id)?.is_none() {
            return Err(crate::branch_not_found(branch).into());
        }
        let head = self.head_of(&id);
        let through = before.map_or(head, |b| b.saturating_sub(1).min(head));
        let mut records = naming_through(&self.conn, &id, asset, through, limit)?;
        records.reverse();
        let generation = self.generation_token(&id);
        Ok(crate::HistoryLog {
            head,
            generation,
            records,
        })
    }
}
