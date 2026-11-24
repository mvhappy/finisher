//! Branch heads, cached in memory, and how a head catches up with the database.

use std::collections::HashMap;

use fin_core::Project;

use crate::basis::Basis;
use crate::partial::{Mark, earliest};
use crate::{StoreError, branch, branch_not_found, db};

/// A branch head, cached in memory.
#[derive(Debug, Clone)]
pub(crate) struct Head {
    pub(crate) rev: u64,
    /// `txHash` of the row at `rev` (`None` at a branch's start). An import can replace rows
    /// with as many others (a diverged tail), so the rev alone does not identify a head.
    pub(crate) tip: Option<String>,
    pub(crate) project: Project,
    /// Where the branch's state stopped being all of its history (arch D39, [`crate::partial`]):
    /// a newer record or snapshot this code read only in part. Read-only from there.
    pub(crate) partial: Option<Mark>,
    /// The part of `partial` the rows alone decide ([`branch::lineage::read_mark`]): kept when
    /// the state is built again on another basis.
    pub(crate) read: Option<Mark>,
    /// The snapshot rows the state rests on ([`crate::basis`]).
    pub(crate) basis: Basis,
    /// The connection's `PRAGMA data_version` when the basis was last known to hold (`None`:
    /// never). Only another connection's commit changes it.
    pub(crate) seen: Option<i64>,
}

impl Head {
    /// A branch's head made with its database (rev 0, nothing partial): its basis is read at
    /// the first refresh after another connection's write.
    pub(crate) fn made(project: Project) -> Head {
        Head {
            rev: 0,
            tip: None,
            project,
            partial: None,
            read: None,
            basis: Basis::unknown(),
            seen: None,
        }
    }
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many heads this thread built as a cold read does ([`build`]): tests that bound a
/// refresh's work (an own append or an import keeps its head warm).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn cold_heads_for_test() -> u64 {
    BUILDS.with(std::cell::Cell::get)
}

/// The connection's `PRAGMA data_version`: changed by every commit of another connection.
pub(crate) fn data_version(conn: &rusqlite::Connection) -> Result<i64, StoreError> {
    Ok(conn.query_row("PRAGMA data_version", [], |r| r.get(0))?)
}

/// Brings the cached head of `branch` up to the newest rev in the database. The cache is
/// usable while the row at its rev still has the hash it was built from (an import, here or
/// through another `Store`, may have replaced rows; a branch at its fork has the fork hash
/// there, [`branch::lineage::hash_at`]) and its snapshot basis holds ([`Basis::holds`],
/// checked only when another connection wrote since): then the rows committed since are
/// replayed onto it, each adding what it left out to the partial mark. Otherwise the head is
/// built as a cold read builds it ([`build`]). Drops the cache entry when the branch does not
/// exist.
pub(crate) fn refresh(
    conn: &rusqlite::Connection,
    heads: &mut HashMap<String, Head>,
    branch: &str,
) -> Result<(), StoreError> {
    let Some(latest) = db::latest_rev(conn, branch)? else {
        heads.remove(branch);
        return Ok(());
    };
    let seen = data_version(conn)?;
    let mut carried = None;
    if let Some(head) = heads.get_mut(branch)
        && head.rev <= latest
        && branch::lineage::hash_at(conn, branch, head.rev)? == head.tip
    {
        // Before any row is replayed onto it: the state is the one its basis gave.
        if head.seen == Some(seen) || head.basis.holds(conn, branch, latest)? {
            for row in db::record_rows(conn, branch, head.rev)? {
                let r = db::replay_row_parts(&head.project, branch, &row)?;
                head.read = earliest(head.read, r.read.clone().map(Mark::from));
                head.partial = earliest(head.partial, r.left().map(Mark::from));
                head.project = r.applied.project;
                head.rev = row.0;
                head.tip = Some(db::hash_bytes(&row.2));
            }
            head.seen = Some(seen);
            return Ok(());
        }
        // Built again on its new basis; what the rows it covered decide is kept.
        carried = Some((head.rev, head.read));
    }
    let head = build(conn, branch, carried)?;
    heads.insert(
        branch.to_string(),
        Head {
            seen: Some(seen),
            ..head
        },
    );
    Ok(())
}

/// The head of `branch` as a cold read builds it: the newest snapshot this code reads at
/// its head (its fork state from the parent when it has none, `branch::lineage::build`) and
/// the rows after it. Its partial mark is that build's (the snapshot it took, and what each
/// row replayed on it left out) and the earliest newer record whose read left something out
/// ([`branch::lineage::read_mark`]; `carried`: that mark through a rev already known, so
/// only the rows after it are read). `seen` is `None`.
pub(crate) fn build(
    conn: &rusqlite::Connection,
    branch: &str,
    carried: Option<(u64, Option<Mark>)>,
) -> Result<Head, StoreError> {
    #[cfg(any(test, feature = "test-hooks"))]
    BUILDS.with(|c| c.set(c.get() + 1));
    let segs = branch::lineage::lineage(conn, branch)?;
    let Some(latest) = db::latest_rev(conn, branch)? else {
        return Err(branch_not_found(branch).into());
    };
    let built = match branch::lineage::build(conn, &segs, latest, false) {
        // A root none of whose snapshots this code reads.
        Err(StoreError::Core(e))
            if segs.len() < 2 && e.details["reason"] == branch::lineage::NO_SNAPSHOT =>
        {
            return Err(branch_not_found(branch).into());
        }
        other => other?,
    };
    let (from, known) = carried.unwrap_or((0, None));
    let read = earliest(
        known,
        branch::lineage::read_mark(conn, &segs, from, latest)?,
    );
    Ok(Head {
        rev: latest,
        tip: branch::lineage::hash_at(conn, branch, latest)?,
        project: built.project,
        partial: earliest(read, built.mark),
        read,
        basis: built.basis,
        seen: None,
    })
}
