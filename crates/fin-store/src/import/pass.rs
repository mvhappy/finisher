//! The per-branch loop of [`Store::import`](crate::Store::import): skip check, resolve, rewind,
//! apply.
//!
//! **Worklist** (plan 4B Decision 15): the branches the index knows, parents first (depth,
//! then numeric id; [`fin_core::branch::BranchIndex::parents_first`]), then any branch with
//! rows but no index row (a root). A `branch` record applied on the way adds its child at the
//! end, so a child whose segments arrived with its parent's record is followed in the same
//! pass. A format-4 branch's directory joins once its parent is resolved, and is staged right
//! before it is resolved ([`super::first`]). A 4B branch is resolved from the segments that
//! name its `branch` record (`branchRecord`, Decision 33); every other segment is classified
//! after the worklist ([`super::aside::leftovers`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

#[cfg(any(test, feature = "test-hooks"))]
use fin_core::CoreError;
use rusqlite::Transaction;

use super::ctx::Ctx;
use super::first::{self, Candidate};
use super::{Key, Verdict, apply, known, orphaned, rewind};
use crate::branch::index;
use crate::chain::{SegRef, resolve};
use crate::lease::tops::LeaseTops;
use crate::storage_kind::StorageKind;
use crate::{Head, Rewind, ServedTx, StoreError, db, refresh};

/// What [`resolve_branches`] hands back to the pass.
pub(super) struct PassOut {
    pub(super) cache: HashMap<String, (Key, Verdict)>,
    pub(super) new_heads: Vec<(String, Option<Head>)>,
    pub(super) resolves: u64,
    pub(super) applied: Vec<ServedTx>,
    pub(super) rewound: Vec<Rewind>,
    /// Every folder segment by branch directory (the leftovers are classified from it).
    pub(super) dirs: HashMap<String, Vec<SegRef>>,
    /// The branches whose own iterations changed the database (D2's inline pass judges each
    /// branch by its own, `super::filtered`).
    pub(super) changed_in: HashSet<String>,
    /// Database changes made outside every branch's iteration (restored states, unstaged
    /// first records).
    pub(super) changed_outside: bool,
}

/// Resolves and applies every branch the DB knows, inside the pass's transaction; with
/// `only` (D2's inline pass, `super::filtered`), only those branches.
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_branches(
    txn: &Transaction,
    ctx: &mut Ctx,
    prior: &HashMap<String, (Key, Verdict)>,
    #[cfg(any(test, feature = "test-hooks"))] fail_rewind: &mut bool,
    heads: &mut HashMap<String, Head>,
    by_branch: &mut HashMap<String, Vec<SegRef>>,
    held_by_branch: &std::collections::BTreeMap<String, u64>,
    tops: &LeaseTops,
    kind: StorageKind,
    only: Option<&BTreeSet<String>>,
) -> Result<PassOut, StoreError> {
    let mut cache = HashMap::new();
    let mut new_heads: Vec<(String, Option<Head>)> = vec![];
    let mut resolves = 0;
    let mut applied = vec![];
    let mut out_rewound = vec![];
    // A branch the index holds without any state (a database from before restored fork
    // states, 008c6ba) gets it back first; the worklist below then resolves it.
    let start = txn.total_changes();
    super::branches::restore_stateless(ctx)?;
    let mut born_now: HashSet<String> = std::mem::take(&mut ctx.born).into_iter().collect();
    let ix = index::load(txn)?;
    let mut work: VecDeque<String> = ix.parents_first().into_iter().map(String::from).collect();
    for b in db::branches(txn)? {
        if ix.get(&b).is_none() {
            work.push_back(b);
        }
    }
    ctx.dirs = by_branch.clone();
    // Format-4 branch directories, by their own first records, and by parent (`first`).
    let firsts = first::all(by_branch);
    let mut kids: HashMap<String, Vec<String>> = HashMap::new();
    for (dir, cands) in &firsts {
        for c in cands.values() {
            let v = kids.entry(c.parent.clone()).or_default();
            if !v.contains(dir) {
                v.push(dir.clone());
            }
        }
    }
    for v in kids.values_mut() {
        v.sort_by(|a, b| fin_core::branch::order_key(a).cmp(&fin_core::branch::order_key(b)));
    }
    let mut seen = HashSet::new();
    // Which iteration changed the database: each one's changes go to its branch.
    let (mut within, mut changed_in) = (0u64, HashSet::new());
    let mut current: Option<(String, u64, bool)> = None;
    let mut close = |cur: Option<(String, u64, bool)>, ctx: &Ctx, within: &mut u64| {
        if let Some((b, at, was)) = cur {
            let moved = txn.total_changes() - at;
            *within += moved;
            if moved > 0 || (ctx.changed && !was) {
                changed_in.insert(b);
            }
        }
    };
    while let Some(branch) = work.pop_front() {
        close(current.take(), ctx, &mut within);
        current = Some((branch.clone(), txn.total_changes(), ctx.changed));
        if seen.contains(&branch) || only.is_some_and(|o| !o.contains(&branch)) {
            continue;
        }
        if let Some(cands) = firsts.get(&branch) {
            // Staged right before it is resolved, so nothing between undoes the stage.
            let plan = first::plan(txn, &branch, cands)?;
            if first::run(ctx, &branch, plan)? {
                born_now.insert(branch.clone());
            }
        }
        if db::latest_rev(txn, &branch)?.is_none() {
            // An index row without any state is damage; its directory waits (leftover). A
            // branch the orphan rule took out has none either; it is not marked seen, so a `branch`
            // record later in the pass that makes the same id again is followed.
            continue;
        }
        seen.insert(branch.clone());
        // A 4B branch takes the segments that name its `branch` record (Decision 33); the
        // others are classified after the worklist (`aside::leftovers`).
        let record = index::get(txn, &branch)?.and_then(|i| i.record);
        let segs: Vec<SegRef> = by_branch
            .get(&branch)
            .map(|all| {
                all.iter()
                    .filter(|s| record.is_none() || s.header().branch_record == record)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let line = known::line(txn, &branch)?;
        let fork = known::fork_point(txn, &branch)?;
        // The epoch rule's own lease is the branch's (spec 4 §4.9.3: epochs are per branch).
        let held = held_by_branch.get(&branch).copied();
        let holds = held.is_some();
        let key = Key {
            segs: segs.iter().map(|s| s.hash().to_string()).collect(),
            line,
            held,
            lease_top: tops.top_for(&branch),
            kind,
            fork: fork.clone(),
            record,
        };
        if let Some((k, v)) = prior.get(&branch)
            && *k == key
        {
            follow_kids(txn, &branch, &kids, &firsts, &mut seen, &mut work)?;
            cache.insert(branch, (key, v.clone()));
            continue;
        }
        let mut key = key;
        let build = |ctx: &mut Ctx, line: &known::Line| -> Result<_, StoreError> {
            known::build(txn, &branch, line, ctx.all_tx()?, holds, kind, fork.clone())
        };
        let mut res = resolve(&segs, &build(ctx, &key.line)?);
        resolves += 1;
        let mut rewound = vec![];
        let held_of = |b: &str| held_by_branch.get(b).copied();
        if let Some(lost) = rewind::eligible(ctx, &branch, &res, &held_of, key.lease_top, kind)? {
            rewound.push(rewind::run(ctx, &branch, &lost, &segs)?);
            let cause = orphaned::Cause::applied_line(lost.winner_epoch());
            rewound.extend(orphaned::orphan(ctx, by_branch, lost.children(), &cause)?);
            #[cfg(any(test, feature = "test-hooks"))]
            if std::mem::take(&mut *fail_rewind) {
                // Dropping `txn` rolls the rewind back, as a crash before the commit.
                return Err(CoreError::new("TEST_FAULT", "injected failure in a rewind").into());
            }
            key.line = known::line(txn, &branch)?;
            res = resolve(&segs, &build(ctx, &key.line)?);
            resolves += 1;
        }
        let head = if born_now.contains(&branch) {
            // Made by this pass: its fork snapshot is uncommitted, so it stays off the cache.
            let mut fresh = HashMap::new();
            refresh(txn, &mut fresh, &branch)?;
            fresh.remove(&branch)
        } else {
            refresh(txn, heads, &branch)?;
            heads.get(&branch).cloned()
        };
        let mut out = apply::branch(ctx, &branch, &key.line, &segs, &res, head, by_branch)?;
        let changed = out.changed || !rewound.is_empty() || born_now.contains(&branch);
        rewound.append(&mut out.rewound);
        // Branches an imported `branch` record took the id from (`branches::fold`).
        rewound.append(&mut ctx.rewound);
        // An orphaned branch leaves the head cache (a later record may make its id again).
        for w in rewound.iter().filter(|w| w.branch != branch) {
            new_heads.push((w.branch.clone(), None));
        }
        out_rewound.append(&mut rewound);
        applied.extend(out.applied);
        if changed {
            new_heads.push((branch.clone(), out.head));
        }
        for child in std::mem::take(&mut ctx.born) {
            // A branch made again (its id taken by a winning record) is resolved again.
            seen.remove(&child);
            born_now.insert(child.clone());
            work.push_back(child);
        }
        follow_kids(txn, &branch, &kids, &firsts, &mut seen, &mut work)?;
        cache.insert(branch, (key, out.verdict));
    }
    close(current.take(), ctx, &mut within);
    // A staged branch whose first record did not apply waits as a leftover.
    for gone in first::unstage(ctx)? {
        new_heads.push((gone, None));
    }
    Ok(PassOut {
        cache,
        new_heads,
        resolves,
        applied,
        rewound: out_rewound,
        dirs: std::mem::take(by_branch),
        changed_in,
        changed_outside: txn.total_changes() - start != within,
    })
}

/// Queues the format-4 directories whose first records name `parent` (`first`), now that
/// `parent` is resolved: one already resolved this pass is resolved again only when its
/// stage would change (a record that now beats its holder).
fn follow_kids(
    txn: &Transaction,
    parent: &str,
    kids: &HashMap<String, Vec<String>>,
    firsts: &HashMap<String, BTreeMap<String, Candidate>>,
    seen: &mut HashSet<String>,
    work: &mut VecDeque<String>,
) -> Result<(), StoreError> {
    for dir in kids.get(parent).into_iter().flatten() {
        if seen.contains(dir) {
            let cands = firsts.get(dir).expect("kids come from firsts");
            if matches!(first::plan(txn, dir, cands)?, first::Plan::Keep) {
                continue;
            }
            seen.remove(dir);
        }
        work.push_back(dir.clone());
    }
    Ok(())
}
