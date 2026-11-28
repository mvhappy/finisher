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
//! (`lineage`), as the read surfaces serve them, pending diffs filled first. The read ends at
//! the asset's newest `asset.add` that allocates its id (a placeholder: an edit's, or a merge's
//! or pick's copy of one; the inverse of a removal, in an undo, redo or revert or a copy of
//! one, names the id itself and is no add), the oldest record served: nothing below it is
//! read, on its branch or an ancestor. The rows a read spans (from the oldest it served, or its segment's
//! start, through `before`) are checked contiguous by their keys (`DB_ERROR` for a gap), without
//! reading them; a gap below the add is not this asset's.

use fin_core::{CommittedTx, Op};
use rusqlite::{Connection, params};

use super::lineage::{check_contiguous, lineage};
use crate::db::{self, to_i64};
use crate::{ServedTx, StoreError};

/// Whether `c` adds `asset` (module docs): an `asset.add` that allocates its id (a placeholder,
/// bound to `asset`). One with a literal id puts a removed asset back (a removal's inverse, in
/// an undo, redo or revert, or a merge's or pick's copy of one, which copies ops as they are);
/// a client names a new entity only by a placeholder (`Bindings::create`).
fn adds(c: &CommittedTx, asset: &str) -> bool {
    c.tx.ops.iter().any(|op| match op {
        Op::AssetAdd(a) => {
            a.id.starts_with('$') && c.bindings.get(&a.id).is_some_and(|id| id == asset)
        }
        _ => false,
    })
}

/// The rows `after < seq <= through` of `branch`, checked contiguous by their keys.
fn contiguous(conn: &Connection, branch: &str, after: u64, through: u64) -> Result<(), StoreError> {
    if through <= after || db::count_in(conn, branch, after, through)? == through - after {
        return Ok(());
    }
    check_contiguous(
        branch,
        after,
        Some(through),
        seqs(conn, branch, after, through)?.into_iter(),
    )
}

/// The rows of `branch`'s lineage with `seq <= through` naming `asset` (module docs), newest
/// first, at most `limit`, ending at its add.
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
        if crate::diffs::pending(conn, &seg.branch)?.is_some_and(|p| p > seg.after) {
            // The fill reads the whole segment: its gap is reported as one first.
            contiguous(conn, &seg.branch, seg.after, hi)?;
            crate::diffs::fill(conn, &seg.branch)?;
        }
        let left = limit - out.len() as u64;
        let (rows, added) =
            db::txs_naming_in(conn, &seg.branch, seg.after, hi, &needle, left, |c| {
                adds(c, asset)
            })?;
        let full = out.len() as u64 + rows.len() as u64 >= limit;
        // The rows read: down to the oldest served when it ended the read, else the segment's.
        let lo = match rows.last() {
            Some(c) if added || full => c.rev - 1,
            _ => seg.after,
        };
        contiguous(conn, &seg.branch, lo, hi)?;
        out.extend(rows);
        if added || full {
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
