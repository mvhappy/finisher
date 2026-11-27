//! Superseding a folder snapshot that differs from the log (#577, spec §3.8): a maintenance
//! step of the lease holder, beside compaction's (it runs in a compaction run, one branch a
//! unit, through the same [`Planned`] and phased access).
//!
//! # When
//!
//! While this server holds the lease, the project is writable (`main_read_only()` is `None`, the
//! run's own guard), its database rests on no seed not yet compared or found to differ
//! (`crate::diffs::log_built`: its state is the log's), and, per branch, neither the branch
//! nor an ancestor rests on a seed only a partial replay settled (`seedPartial`,
//! `crate::diffs::rests_on_partial`; released, the branch is checked afresh). What holds it
//! is reported as waiting, reason `seed`. Per branch, again when the holder takes the lease
//! (a lease of another epoch), after a rebuild (another incarnation), when the names in
//! `snapshots/<branch>/` change (listed at most every [`RETRY`]; a change found
//! by the light tick's due check forgets the branch's last check, so the one-unit step after
//! it runs one), and, when the last check could not settle it, once the exported head moved.
//!
//! # What
//!
//! A fresh read of the branch ([`view`]); the seedable seqs are those above the branch's start
//! (`main` 0, a child its fork seq) and below its first `branch` or `branchSet` record
//! (`import::records::seed_for`). Among the on-chain snapshots there of this project and
//! genesis (one of a newer model is never judged), at the highest seq: if one does not hold
//! the database's state ([`pack::snapshot_matches`]), the holder places a snapshot at the
//! highest seedable seq at or below the exported head ([`place`]: unless one there holds the
//! state already; fenced, written once, read back; none of a partial state or above the
//! cap). Above the differing snapshot it becomes the seed; at its seq the two disagree, so
//! that seq seeds nothing, and the check runs again once the exported head has moved: at most
//! two files per differing snapshot. The differing snapshot is never modified, moved or
//! deleted. A server that never holds the lease repairs nothing.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Instant;

use rusqlite::params;

use super::pack::{self, Ctx, read_snapshot};
use super::planned::Planned;
use super::snapshot::{Placed, SnapPlan, place};
use super::{CompactReport, OVERTAKEN, RETRY, Step, view};
use crate::folder::{FolderKey, SegmentStore};
use crate::lease::LeaseState;
use crate::names::SnapName;
use crate::{Store, StoreAccess, StoreError, db};

/// What the last check of a branch rests on.
struct Memo {
    /// The database's incarnation and the lease's epoch then.
    key: (String, Option<u64>),
    /// The snapshot names in `snapshots/<branch>/` then.
    names: BTreeSet<String>,
    /// Checked again once the exported head is no longer this (the check could not settle).
    recheck_head: Option<u64>,
}

/// The supersede state held by the store (in memory; forgotten with the lease).
#[derive(Default)]
pub(crate) struct Supersede {
    memos: HashMap<String, Memo>,
    retry: HashMap<String, Instant>,
    listed_at: Option<Instant>,
}

impl Supersede {
    pub(super) fn forget(&mut self) {
        *self = Supersede::default();
    }

    /// A forced run (`fin project compact`) checks a waiting branch again at once.
    pub(super) fn clear_retry(&mut self) {
        self.retry.clear();
    }
}

fn memo_key(store: &Store) -> Result<(String, Option<u64>), StoreError> {
    let epoch = match store.lease_state() {
        LeaseState::Held { epoch } => Some(epoch),
        _ => None,
    };
    Ok((crate::history::incarnation(&store.conn)?, epoch))
}

fn exported_head(store: &Store, branch: &str) -> Result<u64, StoreError> {
    let seq: Option<i64> = store.conn.query_row(
        "SELECT max(seq) FROM txs WHERE branch = ?1 AND exported = 1",
        params![branch],
        |r| r.get(0),
    )?;
    Ok(seq.map_or(0, |s| u64::try_from(s).unwrap_or(0)))
}

/// The snapshot names in `snapshots/<branch>/` (folder I/O, without the store). `None`: it
/// could not be listed.
fn names(folder: &dyn SegmentStore, branch: &str) -> Option<BTreeSet<String>> {
    let dir = FolderKey::snapshots(branch).ok()?;
    match folder.list_names(&dir, false) {
        Ok(l) => Some(
            l.entries
                .into_iter()
                .filter_map(|e| e.key?.name().map(str::to_owned))
                .filter(|n| SnapName::parse(n).is_some())
                .collect(),
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(BTreeSet::new()),
        Err(_) => None,
    }
}

/// The branches a supersede check is due on (module docs, "When"). A branch due whose
/// directory holds no snapshot is settled here, without a read. `None`: `access` lost the
/// store.
pub(super) fn due<A: StoreAccess>(
    access: &mut A,
    now: Instant,
) -> Result<Option<Vec<String>>, StoreError> {
    type Plan = (Arc<dyn SegmentStore>, Vec<(String, bool)>, bool);
    let plan = with!(access, |s| -> Result<Option<Plan>, StoreError> {
        if !crate::diffs::log_built(&s.conn)? {
            return Ok(None);
        }
        let key = memo_key(s)?;
        let list_all = s
            .compact
            .supersede
            .listed_at
            .is_none_or(|t| now.saturating_duration_since(t) >= RETRY);
        let mut branches = vec![];
        for b in db::branches(&s.conn)? {
            // A seed only a partial replay settled holds the branch (`steps` reports it); its
            // last check is forgotten, so it is checked afresh once released.
            if crate::diffs::rests_on_partial(&s.conn, &b)? {
                s.compact.supersede.memos.remove(&b);
                continue;
            }
            if s.compact.supersede.retry.get(&b).is_some_and(|t| now < *t) {
                continue;
            }
            let stale = match s.compact.supersede.memos.get(&b) {
                None => true,
                Some(m) => {
                    m.key != key
                        || m.recheck_head
                            .is_some_and(|h| exported_head(s, &b).is_ok_and(|x| x != h))
                }
            };
            if stale || list_all {
                branches.push((b, stale));
            }
        }
        Ok(Some((s.folder.clone(), branches, list_all)))
    })?;
    let Some((folder, branches, list_all)) = plan else {
        return Ok(Some(vec![]));
    };
    // Without the store: the listings.
    let listed: Vec<_> = branches
        .into_iter()
        .map(|(b, stale)| {
            let n = names(folder.as_ref(), &b);
            (b, stale, n)
        })
        .collect();
    with!(access, |s| -> Result<Vec<String>, StoreError> {
        let key = memo_key(s)?;
        let sup = &mut s.compact.supersede;
        if list_all {
            sup.listed_at = Some(now);
        }
        let mut due = vec![];
        for (b, stale, n) in listed {
            match (stale, n) {
                (true, Some(n)) if n.is_empty() => {
                    let memo = Memo {
                        key: key.clone(),
                        names: n,
                        recheck_head: None,
                    };
                    sup.memos.insert(b, memo);
                }
                (true, _) => due.push(b),
                // Names that changed make the branch stale until a check notes it again, so
                // the run after this due check (which lists nothing more) still runs it.
                (false, Some(n)) if sup.memos.get(&b).is_some_and(|m| m.names != n) => {
                    sup.memos.remove(&b);
                    due.push(b);
                }
                (false, _) => {}
            }
        }
        Ok(due)
    })
    .map(Some)
}

/// The supersede checks due, one unit each, through `access`. `Some(true)`: the run stops
/// (the lease is lost, or a step was overtaken). `None`: `access` lost the store.
pub(super) fn steps<A: StoreAccess>(
    access: &mut A,
    planned: &Planned,
    report: &mut CompactReport,
    units: &mut usize,
    now: Instant,
) -> Result<Option<bool>, StoreError> {
    // What holds the supersede (reported as waiting, reason `seed`): the whole database
    // while a seed is uncompared or differs, a branch resting on a partial-replay seed.
    let held = with!(access, |s| -> Result<Vec<String>, StoreError> {
        if !crate::diffs::log_built(&s.conn)? {
            return Ok(vec!["supersede".to_string()]);
        }
        let mut held = vec![];
        if !crate::diffs::seeds_partial(&s.conn)?.is_empty() {
            for b in db::branches(&s.conn)? {
                if crate::diffs::rests_on_partial(&s.conn, &b)? {
                    held.push(b);
                }
            }
        }
        Ok(held)
    })?;
    for what in held {
        report.waiting.push((what, crate::diffs::SEED_WAIT.into()));
    }
    let Some(due) = due(access, now)? else {
        return Ok(None);
    };
    for branch in due {
        if *units == 0 {
            break;
        }
        *units -= 1;
        let Some(step) = check(access, planned, &branch)? else {
            return Ok(None);
        };
        match step {
            Step::Done(()) | Step::Gone | Step::Abandon(_) => {}
            Step::Wait(why) => {
                with!(access, |s| s
                    .compact
                    .supersede
                    .retry
                    .insert(branch.clone(), now + RETRY));
                report.waiting.push((branch, why));
            }
            Step::Stopped(why) => {
                report.skipped = Some(why);
                return Ok(Some(true));
            }
            Step::Overtaken => {
                report.skipped = Some(OVERTAKEN.into());
                return Ok(Some(true));
            }
        }
    }
    Ok(Some(false))
}

/// What the check found with the store, before reading the snapshots at the top seq.
struct Found {
    /// The on-chain snapshots at the highest seedable seq that has one (current model).
    top: Vec<(FolderKey, std::path::PathBuf)>,
    top_seq: u64,
    /// Where a new one goes: the highest seedable seq at or below the exported head.
    target: SnapPlan,
    exported: u64,
}

/// Notes the check of `branch` (with the store).
fn note(store: &mut Store, branch: &str, names: BTreeSet<String>, recheck_head: Option<u64>) {
    if let Ok(key) = memo_key(store) {
        let memo = Memo {
            key,
            names,
            recheck_head,
        };
        store
            .compact
            .supersede
            .memos
            .insert(branch.to_string(), memo);
        store.compact.supersede.retry.remove(branch);
    }
}

/// The first `branch` or `branchSet` record of `branch` (`u64::MAX`: none).
fn first_branch_record(store: &Store, branch: &str) -> Result<u64, StoreError> {
    let kinds = [
        db::kind_text(fin_core::RecordKind::Branch)?,
        db::kind_text(fin_core::RecordKind::BranchSet)?,
    ];
    let seq: Option<i64> = store.conn.query_row(
        "SELECT min(seq) FROM txs WHERE branch = ?1 AND kind IN (?2, ?3)",
        params![branch, kinds[0], kinds[1]],
        |r| r.get(0),
    )?;
    Ok(seq.map_or(u64::MAX, |s| u64::try_from(s).unwrap_or(u64::MAX)))
}

/// The check of one branch (module docs, "What").
fn check<A: StoreAccess>(
    access: &mut A,
    planned: &Planned,
    branch: &str,
) -> Result<Option<Step<()>>, StoreError> {
    type Start = Option<(view::ViewPlan, Ctx)>;
    let start = with!(access, |s| -> Result<Result<Start, Step<()>>, StoreError> {
        if !planned.fresh(s) {
            return Ok(Err(Step::Overtaken));
        }
        if !crate::diffs::log_built(&s.conn)? || crate::diffs::rests_on_partial(&s.conn, branch)? {
            return Ok(Ok(None));
        }
        Ok(Ok(Some((view::plan(s, branch)?, Ctx::new(s)?))))
    })?;
    let (vplan, ctx) = match start {
        Err(step) => return Ok(Some(step)),
        Ok(None) => return Ok(Some(Step::Done(()))),
        Ok(Some(p)) => p,
    };
    // Without the store: the fence, the names, the fresh read.
    if let super::Fence::Lost(why) = planned.check_in(branch, 0) {
        return Ok(Some(Step::Stopped(why)));
    }
    let Some(names) = names(ctx.folder.as_ref(), branch) else {
        return Ok(Some(Step::Wait(format!(
            "cannot list the snapshots of {branch}"
        ))));
    };
    let scanned = match vplan.scan() {
        Ok(s) => s,
        Err(why) => return Ok(Some(Step::Wait(why))),
    };
    let found = with!(access, |s| -> Result<
        Result<Option<Found>, Step<()>>,
        StoreError,
    > {
        if !planned.fresh(s) {
            return Ok(Err(Step::Overtaken));
        }
        let v = match scanned.finish(s)? {
            Ok(v) => v,
            Err(why) => return Ok(Err(Step::Wait(why))),
        };
        let start = v.fork.as_ref().map_or(0, |f| f.seq);
        let below = first_branch_record(s, branch)?;
        let seedable = |seq: u64| seq > start && seq < below;
        let candidates: Vec<_> = v
            .snaps
            .iter()
            .filter(|n| {
                let h = &n.header;
                seedable(h.seq)
                    && v.chain.get(&h.seq) == Some(&h.tx_hash)
                    && h.project_id == ctx.project_id
                    && h.genesis_hash == ctx.genesis
                    // A newer model's snapshot is never judged (arch D39).
                    && h.model_schema_version <= fin_core::SCHEMA_VERSION
            })
            .collect();
        let Some(top_seq) = candidates.iter().map(|n| n.header.seq).max() else {
            note(s, branch, names.clone(), None);
            return Ok(Ok(None));
        };
        let exported = v.exported_through;
        // The folder is ahead of the database: judged once the head reaches it.
        if top_seq > exported {
            note(s, branch, names.clone(), Some(exported));
            return Ok(Ok(None));
        }
        let target_seq = exported.min(below.saturating_sub(1));
        let Some(tx_hash) = v.chain.get(&target_seq) else {
            note(s, branch, names.clone(), Some(exported));
            return Ok(Ok(None));
        };
        Ok(Ok(Some(Found {
            top: candidates
                .iter()
                .filter(|n| n.header.seq == top_seq)
                .map(|n| (n.key.clone(), n.path.clone()))
                .collect(),
            top_seq,
            target: SnapPlan::new(&ctx, &v, target_seq, tx_hash),
            exported,
        })))
    })?;
    let found = match found {
        Err(step) => return Ok(Some(step)),
        Ok(None) => return Ok(Some(Step::Done(()))),
        Ok(Some(f)) => f,
    };
    // Without the store: the snapshots at the top seq.
    let reads: Vec<_> = found
        .top
        .iter()
        .map(|(key, path)| (path, read_snapshot(ctx.folder.as_ref(), key)))
        .collect();
    let differs = with!(access, |s| -> Result<Result<bool, Step<()>>, StoreError> {
        if !planned.fresh(s) {
            return Ok(Err(Step::Overtaken));
        }
        for (path, read) in &reads {
            match read {
                Ok(snap) => {
                    if pack::snapshot_matches(s, branch, path, snap)?.is_err() {
                        return Ok(Ok(true));
                    }
                }
                Err(why) => return Ok(Err(Step::Wait(why.clone()))),
            }
        }
        note(s, branch, names.clone(), None);
        Ok(Ok(false))
    })?;
    match differs {
        Err(step) => return Ok(Some(step)),
        Ok(false) => return Ok(Some(Step::Done(()))),
        Ok(true) => {}
    }
    let same_seq = found.target.seq == found.top_seq;
    let placed = match place::<A, ()>(access, planned, &ctx, branch, found.target)? {
        None => return Ok(None),
        Some(Err(step)) => return Ok(Some(step)),
        Some(Ok(p)) => p,
    };
    let mut names = names;
    // At the differing seq itself (or when none could be written), again once the head moves.
    let recheck = match placed {
        Placed::Written(n) => {
            names.insert(n);
            same_seq.then_some(found.exported)
        }
        Placed::Present(_) => same_seq.then_some(found.exported),
        Placed::Skipped => Some(found.exported),
    };
    with!(access, |s| note(s, branch, names, recheck));
    Ok(Some(Step::Done(())))
}
