//! Branch directories told by their own first record (U2 stage 2, spec 4 §4.9.2; plan Task 4).
//!
//! A format-4 branch's `branch` record is the first record of its own log (seq `forkSeq + 1`,
//! on `forkHash`), and every segment of the branch names it (`branchRecord`). A follower
//! therefore learns a branch from its directory: the records a directory's first segments (no
//! `prevSegmentHash`) start with are its *candidates*.
//! - A candidate is *eligible* when its parent is in the index and the parent's applied chain
//!   holds `forkHash` at `forkSeq`. A directory with no eligible candidate waits
//!   (`unknownBranches`, [`super::aside::leftovers`]).
//! - Among the eligible ones, Decision 33 holds the id: the higher `epoch`, then the lower
//!   `txHash`, in any arrival order.
//! - The worklist ([`super::pass`]) *stages* the winner as [`crate::Store::create_branch`]
//!   does: its index row (no `createdSeq` until its record is folded) and the parent's state
//!   at the fork as its snapshot, so its chain resolves at that fork point and its first
//!   record, applied, makes the branch ([`super::branches::fold`]). A row staged in a pass
//!   whose record is not applied by the pass's end goes again ([`unstage`]).
//! - A winner that beats the branch applied under its id takes the id, as an old-layout
//!   record did: that branch is rewound whole as `ID_COLLISION`, its descendants are
//!   orphaned ([`super::orphaned`]). Losers' segments are set aside by [`super::aside::leftovers`].
//!
//! Older folders' branches (a `branch` record without `parent`, on the parent's log) have no
//! candidates: their parent's record makes them, as before.

use std::collections::{BTreeMap, HashMap};

use fin_core::Link;
use fin_core::branch::{BranchIndex, BranchInfo};
use rusqlite::params;

use super::ctx::Ctx;
use super::orphaned::{self, Cause};
use crate::StoreError;
use crate::branch::{index, lineage};
use crate::chain::SegRef;
use crate::db::{self, hash_bytes};

/// A format-4 `branch` record a directory's first segment starts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    /// Its `txHash`.
    pub(crate) record: String,
    pub(crate) name: String,
    pub(crate) parent: String,
    pub(crate) fork_seq: u64,
    pub(crate) fork_hash: Option<String>,
    pub(crate) epoch: u64,
}

impl Candidate {
    /// Decision 33's order: the higher epoch, then the lower `txHash`.
    fn beats(&self, other: &Candidate) -> bool {
        (self.epoch, std::cmp::Reverse(&self.record))
            > (other.epoch, std::cmp::Reverse(&other.record))
    }
}

/// The candidates of directory `dir` (module docs), by `txHash`.
pub(crate) fn candidates(dir: &str, segs: &[SegRef]) -> BTreeMap<String, Candidate> {
    let mut out = BTreeMap::new();
    for s in segs {
        let h = s.header();
        let (None, Some(named)) = (&h.prev_segment_hash, &h.branch_record) else {
            continue;
        };
        if out.contains_key(named) {
            continue;
        }
        let Some(bytes) = s.records().next() else {
            continue;
        };
        if hash_bytes(bytes) != *named {
            continue;
        }
        let Ok(rec) = db::parse_record(Some(h.first_seq), bytes) else {
            continue;
        };
        let Ok(Link::Branch {
            branch_id,
            name,
            fork_seq,
            fork_hash,
            epoch,
            parent: Some(parent),
            ..
        }) = rec.link()
        else {
            continue;
        };
        if branch_id != dir || h.first_seq != fork_seq + 1 || rec.parent_hash != fork_hash {
            continue;
        }
        out.insert(
            named.clone(),
            Candidate {
                record: named.clone(),
                name,
                parent,
                fork_seq,
                fork_hash,
                epoch,
            },
        );
    }
    out
}

/// Every directory's candidates (`main` has none).
pub(super) fn all(
    dirs: &HashMap<String, Vec<SegRef>>,
) -> HashMap<String, BTreeMap<String, Candidate>> {
    dirs.iter()
        .filter(|(d, _)| d.as_str() != crate::MAIN)
        .map(|(d, segs)| (d.clone(), candidates(d, segs)))
        .filter(|(_, c)| !c.is_empty())
        .collect()
}

/// Whether `c` can start now (module docs).
pub(super) fn eligible(
    conn: &rusqlite::Connection,
    ix: &BranchIndex,
    c: &Candidate,
) -> Result<bool, StoreError> {
    let Some(parent) = ix.get(&c.parent) else {
        return Ok(false);
    };
    if staged(parent) {
        return Ok(false);
    }
    if c.fork_seq == 0 {
        return Ok(true);
    }
    Ok(index::hash_on(conn, ix, &c.parent, c.fork_seq)? == c.fork_hash)
}

/// A row staged for a branch whose first record is not folded yet.
pub(super) fn staged(info: &BranchInfo) -> bool {
    info.parent.is_some() && info.created_seq.is_none()
}

/// The eligible candidate that holds the id (module docs), if any.
pub(super) fn winner<'c>(
    conn: &rusqlite::Connection,
    ix: &BranchIndex,
    cands: &'c BTreeMap<String, Candidate>,
) -> Result<Option<&'c Candidate>, StoreError> {
    let mut best: Option<&Candidate> = None;
    for c in cands.values() {
        if eligible(conn, ix, c)? && best.is_none_or(|b| c.beats(b)) {
            best = Some(c);
        }
    }
    Ok(best)
}

/// What the worklist does with a directory now.
pub(super) enum Plan {
    /// Nothing: no eligible candidate, or the index holds the winner (or a record it beats).
    Keep,
    /// Stage the winner: the id is free.
    Stage(Candidate),
    /// Take the id from the branch that holds it, then stage the winner.
    Replace(Candidate),
}

/// The [`Plan`] for directory `dir` with candidates `cands`.
pub(super) fn plan(
    conn: &rusqlite::Connection,
    dir: &str,
    cands: &BTreeMap<String, Candidate>,
) -> Result<Plan, StoreError> {
    let ix = index::load(conn)?;
    let Some(best) = winner(conn, &ix, cands)? else {
        return Ok(Plan::Keep);
    };
    Ok(match ix.get(dir) {
        None => Plan::Stage(best.clone()),
        Some(h) if h.record.as_deref() == Some(best.record.as_str()) => Plan::Keep,
        Some(h) if staged(h) => Plan::Stage(best.clone()),
        Some(h) if h.parent.is_some() && h.loses_to(best.epoch, &best.record) => {
            Plan::Replace(best.clone())
        }
        Some(_) => Plan::Keep,
    })
}

/// Carries out `plan` for directory `dir`; whether it staged the branch.
pub(super) fn run(ctx: &mut Ctx, dir: &str, plan: Plan) -> Result<bool, StoreError> {
    let c = match plan {
        Plan::Keep => return Ok(false),
        Plan::Stage(c) => c,
        Plan::Replace(c) => {
            // The branch that held the id goes, with its descendants (Decision 33).
            let lost = orphaned::subtree(ctx.txn, dir)?;
            let dirs = std::mem::take(&mut ctx.dirs);
            let cause = Cause::voided(dir, c.epoch);
            let rewound = orphaned::orphan(ctx, &dirs, &lost, &cause);
            ctx.dirs = dirs;
            ctx.rewound.extend(rewound?);
            c
        }
    };
    let txn = ctx.txn;
    index::save(
        txn,
        &index::staged(
            dir,
            &c.name,
            &c.parent,
            c.fork_seq,
            c.fork_hash.clone(),
            Some(c.record.clone()),
            c.epoch,
        ),
    )?;
    let state = lineage::state_at(txn, &c.parent, c.fork_seq)?;
    // An orphan coming back is the same branch: its rewinds stay its own.
    let returning = orphaned::returning(txn, dir, &c.record)?;
    super::branches::start(ctx, dir, &c.parent, c.fork_seq, &state, !returning)?;
    if !ctx.staged.iter().any(|s| s == dir) {
        ctx.staged.push(dir.to_string());
    }
    Ok(true)
}

/// Takes out what this pass staged and did not make (module docs): the index row and the
/// fork snapshot of each staged branch that has no record. Returns those branches.
pub(super) fn unstage(ctx: &mut Ctx) -> Result<Vec<String>, StoreError> {
    let mut gone = vec![];
    for id in std::mem::take(&mut ctx.staged) {
        let txn = ctx.txn;
        if index::get(txn, &id)?.is_some_and(|i| !staged(&i)) {
            continue;
        }
        let rows: i64 = txn.query_row(
            "SELECT COUNT(*) FROM txs WHERE branch = ?1",
            params![id],
            |r| r.get(0),
        )?;
        if rows > 0 {
            continue;
        }
        txn.execute("DELETE FROM snapshots WHERE branch = ?1", params![id])?;
        txn.execute(
            "DELETE FROM branches WHERE id = ?1 AND created_seq IS NULL",
            params![id],
        )?;
        gone.push(id);
    }
    Ok(gone)
}
