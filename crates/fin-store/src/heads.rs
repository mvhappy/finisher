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
}

/// Brings the cached head of `branch` up to the newest rev in the database: replays the txs
/// committed since the cached rev, or loads the latest snapshot plus its tail when there is no
/// usable cache. The cache is usable only while the row at its rev still has the hash it was
/// built from: an import (here or through another `Store` on the same database) may have
/// replaced rows. A branch at its fork has no row there: its tip is the fork hash
/// ([`branch::lineage::hash_at`]). Drops the cache entry when the branch does not exist. The
/// partial mark comes from the lineage on a fresh load ([`partial::mark`]) and from each row
/// replayed after it.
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
        return Ok(());
    }
    let (mut rev, mut project) =
        db::latest_snapshot(conn, branch)?.ok_or_else(|| branch_not_found(branch))?;
    let mut tip = branch::lineage::hash_at(conn, branch, rev)?;
    for row in db::record_rows(conn, branch, rev)? {
        project = db::replay_row(&project, branch, &row)?.project;
        rev = row.0;
        tip = Some(db::hash_bytes(&row.2));
    }
    let partial = partial::mark(conn, branch)?;
    heads.insert(
        branch.to_string(),
        Head {
            rev,
            tip,
            project,
            partial,
        },
    );
    Ok(())
}
