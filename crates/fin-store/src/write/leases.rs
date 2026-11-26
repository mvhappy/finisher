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
use crate::{ReadOnlyReason, Store, StoreError};

/// How many rounds a write names its set in before it gives up (`LEASE_LOST`): one per new
/// branch it found, and one more for a lease lost between rounds.
pub(super) const ROUNDS: usize = 4;

/// The fences a round holds through its commit, and each branch's epoch or refusal.
#[derive(Default)]
pub(super) struct Fenced {
    pub(super) fences: Vec<(String, WriteFence)>,
    pub(super) epochs: BTreeMap<String, Result<u64, CoreError>>,
}

/// `PROJECT_READ_ONLY` for a write to `branch` whose lease this server could not acquire:
/// `LEASE_HELD` `{branch, holder}` while another server holds it (or holds it stale, which
/// only a takeover takes), else `LEASE_LOST` `{branch, cause}`.
pub(crate) fn refusal(project_id: &str, branch: &str, state: &LeaseState) -> CoreError {
    let holder = match state {
        LeaseState::HeldElsewhere { holder, .. } | LeaseState::Stale { holder, .. } => {
            Some(holder.clone())
        }
        _ => None,
    };
    match holder {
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

impl Store {
    /// Acquires every branch of `want` this server does not hold, in id order, outside any
    /// database lock (spec 4 §4.9.3). One branch: its refusal, to be answered at that branch
    /// (a subtree reason or `REMOTE_OWNER` outranks it). Several (all or nothing): any refusal
    /// lets go of what this call acquired and refuses the write `LEASE_HELD`, listing every
    /// branch it could not get (`details.branches`). An acquisition whose ordering-rule block
    /// needs no wait runs the import pass that lifts it here (until Task 7's filtered pass).
    pub(crate) fn acquire_set(
        &mut self,
        want: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, CoreError>, StoreError> {
        let mut acquired = Vec::new();
        let mut refused = BTreeMap::new();
        let gate = self.ctl.gate;
        for b in want {
            match self.acquire(b) {
                Ok(true) => acquired.push(b.clone()),
                Ok(false) => {}
                Err(state) => {
                    refused.insert(b.clone(), refusal(&self.project_id, b, &state));
                }
            }
        }
        if want.len() > 1 && !refused.is_empty() {
            for b in &acquired {
                if let Some(l) = self.export.leases.remove(b) {
                    l.release();
                }
                self.ctl.set_seen(
                    b,
                    crate::lease::LeaseState::lost(
                        crate::lease::LostKind::Released,
                        "released: the write that took it was refused",
                    ),
                );
            }
            // What those acquisitions armed goes with them.
            self.ctl.gate = gate;
            let branches: Vec<&String> = refused.keys().collect();
            let reason = ReadOnlyReason::LeaseHeld;
            return Err(CoreError::new(
                "PROJECT_READ_ONLY",
                format!(
                    "the project is read-only ({}): this write's branches {} are held elsewhere",
                    reason.code(),
                    branches
                        .iter()
                        .map(|b| b.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
            .with_details(json!({
                "reason": reason, "projectId": self.project_id, "branches": branches,
            }))
            .with_fix(reason.fix())
            .into());
        }
        if !acquired.is_empty() && self.ctl.gate_needs_no_wait() {
            self.import_pass()?;
        }
        Ok(refused)
    }

    /// The fences of `want` (each marks its write in flight first), before the database lock:
    /// a branch refused (`refused`) or whose fence fails keeps its refusal instead of an epoch.
    pub(super) fn fence_set(
        &self,
        want: &BTreeSet<String>,
        mut refused: BTreeMap<String, CoreError>,
    ) -> Fenced {
        let mut out = Fenced::default();
        for b in want {
            if let Some(e) = refused.remove(b) {
                out.epochs.insert(b.clone(), Err(e));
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
