//! The orphan rule (U2 stage 2, spec 4 §4.9.2), inside the pass's DB transaction. It replaces
//! plan 4B's cascade (§3.6.2 step 6a (d) and 6).
//!
//! # When
//!
//! A child is **orphaned** when its parent's line at its fork point (the parent's record at
//! `forkSeq`, which the child's first record names as `forkHash`) is set aside: a rewind
//! ([`super::rewind`]), a diverged tail ([`super::apply`] step 2), a stale epoch, an id
//! collision or a malformed ancestor. The rows a rewind or a diverged tail takes out of a
//! branch include its children's fork points ([`lost_children`]); a child whose fork point
//! survives is untouched. In an older folder (`OLD_LAYOUT`), a child also goes with its
//! `branch` record on the parent's log (above the fork).
//!
//! # What ([`orphan`])
//!
//! The child, and recursively every descendant, parents first, is taken out whole:
//! - every exported row goes to quarantine as `ORPHANED` (origin `local` when this server
//!   wrote it, [`super::rewind::take_rows`]; detail `fork <hash12> at seq N set aside`), every
//!   unexported row as `DIVERGED_TAIL`. The root of a subtree whose own `branch` record lost
//!   its id (Decision 33, [`subtree`]) goes as `ID_COLLISION` instead; its descendants are
//!   orphans;
//! - its snapshots (the fork snapshot included) and `segments` rows are deleted, and so are
//!   its `meta` `idsScannedThrough` and `diffsPending`; the id counters stay where they are;
//! - its generation moves once, recorded from rev `forkSeq + 1` (the child's first record:
//!   everything of its own from there is gone; an id-collision root from rev 0, since the
//!   record that holds the id now may fork elsewhere), and a `Rewound` event ends its
//!   subscribers (`HISTORY_REWOUND`); a write on it is `BRANCH_NOT_FOUND` with
//!   `details.reason: orphaned` ([`refusal`]);
//! - then (also when nothing was taken) [`crate::derived::recompute`] drops the
//!   `record_links` rows whose record is gone and rebuilds the branch index, so the child's
//!   index row goes. A branch the recomputed index holds without any state gets its fork state
//!   back and joins the pass's worklist ([`super::branches::restore_stateless`]).
//!
//! # Convergence
//!
//! The verdict depends only on the parent's resolution and the set of segments: a follower
//! that never applied the child sets its folder directory aside as `ORPHANED` with the same
//! detail ([`super::aside::leftovers`]), and an `ORPHANED` row's `current` follows the
//! verdicts like `SUPERSEDED`: when the parent's line comes back, the child is followed again
//! (and its generation moves once more, [`returned`]). A child whose fork point lies beyond an
//! unsettled `CHAIN_FORK` on its parent is pending, not orphaned.

use std::collections::{HashMap, VecDeque};

use fin_core::CoreError;
use rusqlite::{Connection, OptionalExtension, params};

use super::ctx::Ctx;
use super::quarantine::{ID_COLLISION, ORPHANED};
use super::rewind::take_rows;
use crate::chain::SegRef;
use crate::db::to_i64;
use crate::history::{self, RewindInfo};
use crate::names::hash12;
use crate::{Rewind, StoreError};

/// The rewind kind a child that came back records.
pub(crate) const RETURNED: &str = "returned";

/// A descendant taken out with its parent's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Child {
    pub(super) id: String,
    /// The `txHash` of the `branch` record that made it.
    record: String,
    fork_seq: u64,
    /// The parent's record it forks at (`None` at seq 0).
    fork_hash: Option<String>,
}

/// `fork <hash12> at seq N set aside`: the detail of an orphaned record whose fork point is
/// `fork_hash` at `fork_seq` (its `branch` record `record` when it has none).
pub(super) fn detail(fork_hash: Option<&str>, record: &str, fork_seq: u64) -> String {
    let h = fork_hash.unwrap_or(record);
    format!(
        "fork {} at seq {fork_seq} set aside",
        hash12(h).unwrap_or(h)
    )
}

/// Why the children go: the rewind of an applied line, a diverged tail, or a `branch` record
/// voided by Decision 33 ([`Cause::voided`]).
pub(super) struct Cause {
    /// The recorded rewind kind (`history::RewindInfo::kind`).
    kind: &'static str,
    /// The winner's epoch (0 for a diverged tail).
    winner_epoch: u64,
    /// The subtree root whose own `branch` record lost its id (`ID_COLLISION`).
    voided: Option<String>,
}

impl Cause {
    pub(super) fn applied_line(winner_epoch: u64) -> Cause {
        Cause {
            kind: "appliedLine",
            winner_epoch,
            voided: None,
        }
    }

    pub(super) fn diverged_tail() -> Cause {
        Cause {
            kind: "divergedTail",
            winner_epoch: 0,
            voided: None,
        }
    }

    /// Branch `root`'s `branch` record stays, but lost its id (Decision 33): `root`'s
    /// exported rows go as `ID_COLLISION`, its descendants are orphans.
    pub(super) fn voided(root: &str, winner_epoch: u64) -> Cause {
        Cause {
            kind: "idCollision",
            winner_epoch,
            voided: Some(root.to_string()),
        }
    }
}

/// Each branch with its `branch` record's `txHash` (its id when it has none) and fork point.
const CHILD: &str =
    "SELECT b.id, COALESCE(b.record, b.id), b.fork_seq, b.fork_hash FROM branches b";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Child> {
    Ok(Child {
        id: r.get(0)?,
        record: r.get(1)?,
        fork_seq: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
        fork_hash: r.get(3)?,
    })
}

/// The children of `branch` whose fork point goes when its rows from `from_seq` go, and
/// recursively all of theirs, parents first (from the index, which follows the log). Read
/// before the rows are taken out. In an older folder a child also goes with its `branch`
/// record on the parent's log (above the fork).
pub(super) fn lost_children(
    conn: &Connection,
    branch: &str,
    from_seq: u64,
) -> Result<Vec<Child>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "{CHILD} WHERE b.parent = ?1 AND (b.fork_seq >= ?2 OR EXISTS (
             SELECT 1 FROM txs t WHERE t.branch = b.parent AND t.tx_hash = b.record
             AND t.seq >= ?2))
         ORDER BY b.fork_seq, b.created_seq, b.id"
    ))?;
    let first: Vec<Child> = stmt
        .query_map(params![branch, to_i64(from_seq)?], row)?
        .collect::<Result<_, _>>()?;
    descend(conn, first)
}

/// Branch `id` and all its descendants, parents first: the subtree a voided `branch` record
/// takes with it (pass it to [`orphan`] with [`Cause::voided`]). Empty when the index does
/// not know `id`.
pub(super) fn subtree(conn: &Connection, id: &str) -> Result<Vec<Child>, StoreError> {
    let root: Option<Child> = conn
        .query_row(&format!("{CHILD} WHERE b.id = ?1"), params![id], row)
        .optional()?;
    descend(conn, root.into_iter().collect())
}

/// `roots` and, recursively, every child of theirs, parents first.
fn descend(conn: &Connection, roots: Vec<Child>) -> Result<Vec<Child>, StoreError> {
    let mut kids = conn.prepare(&format!(
        "{CHILD} WHERE b.parent = ?1 ORDER BY b.created_seq"
    ))?;
    let mut out = vec![];
    let mut work: VecDeque<Child> = roots.into();
    while let Some(c) = work.pop_front() {
        for r in kids.query_map(params![c.id], row)? {
            work.push_back(r?);
        }
        out.push(c);
    }
    Ok(out)
}

/// Takes every branch in `lost` out whole (module docs), parents first as [`lost_children`]
/// and [`subtree`] list them, then recomputes the derived tables (always, also for an empty
/// `lost`: the caller took rows out); returns one [`Rewind`] per branch. `dirs` are the
/// folder segments by branch.
pub(super) fn orphan(
    ctx: &mut Ctx,
    dirs: &HashMap<String, Vec<SegRef>>,
    lost: &[Child],
    cause: &Cause,
) -> Result<Vec<Rewind>, StoreError> {
    let mut out = vec![];
    for child in lost {
        let segs = dirs.get(&child.id).map_or(&[][..], Vec::as_slice);
        let voided = cause.voided.as_deref() == Some(child.id.as_str());
        let (reason, from_rev) = if voided {
            (ID_COLLISION, 0)
        } else {
            (ORPHANED, child.fork_seq + 1)
        };
        let short = hash12(&child.record).unwrap_or(&child.record).to_string();
        let fork = detail(child.fork_hash.as_deref(), &child.record, child.fork_seq);
        let why = |seq: u64, epoch: u64| {
            if voided {
                format!("seq {seq} (epoch {epoch}): its branch record {short} was set aside")
            } else {
                fork.clone()
            }
        };
        let taken = take_rows(ctx, &child.id, 0, segs, Some(reason), &why)?;
        let txn = ctx.txn;
        txn.execute(
            "DELETE FROM meta WHERE key IN (?1, ?2)",
            params![
                crate::counters::scanned_key(&child.id),
                crate::diffs::pending_key(&child.id)
            ],
        )?;
        let (count, own) = (taken.count, taken.own);
        let mut info = taken.info(from_rev, cause.kind, cause.winner_epoch, ctx.now);
        info.orphaned = !voided;
        let generation = history::record(txn, &child.id, info)?;
        out.push(Rewind {
            branch: child.id.clone(),
            from_rev,
            quarantined: count,
            own: own > 0,
            generation,
        });
    }
    crate::derived::recompute(ctx.txn)?;
    super::branches::restore_stateless(ctx)?;
    Ok(out)
}

/// Whether branch `id`'s first record `record` comes back from orphaning: this database
/// orphaned it (its last recorded rewind is an orphaning) and the record is an `ORPHANED`
/// row. A follower that only ever saw the orphan in the folder never followed it, so it has
/// nothing to move.
pub(super) fn returning(conn: &Connection, id: &str, record: &str) -> Result<bool, StoreError> {
    let last = history::rewinds(conn, id)?.pop();
    if last.is_none_or(|r| !r.orphaned || r.retired) {
        return Ok(false);
    }
    let reason: Option<String> = conn
        .query_row(
            "SELECT reason FROM quarantine WHERE tx_hash = ?1",
            params![record],
            |r| r.get(0),
        )
        .optional()?;
    Ok(reason.as_deref() == Some(ORPHANED))
}

/// A child came back (its parent's line returned): its generation moves once more, from
/// `forkSeq + 1`, so a reader that saw the orphaned state re-reads (spec 4 §4.9.2
/// "Generations").
pub(super) fn returned(ctx: &mut Ctx, id: &str, fork_seq: u64) -> Result<Rewind, StoreError> {
    let from_rev = fork_seq + 1;
    let info = RewindInfo {
        generation: 0,
        from_rev,
        kind: RETURNED.into(),
        count: 0,
        own: 0,
        writers: vec![],
        epochs: vec![],
        winner_epoch: 0,
        segments: 0,
        span_ms: 0,
        at: ctx.now,
        acknowledged: false,
        retired: false,
        orphaned: false,
    };
    let generation = history::record(ctx.txn, id, info)?;
    Ok(Rewind {
        branch: id.to_string(),
        from_rev,
        quarantined: 0,
        own: false,
        generation,
    })
}

/// `BRANCH_NOT_FOUND` for a write on `id` when `id` is an orphan now (a current `ORPHANED`
/// row of it): `details.reason: orphaned`, and the fix names `fin project recover`.
pub(crate) fn refusal(conn: &Connection, id: &str) -> Result<Option<StoreError>, StoreError> {
    let orphaned = conn
        .prepare_cached(
            "SELECT 1 FROM quarantine WHERE branch = ?1 AND reason = 'ORPHANED' AND current = 1",
        )?
        .exists(params![id])?;
    if !orphaned {
        return Ok(None);
    }
    Ok(Some(
        CoreError::new(
            "BRANCH_NOT_FOUND",
            format!("branch {id:?} is orphaned: the line it forked from was set aside"),
        )
        .with_details(serde_json::json!({ "branch": id, "reason": "orphaned" }))
        .with_fix(
            "fin project recover lists its records and brings them back as a recovered-* branch",
        )
        .into(),
    ))
}
