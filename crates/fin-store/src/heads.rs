//! Branch heads, cached in memory, and how a head catches up with the database.

use std::collections::HashMap;

use fin_core::Project;

use crate::partial::{self, Mark};
use crate::{StoreError, branch, branch_not_found, db};

/// A branch head, cached in memory.
#[derive(Debug, Clone)]
pub(crate) struct Head {
    pub(crate) rev: u64,
    /// `txHash` of the row at `rev` (`None` at a branch's start). An import can replace rows
    /// with as many others (a diverged tail), so the rev alone does not identify a head.
    pub(crate) tip: Option<String>,
    pub(crate) project: Project,
    /// Where the branch's state stopped being all of its history (arch D39, [`partial`]): a
    /// newer record or snapshot this code read only in part. Read-only from there.
    pub(crate) partial: Option<Mark>,
    /// The connection's `PRAGMA data_version` when `partial` was last derived from the
    /// database (`None`: never). Another connection's write (a snapshot row at the same rev, a
    /// row this head did not replay) changes it, and the mark is derived again.
    pub(crate) seen: Option<i64>,
}

/// The connection's `PRAGMA data_version`: changed by every commit of another connection.
pub(crate) fn data_version(conn: &rusqlite::Connection) -> Result<i64, StoreError> {
    Ok(conn.query_row("PRAGMA data_version", [], |r| r.get(0))?)
}

/// Brings the cached head of `branch` up to the newest rev in the database: replays the txs
/// committed since the cached rev, or loads the latest snapshot plus its tail when there is no
/// usable cache. The cache is usable only while the row at its rev still has the hash it was
/// built from: an import (here or through another `Store` on the same database) may have
/// replaced rows. A branch at its fork has no row there: its tip is the fork hash
/// ([`branch::lineage::hash_at`]). A branch none of whose snapshots this code reads starts
/// from its parent's state at its fork ([`fork_state`]). Drops the cache entry when the
/// branch does not exist. The partial mark comes from the lineage ([`partial::mark`]) on a
/// fresh load and whenever another connection wrote since, and from each row replayed after
/// it. A cached head that is partial, or that another connection's write made partial, is
/// loaded again then: its state depends on the snapshot it started from, which that write may
/// have replaced (a fork snapshot marked `partialSince` replaced by one this code passes
/// over), so only a full state is kept across another connection's write.
pub(crate) fn refresh(
    conn: &rusqlite::Connection,
    heads: &mut HashMap<String, Head>,
    branch: &str,
) -> Result<(), StoreError> {
    let Some(latest) = db::latest_rev(conn, branch)? else {
        heads.remove(branch);
        return Ok(());
    };
    if let Some(head) = heads.get_mut(branch)
        && head.rev <= latest
        && branch::lineage::hash_at(conn, branch, head.rev)? == head.tip
    {
        for row in db::record_rows(conn, branch, head.rev)? {
            let (applied, _, met) = db::replay_row_partial(&head.project, branch, &row)?;
            head.project = applied.project;
            head.partial = head.partial.or(met.map(Mark::from));
            head.rev = row.0;
            head.tip = Some(db::hash_bytes(&row.2));
        }
        let seen = data_version(conn)?;
        if head.seen == Some(seen) {
            return Ok(());
        }
        let mark = partial::mark(conn, branch)?;
        if mark.is_none() && head.partial.is_none() {
            head.seen = Some(seen);
            return Ok(());
        }
        // A partial state is the one its basis gave (a snapshot read in part, a fork snapshot
        // marked `partialSince`): another connection may have replaced that basis, or made
        // the head partial through one. Built again from the database, as a cold load does.
        return load(conn, heads, branch, seen, mark);
    }
    let seen = data_version(conn)?;
    let mark = partial::mark(conn, branch)?;
    load(conn, heads, branch, seen, mark)
}

/// [`refresh`]'s cold load of `branch`: its latest readable snapshot (its fork state when it
/// has none) and the rows after it, with the partial mark `partial` derived at `seen`.
fn load(
    conn: &rusqlite::Connection,
    heads: &mut HashMap<String, Head>,
    branch: &str,
    seen: i64,
    partial: Option<Mark>,
) -> Result<(), StoreError> {
    let (mut rev, mut project) = match db::latest_snapshot(conn, branch)? {
        Some(snap) => snap,
        None => fork_state(conn, branch)?,
    };
    let mut tip = branch::lineage::hash_at(conn, branch, rev)?;
    for row in db::record_rows(conn, branch, rev)? {
        project = db::replay_row(&project, branch, &row)?.project;
        rev = row.0;
        tip = Some(db::hash_bytes(&row.2));
    }
    let seen = Some(seen);
    heads.insert(
        branch.to_string(),
        Head {
            rev,
            tip,
            project,
            partial,
            seen,
        },
    );
    Ok(())
}

/// The state of `branch` at its fork, from its parent's history: for a branch none of whose
/// snapshots this code reads (a newer fork snapshot that does not decode, one older code
/// built in part, arch D39). `BRANCH_NOT_FOUND` for a root.
fn fork_state(conn: &rusqlite::Connection, branch: &str) -> Result<(u64, Project), StoreError> {
    let segs = branch::lineage::lineage(conn, branch)?;
    if segs.len() < 2 {
        return Err(branch_not_found(branch).into());
    }
    let at = segs[0].after;
    Ok((at, branch::lineage::state_at(conn, branch, at)?))
}
