//! Diffs a seeded rebuild did not compute (`crate::rebuild`).
//!
//! A rebuild seeded from a folder snapshot at seq `S` stores the records `1..=S` without
//! replaying them: the snapshot is the state after `S`. Their `txs.diff` (which only a
//! replay computes) is stored as [`NOT_STORED`] and `meta` `diffsPending.<branch>` = `S`,
//! and so are the database snapshots at multiples of [`SNAPSHOT_EVERY`] below `S`. The first
//! read that needs one of those diffs ([`crate::branch::lineage::records_since`] reaching
//! below `S` on that branch, also from a descendant branch; [`crate::db::find_tx`] of such a
//! row) runs [`fill`]: one replay from the branch's start (rev 0, or its fork) through `S`
//! that writes the diffs and those snapshots, and drops the seed's own snapshot row when it
//! is not at a multiple of [`SNAPSHOT_EVERY`] and holds the replayed state, which is not
//! partial (`crate::partial`). The database is then exactly what a full replay would have
//! built (tested). A seed whose state differs from the replay keeps its row; `Store::verify`
//! reports it (`replay_matches_live`).

use rusqlite::{Connection, params};

use crate::StoreError;
use crate::db::{self, SNAPSHOT_EVERY, to_i64};
use crate::partial::{Mark, earliest};

/// The `txs.diff` of a row whose diff is not computed yet (JSON `null`, never a diff).
pub(crate) const NOT_STORED: &str = "null";

/// `meta` key: the highest seq of `branch` whose diff may not be stored yet.
pub(crate) fn pending_key(branch: &str) -> String {
    format!("diffsPending.{branch}")
}

/// The highest seq of `branch` whose diff may not be stored yet.
pub(crate) fn pending(conn: &Connection, branch: &str) -> Result<Option<u64>, StoreError> {
    Ok(db::meta(conn, &pending_key(branch))?.and_then(|v| v.parse().ok()))
}

/// Records that the diffs of `branch` through `seq` are not stored.
pub(crate) fn set_pending(conn: &Connection, branch: &str, seq: u64) -> Result<(), StoreError> {
    db::set_meta(conn, &pending_key(branch), &seq.to_string())
}

/// How many rows [`fill`] reads at a time: the replay holds one page of records (and the
/// state), never the whole branch.
const FILL_PAGE: u64 = 256;

/// Computes and stores the missing diffs of `branch` (module docs), inside a savepoint, so it
/// works within the caller's transaction or alone.
pub(crate) fn fill(conn: &Connection, branch: &str) -> Result<(), StoreError> {
    fill_paged(conn, branch, FILL_PAGE)
}

/// [`fill`], reading the rows `page` seqs at a time (seqs are dense per branch, so a page is
/// at most `page` rows; a gap only makes a page short or empty).
pub(crate) fn fill_paged(conn: &Connection, branch: &str, page: u64) -> Result<(), StoreError> {
    let page = page.max(1);
    let Some(through) = pending(conn, branch)? else {
        return Ok(());
    };
    conn.execute_batch("SAVEPOINT fill_diffs")?;
    let run = || -> Result<(), StoreError> {
        // A branch's own rows start after its fork, from the parent's state there.
        let segs = crate::branch::lineage::lineage(conn, branch)?;
        let start = segs.first().map_or(0, |s| s.after);
        // No snapshot of a partial state (arch D39, `crate::partial`): the mark of the state
        // this replay builds, from its start (the fork snapshot's, or the parent's state's
        // there, and the newer records below it whose read left something out) and each row
        // replayed on it. Not the head's: the head may rest on another snapshot.
        let (mut project, mut partial) = match db::pick_snapshot(conn, branch, start, start)?.0 {
            Some(p) => (p.project, p.mark),
            None if start > 0 => {
                let built = crate::branch::lineage::build(conn, &segs, start, true)?;
                (built.project, built.mark)
            }
            None => return Err(crate::branch_not_found(branch).into()),
        };
        partial = earliest(
            partial,
            crate::branch::lineage::read_mark(conn, &segs, 0, start)?,
        );
        let mut update = conn
            .prepare("UPDATE txs SET diff = ?3 WHERE branch = ?1 AND seq = ?2 AND diff = 'null'")?;
        let mut after = start;
        while after < through {
            let last = after.saturating_add(page).min(through);
            // A page may be empty (a gap in seqs): the next one is read all the same.
            let rows = db::record_rows_in(conn, branch, after, Some(last))?;
            for row in &rows {
                let r = db::replay_row_parts(&project, branch, row)?;
                partial = earliest(partial, r.left().map(Mark::from));
                let applied = r.applied;
                update.execute(params![
                    branch,
                    to_i64(row.0)?,
                    serde_json::to_string(&applied.diff)?
                ])?;
                project = applied.project;
                if row.0.is_multiple_of(SNAPSHOT_EVERY)
                    && !partial.is_some_and(|m| m.covers(row.0))
                    && db::snapshot_at(conn, branch, row.0)?.is_none()
                {
                    db::insert_snapshot(conn, branch, row.0, &project)?;
                }
            }
            after = last;
        }
        // The seed's own snapshot goes, never a branch's fork snapshot (Decision 14): a
        // child seeded at its fork seq has no rows to replay, and that row is its start. Nor
        // when the replay is partial: the same project, but a cold read would then start from
        // a marked basis, where the seed's row gives an unmarked one (arch D39).
        if through > start
            && partial.is_none()
            && !through.is_multiple_of(SNAPSHOT_EVERY)
            && db::snapshot_at(conn, branch, through)?.as_ref() == Some(&project)
        {
            conn.execute(
                "DELETE FROM snapshots WHERE branch = ?1 AND seq = ?2",
                params![branch, to_i64(through)?],
            )?;
        }
        conn.execute(
            "DELETE FROM meta WHERE key = ?1",
            params![pending_key(branch)],
        )?;
        Ok(())
    };
    match run() {
        Ok(()) => {
            conn.execute_batch("RELEASE fill_diffs")?;
            Ok(())
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK TO fill_diffs; RELEASE fill_diffs");
            Err(e)
        }
    }
}
