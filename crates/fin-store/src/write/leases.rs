//! A write's leases (spec 4 §4.9.3 "Acquisition on demand", "A write that stages several
//! branches"; U2 stage 3 Task 6): the branches a write changes are acquired before its
//! transaction, outside the database lock, in id order; each is fenced
//! ([`crate::lease::authority::HeldLease::fence_write`]) before the lock and checked in memory
//! at the same epoch right before the commit.
//!
//! Which branches a write changes is known for sure only inside its operation, so the write
//! names its set in rounds ([`super`]): the caller's targets first; a branch the operation
//! changes that is not in the set (a new branch, recovery's set) is noted
//! ([`WriteCtx::needs`](super::WriteCtx)), the round is rolled back, the set grows by it and
//! the write runs again. A write commits only in a round that changed no branch outside its
//! set.

use std::collections::{BTreeMap, BTreeSet};

use fin_core::CoreError;
use serde_json::json;

use super::TRUSTS_CHECK;
use crate::lease::LeaseState;
use crate::lease::activity::WriteFence;
use crate::tick::Gate;
use crate::{ReadOnlyReason, Store, StoreError};

/// How many rounds a write names its set in before it gives up (`LEASE_LOST`, naming the
/// branches it still needed): one per new branch it found, and one more for a lease lost
/// between rounds.
pub(super) const ROUNDS: usize = 4;

/// The fences a round holds through its commit, and each branch's epoch or refusal.
#[derive(Default)]
pub(super) struct Fenced {
    pub(super) fences: Vec<(String, WriteFence)>,
    pub(super) epochs: BTreeMap<String, Result<u64, CoreError>>,
}

/// What a round's acquisitions found ([`Store::acquire_set`]).
pub(super) struct SetAnswer {
    /// Each branch refused, with its refusal.
    refused: BTreeMap<String, CoreError>,
    /// The first refusal in id order, when the set (several branches) was refused: the write
    /// is refused (all or nothing), at whichever branch it meets first.
    pub(super) set_refusal: Option<CoreError>,
}

/// `PROJECT_READ_ONLY` for a write to `branch` whose lease this server could not acquire:
/// `LEASE_HELD` `{branch, holder}` while another server holds it (or holds it stale, which
/// only a takeover takes), else `LEASE_LOST` `{branch, cause}`.
pub(crate) fn refusal(project_id: &str, branch: &str, state: &LeaseState) -> CoreError {
    match holder_of(state) {
        Some(holder) => {
            let reason = ReadOnlyReason::LeaseHeld;
            CoreError::new(
                "PROJECT_READ_ONLY",
                format!(
                    "branch {branch} is read-only ({}): another server holds its lease",
                    reason.code()
                ),
            )
            .with_details(json!({
                "reason": reason, "projectId": project_id, "branch": branch, "holder": holder,
            }))
            .with_fix(reason.fix())
        }
        None => {
            let why = match state {
                LeaseState::Lost { reason, .. } => reason.clone(),
                _ => "the lease could not be acquired".to_string(),
            };
            lost(project_id, branch, &why)
        }
    }
}

/// Who holds a lease this server could not acquire, if another server does.
fn holder_of(state: &LeaseState) -> Option<String> {
    match state {
        LeaseState::HeldElsewhere { holder, .. } | LeaseState::Stale { holder, .. } => {
            Some(holder.clone())
        }
        _ => None,
    }
}

/// `PROJECT_READ_ONLY`, reason `LEASE_LOST`, `details {branch, cause}`: `branch`'s lease was
/// lost after (or at) this write's fence, so the whole write is rolled back.
pub(crate) fn lost(project_id: &str, branch: &str, why: &str) -> CoreError {
    let reason = ReadOnlyReason::LeaseLost;
    CoreError::new(
        "PROJECT_READ_ONLY",
        format!("the project is read-only ({}): {why}", reason.code()),
    )
    .with_details(json!({
        "reason": reason, "projectId": project_id, "branch": branch, "cause": why,
    }))
    .with_fix(reason.fix())
}

/// Whether refusal `e` makes the write let go of the leases it acquired (spec 4 §4.9.3 "A
/// write that stages several branches"): a read-only refusal, except `CATCHING_UP`, whose
/// leases stay held for the retry (D2).
pub(super) fn lets_go(e: &StoreError) -> bool {
    matches!(e, StoreError::Core(c) if c.code == "PROJECT_READ_ONLY"
        && c.details["reason"] != json!(ReadOnlyReason::CatchingUp))
}

impl Store {
    /// Acquires every branch of `want` this server does not hold, in id order (spec 4
    /// §4.9.1), outside any database lock (spec 4 §4.9.3), each acquisition noted in `taken`.
    /// Each refusal is answered at its branch, after the subtree and `REMOTE_OWNER`
    /// (precedence), for a set as for one branch. Several branches (all or nothing): any
    /// refusal refuses the write; a branch held elsewhere is `LEASE_HELD` listing every branch
    /// held elsewhere (`details.branches`), one that cannot be reached `LEASE_LOST`. The set's
    /// ordering-rule blocks whose wait is over are lifted by one inline pass
    /// (`Store::acquire_lifting`, D2), unless the set was refused.
    pub(super) fn acquire_set(
        &mut self,
        want: &BTreeSet<String>,
        taken: &mut Vec<String>,
    ) -> Result<SetAnswer, StoreError> {
        let all = want.len() > 1;
        // What the write's folder phase met (`super::phase`), first round only: answered
        // again without another attempt under the store, while still not held.
        let mut met = std::mem::take(&mut self.writes.refused);
        // A branch the phase fenced and that is not held now was lost after the write's fence:
        // `LEASE_LOST`, as a loss at the commit's check is (never acquired again).
        for b in std::mem::take(&mut self.writes.fenced) {
            if want.contains(&b) && !self.holds(&b) {
                let state = match self.lease_state_of(&b) {
                    s @ LeaseState::Lost { .. } => s,
                    _ => LeaseState::lost(
                        crate::lease::LostKind::Evidence,
                        "the lease was lost after this write's fence",
                    ),
                };
                met.insert(b, state);
            }
        }
        let (asked, want): (Vec<String>, Vec<String>) = want
            .iter()
            .cloned()
            .partition(|b| met.contains_key(b) && !self.holds(b));
        let phased = std::mem::take(&mut self.writes.phased);
        // Their floors are raised in this write's transaction (`crate::tick::floor`).
        let mut attempts = self.deferring_floor(|s| {
            s.acquire_lifting_after(&want, all, !asked.is_empty(), phased)
        })?;
        attempts.extend(asked.into_iter().map(|b| {
            let state = met[&b].clone();
            (b, Err(state))
        }));
        attempts.sort_by(|a, b| {
            fin_core::branch::order_key(&a.0).cmp(&fin_core::branch::order_key(&b.0))
        });
        taken.extend(
            attempts
                .iter()
                .filter(|(_, r)| *r == Ok(true))
                .map(|(b, _)| b.clone()),
        );
        let elsewhere: Vec<&str> = attempts
            .iter()
            .filter(|(_, r)| r.as_ref().err().and_then(holder_of).is_some())
            .map(|(b, _)| b.as_str())
            .collect();
        let mut refused = BTreeMap::new();
        let mut set_refusal = None;
        for (b, r) in &attempts {
            let Err(state) = r else { continue };
            let mut e = refusal(&self.project_id, b, state);
            if all && holder_of(state).is_some() {
                e.details["branches"] = json!(elsewhere);
            }
            if all && set_refusal.is_none() {
                set_refusal = Some(e.clone());
            }
            refused.insert(b.clone(), e);
        }
        Ok(SetAnswer {
            refused,
            set_refusal,
        })
    }

    /// Lets go of the leases a refused write acquired (`taken`), as they were before it: each
    /// still held is released, and its ordering-rule block is as at the write's start
    /// (`gate`): what those acquisitions armed goes with them. A wait one of them armed is
    /// kept for that branch's next acquisition (`LeaseCtl::waits`, D2); the other branches'
    /// blocks are their own (a block a clean pass of this write lifted stays lifted).
    pub(super) fn release_taken(&mut self, taken: &[String], gate: Gate) {
        self.release_taken_by(taken, "released: the write that took it was refused", false);
        // Every lease of `taken` is let go above (none kept busy), so `restore_gates` opens each
        // one's entry (its `holds` filter only matters for a compaction run, which keeps some):
        // no entry stays for a branch not held (review round 2, L1), by construction.
        self.restore_gates(taken, &gate);
    }

    /// The error of a write that ran out of rounds: the branches its last round still needed
    /// (`needs`), the first in id order as `branch`.
    pub(super) fn out_of_rounds(&self, needs: &BTreeSet<String>) -> CoreError {
        let needs = crate::tick::in_id_order(needs);
        let b = needs.first().map_or(crate::MAIN, String::as_str);
        let why = format!(
            "this write kept finding branches outside its set ({}); try it again",
            needs.join(", ")
        );
        let mut e = lost(&self.project_id, b, &why);
        e.details["branches"] = json!(needs);
        e
    }

    /// The fences of `want` (each marks its write in flight first), before the database lock:
    /// a branch refused (`refused`) or whose fence fails keeps its refusal instead of an epoch.
    /// In a refused set the others take no fence: their rows (at epoch 0) are rolled back.
    pub(super) fn fence_set(&self, want: &BTreeSet<String>, answer: SetAnswer) -> Fenced {
        let SetAnswer {
            mut refused,
            set_refusal,
        } = answer;
        let mut out = Fenced::default();
        for b in want {
            if let Some(e) = refused.remove(b) {
                out.epochs.insert(b.clone(), Err(e));
                continue;
            }
            if set_refusal.is_some() {
                out.epochs.insert(b.clone(), Ok(0));
                continue;
            }
            match self.export.leases.fence_write(b, TRUSTS_CHECK) {
                Ok(f) => {
                    out.epochs.insert(b.clone(), Ok(f.epoch()));
                    out.fences.push((b.clone(), f));
                }
                Err(e) => {
                    let e = lost(&self.project_id, b, &e.message);
                    out.epochs.insert(b.clone(), Err(e));
                }
            }
        }
        out
    }
}

/// In memory, under the lock, right before the commit: every fenced branch still held at the
/// epoch its fence passed at (not lost since, not past its self-fence deadline). Any change
/// refuses the whole write `LEASE_LOST` with that branch.
pub(super) fn recheck_set(
    leases: &crate::export::StoreLeases,
    project_id: &str,
    fenced: &Fenced,
) -> Result<(), StoreError> {
    for (b, f) in &fenced.fences {
        match leases.quick_check(b) {
            Ok(e) if e == f.epoch() => {}
            Ok(e) => {
                let why = format!(
                    "the lease of branch {b} changed from epoch {} to {e} during the write",
                    f.epoch()
                );
                return Err(lost(project_id, b, &why).into());
            }
            Err(e) => return Err(lost(project_id, b, &e.message).into()),
        }
    }
    Ok(())
}

#[cfg(any(test, feature = "test-hooks"))]
impl Store {
    /// Test hook: a real write to `targets` whose operation, in round `i`, changes the
    /// branches of `rounds[i]` (the last list for later rounds), each as an operation does
    /// (`WriteCtx::target`, then its epoch), and appends nothing. The rounds it ran.
    #[doc(hidden)]
    pub fn write_set_for_test(
        &mut self,
        tx_id: &str,
        targets: &[&str],
        rounds: &[Vec<String>],
    ) -> Result<usize, StoreError> {
        let mut round = 0;
        let out = self.write(tx_id, false, targets, |ctx| {
            let list = &rounds[round.min(rounds.len().saturating_sub(1))];
            round += 1;
            for b in list {
                let info = ctx.target(b)?;
                ctx.epoch_of(&info.id)?;
            }
            Ok(round)
        })?;
        Ok(out.unwrap_or(0))
    }
}

impl Store {
    /// The ids of a write's target references that resolve now (a read, before its
    /// transaction); one that does not is left to the operation's own refusal.
    pub(super) fn resolve_targets(&self, targets: &[&str]) -> BTreeSet<String> {
        targets
            .iter()
            .filter_map(|r| crate::branch::index::resolve(&self.conn, r).ok())
            .map(|i| i.id)
            .collect()
    }
}
