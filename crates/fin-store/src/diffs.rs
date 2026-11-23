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
//! is not at a multiple of [`SNAPSHOT_EVERY`] and holds the replayed state. The database is
//! then exactly what a full replay would have built (tested). [`fill`] compares the seed
//! with the replay at `S` whether or not `S` is a multiple of [`SNAPSHOT_EVERY`]: a seed
//! whose state differs keeps its row, and `meta` `seedDiffers.<branch>` = `S` records it,
//! shown as the status warning `SEED_DIFFERS` until a rebuild (#384); `Store::verify`
//! reports it too (`replay_matches_live`).

use rusqlite::{Connection, params};

use crate::StoreError;
use crate::db::{self, SNAPSHOT_EVERY, to_i64};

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

/// `meta` key: the seq of `branch`'s seed that differs from the log's replay (#384).
fn differs_key(branch: &str) -> String {
    format!("seedDiffers.{branch}")
}

/// Every `meta` row of `prefix` as `branch → seq`.
fn by_branch(
    conn: &Connection,
    prefix: &str,
) -> Result<std::collections::BTreeMap<String, u64>, StoreError> {
    let mut st = conn.prepare("SELECT key, value FROM meta WHERE substr(key, 1, ?2) = ?1")?;
    let rows = st.query_map(params![prefix, prefix.len() as i64], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out = std::collections::BTreeMap::new();
    for row in rows {
        let (k, v) = row?;
        if let (Some(b), Ok(seq)) = (k.strip_prefix(prefix), v.parse()) {
            out.insert(b.to_string(), seq);
        }
    }
    Ok(out)
}

/// The seeds [`fill`] found to differ from the replay, by branch.
pub(crate) fn seeds_differ(
    conn: &Connection,
) -> Result<std::collections::BTreeMap<String, u64>, StoreError> {
    by_branch(conn, "seedDiffers.")
}

/// The branches whose diffs a seeded rebuild has not computed yet, with the seed's seq.
pub(crate) fn pending_all(
    conn: &Connection,
) -> Result<std::collections::BTreeMap<String, u64>, StoreError> {
    by_branch(conn, "diffsPending.")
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
        let start = crate::branch::lineage::lineage(conn, branch)?
            .first()
            .map_or(0, |s| s.after);
        let mut project = match db::snapshot_at(conn, branch, start)? {
            Some(p) => p,
            None if start > 0 => crate::branch::lineage::state_at(conn, branch, start)?,
            None => return Err(crate::branch_not_found(branch).into()),
        };
        let mut update = conn
            .prepare("UPDATE txs SET diff = ?3 WHERE branch = ?1 AND seq = ?2 AND diff = 'null'")?;
        let mut after = start;
        while after < through {
            let last = after.saturating_add(page).min(through);
            // A page may be empty (a gap in seqs): the next one is read all the same.
            let rows = db::record_rows_in(conn, branch, after, Some(last))?;
            for row in &rows {
                let applied = db::replay_row(&project, branch, row)?;
                update.execute(params![
                    branch,
                    to_i64(row.0)?,
                    serde_json::to_string(&applied.diff)?
                ])?;
                project = applied.project;
                if row.0.is_multiple_of(SNAPSHOT_EVERY)
                    && db::snapshot_at(conn, branch, row.0)?.is_none()
                {
                    db::insert_snapshot(conn, branch, row.0, &project)?;
                }
            }
            after = last;
        }
        // The seed is compared with the replay, on a multiple of SNAPSHOT_EVERY too (#384).
        // A matching seed's own snapshot goes off a multiple, never a branch's fork snapshot
        // (Decision 14): a child seeded at its fork seq has no rows to replay, and that row
        // is its start. A differing seed keeps its row and is recorded.
        if through > start {
            match db::snapshot_at(conn, branch, through)? {
                Some(seed) if seed != project => {
                    db::set_meta(conn, &differs_key(branch), &through.to_string())?;
                }
                Some(_) if !through.is_multiple_of(SNAPSHOT_EVERY) => {
                    conn.execute(
                        "DELETE FROM snapshots WHERE branch = ?1 AND seq = ?2",
                        params![branch, to_i64(through)?],
                    )?;
                }
                _ => {}
            }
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
