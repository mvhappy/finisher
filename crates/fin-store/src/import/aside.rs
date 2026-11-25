//! Folder segments of a branch directory that its live branch does not take (plan 4B
//! Decisions 8 and 33).
//!
//! Every segment of a 4B branch names the `branch` record that made its branch
//! (`branchRecord`, the record's `txHash`). The worklist resolves a known branch from the
//! segments that name the index's record ([`crate::import`]'s pass); [`leftovers`] classifies
//! every other segment, after the worklist, by the record it names:
//! - the record is in `txs` but inert: it lost an id collision (`ID_COLLISION`) or the index
//!   refused it (`MALFORMED`); a record of another branch id is `MALFORMED` too;
//! - the record is a current quarantine row (`STALE_EPOCH`, `SUPERSEDED`, `DIVERGED_TAIL`,
//!   `MALFORMED`, `ID_COLLISION`, `ORPHANED`): every record of the segment goes to quarantine
//!   with that row's reason (origin `folder`, detail `branch record <hash12> set aside`), and
//!   so, recursively, do the grandchildren those records make;
//! - a format-4 branch whose fork point is set aside (a current quarantine row with one of
//!   those reasons), or whose parent's applied chain holds another record at `forkSeq`, is an
//!   orphan (U2 stage 2, spec 4 §4.9.2, `super::orphaned`): every record of its segments goes
//!   as `ORPHANED` (origin `local` when a segment of ours holds it, else `folder`; detail
//!   `fork <hash12> at seq N set aside`), as on a follower that applied it, and its
//!   descendants follow;
//! - a format-4 branch whose fork point lies beyond an unsettled `CHAIN_FORK` on its parent
//!   (in a segment some branch's verdict holds as pending) is pending, not orphaned: its
//!   segments are listed in `ImportReport::pending`;
//! - otherwise the record is unknown here: the directory waits
//!   (`ImportReport::unknown_branches`, never read-only).
//!
//! Each pass looks up each named record once by its hash (primary keys); nothing is scanned.
//! Whether a quarantine row is current comes from this pass's verdicts (`current`, plus what
//! this classification takes), and for the reason that stays current on its own
//! (`DIVERGED_TAIL`) from the row.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{OptionalExtension, params};

use super::ctx::Ctx;
use super::first::Candidate;
use super::quarantine::{self, Quarantined};
use crate::StoreError;
use crate::chain::SegRef;
use crate::db::hash_bytes;
use crate::names::hash12;

/// The reasons that take a branch's segments along.
const REASONS: [&str; 7] = [
    quarantine::STALE_EPOCH,
    quarantine::SUPERSEDED,
    quarantine::DIVERGED_TAIL,
    quarantine::MALFORMED,
    quarantine::ID_COLLISION,
    quarantine::ORPHANED,
    quarantine::TRANSFERRED,
];

/// What became of the `branch` record a segment names.
enum Named {
    /// Not here yet: wait.
    Unknown,
    /// Its fork point is beyond an unsettled fork on its parent: pending.
    Pending,
    /// Set aside, for this reason.
    Aside(String),
    /// An orphan: its fork point was set aside (this detail).
    Orphaned(String),
}

/// The reason a quarantine row `hash` takes a branch's segments along, if it does.
fn aside_reason(
    ctx: &Ctx,
    hash: &str,
    current: &dyn Fn(&str) -> bool,
) -> Result<Option<String>, StoreError> {
    let row: Option<String> = ctx
        .txn
        .prepare_cached("SELECT reason FROM quarantine WHERE tx_hash = ?1")?
        .query_row(params![hash], |r| r.get(0))
        .optional()?;
    Ok(row.filter(|reason| {
        REASONS.contains(&reason.as_str()) && (reason == quarantine::DIVERGED_TAIL || current(hash))
    }))
}

/// The state of a format-4 branch's first record `c` (`super::first`) that no live branch
/// holds: set aside with its fork point (the parent's record at `forkSeq`, as an old-layout
/// child went with its `branch` record on the parent's log), with its own row, or by a
/// holder of its id that beats it (Decision 33); else unknown (it waits).
fn named_first(
    ctx: &mut Ctx,
    dir: &str,
    c: &Candidate,
    current: &dyn Fn(&str) -> bool,
    pending: &BTreeSet<String>,
) -> Result<Named, StoreError> {
    let orphan = || super::orphaned::detail(c.fork_hash.as_deref(), &c.record, c.fork_seq);
    if let Some(fork) = &c.fork_hash {
        if pending.contains(fork) {
            return Ok(Named::Pending);
        }
        if aside_reason(ctx, fork, current)?.is_some() {
            return Ok(Named::Orphaned(orphan()));
        }
    }
    if let Some(reason) = aside_reason(ctx, &c.record, current)? {
        return Ok(Named::Aside(reason));
    }
    let ix = crate::branch::index::load(ctx.txn)?;
    if let Some(parent) = ix.get(&c.parent)
        && !super::first::staged(parent)
        && c.fork_seq > 0
        && let Some(at) = crate::branch::index::hash_on(ctx.txn, &ix, &c.parent, c.fork_seq)?
        && Some(&at) != c.fork_hash.as_ref()
    {
        // The parent's applied chain holds another record at the fork point.
        return Ok(Named::Orphaned(orphan()));
    }
    if let Some(h) = ix.get(dir)
        && !super::first::staged(h)
        && h.record.as_deref() != Some(c.record.as_str())
        && !h.loses_to(c.epoch, &c.record)
        && super::first::eligible(ctx.txn, &ix, c)?
    {
        return Ok(Named::Aside(quarantine::ID_COLLISION.into()));
    }
    Ok(Named::Unknown)
}

/// The state of `record` (a `txHash`) for directory `dir`.
fn named(
    ctx: &mut Ctx,
    dir: &str,
    record: &str,
    first: Option<&Candidate>,
    current: &dyn Fn(&str) -> bool,
    pending: &BTreeSet<String>,
) -> Result<Named, StoreError> {
    if let Some(c) = first
        && !ctx.has_hash(record)?
    {
        return named_first(ctx, dir, c, current, pending);
    }
    if ctx.has_hash(record)? {
        // In the log, but not the record the index holds for `dir`: inert.
        let row: Option<(Option<String>, Option<String>)> = ctx
            .txn
            .query_row(
                "SELECT l.targets, l.ignored FROM txs t JOIN record_links l ON l.tx_id = t.tx_id
                 WHERE t.tx_hash = ?1 AND t.kind = 'branch'",
                params![record],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((targets, ignored)) = row else {
            return Ok(Named::Aside(quarantine::MALFORMED.into()));
        };
        let ids: Vec<String> = targets
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        return Ok(match ignored {
            _ if ids != [dir] => Named::Aside(quarantine::MALFORMED.into()),
            Some(why) if why.starts_with(quarantine::ID_COLLISION) => {
                Named::Aside(quarantine::ID_COLLISION.into())
            }
            Some(_) => Named::Aside(quarantine::MALFORMED.into()),
            // Live but not indexed (the index does not hold `dir` yet): wait.
            None => Named::Unknown,
        });
    }
    Ok(match aside_reason(ctx, record, current)? {
        Some(reason) => Named::Aside(reason),
        None => Named::Unknown,
    })
}

/// Quarantines every record of `segs` the DB does not hold as `reason` with `detail`;
/// returns their `txHash`es. Origin `folder`, or `local` for an orphan's record that a
/// segment written by one of `ours` holds (§3.6.2 step 6a's rule 1; a pack never counts).
fn take(
    ctx: &mut Ctx,
    branch: &str,
    segs: &[SegRef],
    reason: &str,
    detail: &str,
    ours: &BTreeSet<String>,
) -> Result<BTreeSet<String>, StoreError> {
    let mut out = BTreeSet::new();
    for s in segs {
        let h = s.header();
        let origin = if reason == quarantine::ORPHANED && !h.pack && ours.contains(&h.writer_id) {
            "local"
        } else {
            "folder"
        };
        for bytes in s.records() {
            let tx_hash = hash_bytes(bytes);
            if ctx.has_hash(&tx_hash)? || !out.insert(tx_hash.clone()) {
                continue;
            }
            quarantine::upsert(
                ctx.txn,
                &Quarantined {
                    tx_hash: &tx_hash,
                    branch,
                    origin,
                    reason,
                    detail,
                    bytes,
                    now: ctx.now,
                },
            )?;
        }
    }
    Ok(out)
}

/// What [`leftovers`] found.
pub(super) struct Leftovers {
    /// The records set aside.
    pub(super) taken: BTreeSet<String>,
    /// The directories that wait.
    pub(super) unknown: Vec<String>,
    /// The segments (hashes) pending beyond a fork on their parent.
    pub(super) pending: Vec<String>,
}

/// Classifies the segments no live branch takes (module docs). `dirs` are every folder
/// segment by directory; `current` holds this pass's verdicts (every branch's and the foreign
/// files'); `pending_segs` the segments the branches' verdicts hold as pending.
pub(super) fn leftovers(
    ctx: &mut Ctx,
    dirs: &HashMap<String, Vec<SegRef>>,
    current: &BTreeSet<String>,
    pending_segs: &BTreeSet<String>,
) -> Result<Leftovers, StoreError> {
    // The records in pending segments: a fork point among them is beyond a fork.
    let mut pending: BTreeSet<String> = BTreeSet::new();
    for s in dirs.values().flatten() {
        if pending_segs.contains(s.hash()) {
            pending.extend(s.records().map(hash_bytes));
        }
    }
    let mut ours: BTreeSet<String> = crate::history::server_ids(ctx.txn)?.into_iter().collect();
    ours.insert(ctx.server_id().to_string());
    // (directory, named record) → segments.
    let mut groups: BTreeMap<(String, String), Vec<SegRef>> = BTreeMap::new();
    for (dir, segs) in dirs {
        if dir == crate::MAIN {
            continue;
        }
        let live = crate::branch::index::get(ctx.txn, dir)?.and_then(|i| i.record);
        for s in segs {
            let Some(r) = &s.header().branch_record else {
                continue;
            };
            if live.as_ref() != Some(r) {
                groups
                    .entry((dir.clone(), r.clone()))
                    .or_default()
                    .push(s.clone());
            }
        }
    }
    let firsts = super::first::all(dirs);
    let mut taken = BTreeSet::new();
    loop {
        let mut progress = false;
        let keys: Vec<(String, String)> = groups.keys().cloned().collect();
        for key in keys {
            let state = {
                let is_current = |h: &str| current.contains(h) || taken.contains(h);
                let first = firsts.get(&key.0).and_then(|c| c.get(&key.1));
                named(ctx, &key.0, &key.1, first, &is_current, &pending)?
            };
            let (reason, detail) = match state {
                Named::Unknown | Named::Pending => continue,
                Named::Aside(reason) => {
                    let h = hash12(&key.1).unwrap_or(&key.1);
                    (reason, format!("branch record {h} set aside"))
                }
                Named::Orphaned(detail) => (quarantine::ORPHANED.to_string(), detail),
            };
            let segs = groups.remove(&key).unwrap_or_default();
            taken.extend(take(ctx, &key.0, &segs, &reason, &detail, &ours)?);
            progress = true;
        }
        if !progress {
            break;
        }
    }
    let mut unknown = BTreeSet::new();
    let mut out_pending = BTreeSet::new();
    for ((dir, record), segs) in groups {
        let is_current = |h: &str| current.contains(h) || taken.contains(h);
        let first = firsts.get(&dir).and_then(|c| c.get(&record));
        if matches!(
            named(ctx, &dir, &record, first, &is_current, &pending)?,
            Named::Pending
        ) {
            out_pending.extend(segs.iter().map(|s| s.hash().to_string()));
        } else {
            unknown.insert(dir);
        }
    }
    Ok(Leftovers {
        taken,
        unknown: unknown.into_iter().collect(),
        pending: out_pending.into_iter().collect(),
    })
}
