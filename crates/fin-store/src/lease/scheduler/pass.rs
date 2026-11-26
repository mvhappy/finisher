//! The shared fence pass (spec 4 §4.9.3 "The holder", step 2; "Fencing rides on the shared
//! beat"; U2 stage 3 Task 4).
//!
//! One pass is one uncached listing of `leases/` and one uncached read of each held record
//! (re-read 10 times 20 ms apart while it does not decode, §3.5). For each held `(b, e)`, the
//! record must still name `(S, run, e)`, not released, and no claim of `b` above `e` may be
//! younger than stale-after (45 s; an unknown age counts as young). Its verdicts are per branch:
//! - **evidence** (another record, a missing one, a young claim above) loses that branch alone:
//!   its entry leaves the table at once (and with it any release step 5 still owed it, so a
//!   let-go release is never written over the new holder's record);
//! - **not evidence**, only a failed pass for that branch: a failed or torn read; a listing
//!   error (`LEASE_CHECK`) fails it for every branch. The lease stands; its fences refuse
//!   (`transient`) until a pass covers it again.
//!
//! A lease let go and waiting for its release (step 5 of the beat) is judged too, so evidence
//! drops its release, but a pass that cannot tell for it fails nothing: no fence of it remains,
//! so its check protects no write.
//!
//! The table stores, per entry, when a pass last found it held: a fence trusts that for its
//! `max_age` (a commit's 1 s, §3.5), and otherwise runs one pass over the whole table, under the
//! table's pass lock, so leases asking together share it rather than each running its own. A
//! fresh check (no `max_age`) runs one over its own lease only: the listing and its record. A
//! failed pass for a branch, or a failed beat, leaves nothing of it to trust, nor does a pass
//! that was still running when a beat failed (§3.5). Passes never run under the table's state
//! lock (nor, the store's contract, under its database lock).

use std::time::{Duration, Instant};

use super::super::authority::{FencePass, FenceVerdict};
use super::super::claim::{self, ClaimFile};
use super::super::clock::lock;
use super::super::names;
use super::super::record::{self, BranchRecord, Seen};
use super::{Handle, Shared};

/// A held lease in a table: its branch and epoch.
pub(crate) type Entry = (String, u64);

impl Handle {
    /// One pass over `held` (`None`: every lease of the table), applied to the table.
    pub(crate) fn pass(&self, held: Option<&[Entry]>) -> FencePass {
        let _one = lock(&self.shared.passing);
        let held = match held {
            Some(h) => h.to_vec(),
            None => entries(&self.shared),
        };
        run(&self.shared, &held)
    }

    /// The fence of `(branch, epoch)`: the verdict of a pass that covered it up to `max_age`
    /// old, else of one pass run now over the whole table (`None`: never trusted, and one pass
    /// run now over this lease alone).
    pub(crate) fn fence(
        &self,
        branch: &str,
        epoch: u64,
        max_age: Option<Duration>,
    ) -> FenceVerdict {
        let entry = (branch.to_string(), epoch);
        let _one = lock(&self.shared.passing);
        {
            let now = self.shared.now();
            let st = lock(&self.shared.state);
            if let Some(why) = st.evicted.get(&entry) {
                return FenceVerdict::Lost(why.clone());
            }
            let fresh =
                |t: &Instant| max_age.is_some_and(|m| now.saturating_duration_since(*t) <= m);
            if st.trust.get(&entry).is_some_and(fresh) {
                return FenceVerdict::Held;
            }
        }
        let mut held = match max_age {
            Some(_) => entries(&self.shared),
            None => Vec::new(),
        };
        if !held.contains(&entry) {
            held.push(entry.clone());
        }
        let pass = run(&self.shared, &held);
        let scope = super::super::authority::LeaseScope::Branch(entry.0);
        pass.verdict(&scope, epoch).cloned().unwrap_or_else(|| {
            FenceVerdict::Unsure("the fence pass did not cover the branch".to_string())
        })
    }

    /// Why `(branch, epoch)` is lost if a pass found evidence against it.
    pub(crate) fn evicted(&self, branch: &str, epoch: u64) -> Option<String> {
        lock(&self.shared.state)
            .evicted
            .get(&(branch.to_string(), epoch))
            .cloned()
    }
}

/// Every lease in the table (those let go and waiting for their release among them).
fn entries(s: &Shared) -> Vec<Entry> {
    lock(&s.state).leases.iter().cloned().collect()
}

/// Step 2 of the beat: one pass over the table, applied. `Err` when it failed for any branch
/// still held (no evidence: a failed beat, §3.5); evidence against a branch only loses that
/// branch. A lease let go fails nothing (module docs).
pub(super) fn step(s: &Shared) -> Result<(), ()> {
    let _one = lock(&s.passing);
    let held = entries(s);
    let pass = run(s, &held);
    let st = lock(&s.state);
    let let_go = |b: &str, e: u64| st.let_go.iter().any(|p| p.entry.0 == b && p.entry.1 == e);
    let failed = pass.verdicts.iter().any(|(scope, e, v)| {
        let super::super::authority::LeaseScope::Branch(b) = scope else {
            return false;
        };
        matches!(v, FenceVerdict::Unsure(_)) && !let_go(b, *e)
    });
    if failed { Err(()) } else { Ok(()) }
}

/// One pass (module docs) over `held`, applied to the table. The caller holds `passing`.
fn run(s: &Shared, held: &[Entry]) -> FencePass {
    let started = s.now();
    // A beat failing from here on fails this pass too (`apply`).
    let failed_beats = lock(&s.state).failed;
    let listing = claim::list_branches(&s.dir);
    let server_ms = lock(&s.clock).now_server_ms(s.now());
    let pass = match listing {
        Err(e) => {
            let why = format!("LEASE_CHECK: cannot list {}: {e}", s.dir.display());
            FencePass {
                verdicts: held
                    .iter()
                    .map(|(b, e)| (scope(b), *e, FenceVerdict::Unsure(why.clone())))
                    .collect(),
                server_ms,
                check_error: Some(why),
            }
        }
        Ok(claims) => {
            let stale_ms = i64::try_from(s.params.stale_after.as_millis()).unwrap_or(i64::MAX);
            let verdicts = held
                .iter()
                .map(|(b, e)| {
                    let found = claims.get(b).map_or(&[][..], Vec::as_slice);
                    let v = judge(s, b, *e, found, server_ms, stale_ms);
                    (scope(b), *e, v)
                })
                .collect();
            FencePass {
                verdicts,
                server_ms,
                check_error: None,
            }
        }
    };
    apply(s, started, failed_beats, &pass);
    pass
}

fn scope(b: &str) -> super::super::authority::LeaseScope {
    super::super::authority::LeaseScope::Branch(b.to_string())
}

/// One held `(b, e)`'s verdict: its record (read now) and its claims (from the listing).
fn judge(
    s: &Shared,
    b: &str,
    e: u64,
    claims: &[ClaimFile],
    server_now: Option<i64>,
    stale_ms: i64,
) -> FenceVerdict {
    let what = format!("{b}'s lease record");
    let ours = |r: &BranchRecord| r.server_id == s.own && r.run == s.run && r.epoch == e;
    match record::read_branch_settled(&s.dir.join(names::branch_record(b))) {
        Err(err) => return FenceVerdict::Unsure(format!("{what} is unreadable: {err}")),
        Ok(Seen::Missing) => return FenceVerdict::Lost(format!("{what} is missing")),
        Ok(Seen::Placeholder) => return FenceVerdict::Unsure(format!("{what} reads empty")),
        Ok(Seen::Corrupt(_)) => {
            return FenceVerdict::Unsure(format!(
                "{what} fails its checksum (damaged, torn, or being rewritten by another server)"
            ));
        }
        Ok(Seen::Valid(r)) if ours(&r) && !r.released => {}
        Ok(Seen::Valid(r)) => {
            return FenceVerdict::Lost(format!(
                "{what} now names {} (run {}) at epoch {}{}; this lease was epoch {e}",
                r.server_id,
                r.run,
                r.epoch,
                if r.released { ", released" } else { "" },
            ));
        }
    }
    let young = |c: &ClaimFile| match (server_now, c.server_ms) {
        (Some(now), Some(m)) => now - m <= stale_ms,
        _ => true,
    };
    match claims.iter().rev().find(|c| c.epoch > e && young(c)) {
        Some(c) => FenceVerdict::Lost(format!(
            "a newer claim {} exists; this lease was epoch {e}",
            names::Claims::Branch(b).name(c.epoch)
        )),
        None => FenceVerdict::Held,
    }
}

/// Stores `pass` (begun at `started`, after `failed_beats` failed beats) in the table: trust
/// for the leases found held unless a beat failed meanwhile (§3.5: the next fence runs a full
/// check), none for those it could not tell, and evidence evicts its lease (and any release
/// owed to it). A lease let go is only dropped: its `Drop` ran, so nothing would ever unregister
/// an eviction kept for it, and its fences refuse already.
fn apply(s: &Shared, started: Instant, failed_beats: u64, pass: &FencePass) {
    let mut st = lock(&s.state);
    let trusted = st.failed == failed_beats;
    for (scope, e, v) in &pass.verdicts {
        let super::super::authority::LeaseScope::Branch(b) = scope else {
            continue;
        };
        let entry = (b.clone(), *e);
        if !st.leases.contains(&entry) {
            continue;
        }
        match v {
            FenceVerdict::Held if trusted => {
                st.trust.insert(entry, started);
            }
            FenceVerdict::Held => {}
            FenceVerdict::Unsure(_) => {
                st.trust.remove(&entry);
            }
            FenceVerdict::Lost(why) => {
                st.trust.remove(&entry);
                st.leases.remove(&entry);
                let owed = st.let_go.len();
                st.let_go.retain(|p| p.entry != entry);
                if st.let_go.len() == owed {
                    st.evicted.insert(entry, why.clone());
                }
            }
        }
    }
    drop(st);
    s.wake.notify_all();
}
