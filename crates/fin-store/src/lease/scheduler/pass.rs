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
//! - **a record that cannot be read** (a failed read, no valid record after the re-reads, an
//!   empty placeholder) is not evidence and fails no beat: that branch's trust is withdrawn, so
//!   its fences refuse (`transient`) until a pass reads it held again. Our own torn record
//!   (every byte that of the lease's record or of it released, no claim above its epoch of any
//!   age, the path still reaching the folder: §3.5's #55 exception) is written back held by the
//!   lease ([`Mend`]), and held only if the claims, listed again after that write, still show
//!   none above its epoch (an acquirer's record written meanwhile lost to ours). After a
//!   record read as ours, the path must still reach the folder the lease was acquired in
//!   ([`Mend::here`], #401): another folder (a copy of ours put at the path after it moved
//!   away names us too) is evidence; a look that cannot tell withdraws its trust. A branch no pass has read held for 2×TTL (from its last such pass, or
//!   its acquisition) is lost alone (`LEASE_LOST`): nothing is written over its record, and its
//!   entry stays in the table, owed a release, which step 5 writes once no fence of the lease
//!   remains and the record reads as ours again;
//! - **a listing error** (`LEASE_CHECK`) tells nothing about any branch: a failed beat (§3.5).
//!   `leases/` not found is no listing error: no claims, and each held record reads missing.
//!
//! In every case the other branches are unaffected. A lease let go and waiting for its release
//! (step 5) is judged too, so evidence drops its release.
//!
//! The table stores, per entry, when a pass last found it held: a fence trusts that for its
//! `max_age` (a commit's 1 s, §3.5), and otherwise runs one pass over the whole table, under the
//! table's pass lock, so leases asking together share it rather than each running its own. A
//! fresh check (no `max_age`) runs one over its own lease only: the listing and its record. A
//! pass that could not read a branch held, or a failed beat, leaves nothing of it to trust, nor
//! does a pass that was still running when a beat failed (§3.5). A release write (idle, the
//! holder's, a let-go one) withdraws its lease's trust right before it and again right after it,
//! and no pass running across either stores trust: a write that landed but counts as failed (its
//! read-back failed) leaves the lease held with its record reading released to other servers, so
//! its next fence must run a pass and find that ([`Shared::untrust`]). Passes never run under the
//! table's state lock (nor, the store's contract, under its database lock).

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::authority::{FencePass, FenceVerdict};
use super::super::claim::{self, ClaimFile};
use super::super::clock::lock;
use super::super::record::{self, BranchRecord, Seen};
use super::super::{LeaseLost, LostKind, names};
use super::{Handle, Shared};

/// A held lease in a table: its branch and epoch.
pub(crate) type Entry = (String, u64);

/// What a held lease lends its table's passes: the repair of its own torn record (module docs).
pub(crate) trait Mend: Send + Sync {
    /// Writes the lease's record back over `seen` (a read that does not decode) if that is
    /// provably our own record torn, the lease is still held and nothing of it is busy looking
    /// or writing (`own_io`: the pass's caller is the lease's own check, holding its I/O):
    /// whether the record now reads back as the lease's with no claim above its epoch, of any
    /// age, listed after the write. `before_write` runs right before the write (a test hook's
    /// point).
    fn mend(&self, seen: &[u8], own_io: bool, before_write: &mut dyn FnMut()) -> bool;

    /// Whether the path still reaches the `.finisher` folder the lease was acquired in (#401):
    /// `Some(false)` when it reaches another folder or none, `None` when that cannot be told now.
    /// A lease whose folder has no identity answers `Some(true)` (the record alone decides).
    fn here(&self) -> Option<bool>;
}

impl Handle {
    /// One pass over `held` (`None`: every lease of the table), applied to the table.
    pub(crate) fn pass(&self, held: Option<&[Entry]>) -> FencePass {
        let _one = lock(&self.shared.passing);
        let held = match held {
            Some(h) => h.to_vec(),
            None => entries(&self.shared),
        };
        run(&self.shared, &held, None)
    }

    /// The fence of `(branch, epoch)`: the verdict of a pass that covered it up to `max_age`
    /// old, else of one pass run now over the whole table (`None`: never trusted, and one pass
    /// run now over this lease alone). The caller is the lease's check, holding the lease's I/O
    /// (so the pass mends its record itself, [`Mend`]).
    pub(crate) fn fence(
        &self,
        branch: &str,
        epoch: u64,
        max_age: Option<Duration>,
    ) -> FenceVerdict {
        fence_in(&self.shared, branch, epoch, max_age)
    }

    /// Why `(branch, epoch)` is lost if a pass found evidence against it (or the per-branch bound
    /// lost it).
    pub(crate) fn evicted(&self, branch: &str, epoch: u64) -> Option<LeaseLost> {
        lock(&self.shared.state)
            .evicted
            .get(&(branch.to_string(), epoch))
            .cloned()
    }
}

/// [`Handle::fence`] on the table's shared part (step 5's idle release runs it, holding the
/// lease's I/O as a lease's own check does).
pub(super) fn fence_in(
    s: &Shared,
    branch: &str,
    epoch: u64,
    max_age: Option<Duration>,
) -> FenceVerdict {
    let entry = (branch.to_string(), epoch);
    let _one = lock(&s.passing);
    {
        let now = s.now();
        let st = lock(&s.state);
        if let Some(why) = st.evicted.get(&entry) {
            return FenceVerdict::Lost(why.reason.clone());
        }
        let fresh = |t: &Instant| max_age.is_some_and(|m| now.saturating_duration_since(*t) <= m);
        if st.trust.get(&entry).is_some_and(fresh) {
            return FenceVerdict::Held;
        }
    }
    let mut held = match max_age {
        Some(_) => entries(s),
        None => Vec::new(),
    };
    if !held.contains(&entry) {
        held.push(entry.clone());
    }
    let pass = run(s, &held, Some(&entry));
    // Lost by the bound in this very pass (its verdict there is only `Unsure`).
    if let Some(why) = lock(&s.state).evicted.get(&entry) {
        return FenceVerdict::Lost(why.reason.clone());
    }
    let scope = super::super::authority::LeaseScope::Branch(entry.0);
    pass.verdict(&scope, epoch).cloned().unwrap_or_else(|| {
        FenceVerdict::Unsure("the fence pass did not cover the branch".to_string())
    })
}

/// Every lease in the table (those let go and waiting for their release among them).
fn entries(s: &Shared) -> Vec<Entry> {
    lock(&s.state).leases.iter().cloned().collect()
}

/// Step 2 of the beat: one pass over the table, applied. `Err` only on a listing error (no
/// evidence about any branch: a failed beat, §3.5); a branch whose record could not be read, or
/// evidence against one, touches that branch alone (module docs).
pub(super) fn step(s: &Shared) -> Result<(), ()> {
    let _one = lock(&s.passing);
    let held = entries(s);
    let pass = run(s, &held, None);
    if pass.check_error.is_some() {
        Err(())
    } else {
        Ok(())
    }
}

/// One pass (module docs) over `held`, applied to the table. The caller holds `passing`, and
/// `own`'s I/O if any (its lease's check).
fn run(s: &Shared, held: &[Entry], own: Option<&Entry>) -> FencePass {
    let started = s.now();
    // A beat failing, or a release write, from here on leaves this pass nothing to trust
    // (`apply`).
    let (since, menders) = {
        let st = lock(&s.state);
        let menders: Vec<Option<Arc<dyn Mend>>> =
            held.iter().map(|e| st.menders.get(e).cloned()).collect();
        ((st.failed, st.distrusts), menders)
    };
    #[cfg(any(test, feature = "test-hooks"))]
    let hook = {
        let mut h = lock(&s.hooks);
        let fence = own.and_then(|_| h.during_fence_pass.take());
        h.during_pass.take().or(fence)
    };
    // `leases/` gone (the project folder moved away or deleted under us): no claims, and each
    // held record then reads missing, which is evidence (as the project lease's own check found
    // its record missing), not a listing error.
    let listing = match claim::list_branches(&s.dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        other => other,
    };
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
                .zip(&menders)
                .map(|(entry @ (b, e), mend)| {
                    let found = claims.get(b).map_or(&[][..], Vec::as_slice);
                    let look = Look {
                        claims: found,
                        server_now: server_ms,
                        stale_ms,
                        mend: mend.as_deref(),
                        own_io: own == Some(entry),
                    };
                    (scope(b), *e, judge(s, b, *e, &look))
                })
                .collect();
            FencePass {
                verdicts,
                server_ms,
                check_error: None,
            }
        }
    };
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(f) = hook {
        f();
    }
    apply(s, started, since, &pass);
    pass
}

fn scope(b: &str) -> super::super::authority::LeaseScope {
    super::super::authority::LeaseScope::Branch(b.to_string())
}

/// What [`judge`] needs beside the record: the branch's claims (from the listing), the
/// listing's server time, stale-after and the lease's repair of its own torn record (and
/// whether the pass's caller holds that lease's I/O).
struct Look<'a> {
    claims: &'a [ClaimFile],
    server_now: Option<i64>,
    stale_ms: i64,
    mend: Option<&'a dyn Mend>,
    own_io: bool,
}

/// One held `(b, e)`'s verdict: its record (read now) and its claims (from the listing).
fn judge(s: &Shared, b: &str, e: u64, look: &Look<'_>) -> FenceVerdict {
    let what = format!("{b}'s lease record");
    let ours = |r: &BranchRecord| r.server_id == s.own && r.run == s.run && r.epoch == e;
    match record::read_branch_settled(&s.dir.join(names::branch_record(b))) {
        Err(err) => return FenceVerdict::Unsure(format!("{what} is unreadable: {err}")),
        Ok(Seen::Missing) => return FenceVerdict::Lost(format!("{what} is missing")),
        Ok(Seen::Placeholder) => return FenceVerdict::Unsure(format!("{what} reads empty")),
        // Mended: its own listing after the write found no claim above, of any age, so the
        // listing from before the write (`look.claims`) says nothing more.
        Ok(Seen::Corrupt(seen))
            if look
                .mend
                .is_some_and(|m| m.mend(&seen, look.own_io, &mut || hook(s))) =>
        {
            return FenceVerdict::Held;
        }
        Ok(Seen::Corrupt(_)) => {
            return FenceVerdict::Unsure(format!(
                "{what} fails its checksum (damaged, torn, or being rewritten by another server)"
            ));
        }
        Ok(Seen::Valid(r)) if ours(&r) && !r.released => {
            // A copy of our folder put at the path after ours moved away names us too: the
            // path must still reach the folder acquired, looked at after the read (#401).
            match look.mend.map_or(Some(true), Mend::here) {
                Some(true) => {}
                Some(false) => {
                    return FenceVerdict::Lost(format!(
                        "{} is no longer the folder {b}'s lease was acquired in",
                        s.dir.display()
                    ));
                }
                None => {
                    return FenceVerdict::Unsure(format!(
                        "cannot tell whether {} is still the folder {b}'s lease was acquired in",
                        s.dir.display()
                    ));
                }
            }
        }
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
    let young = |c: &ClaimFile| match (look.server_now, c.server_ms) {
        (Some(now), Some(m)) => now - m <= look.stale_ms,
        _ => true,
    };
    match look.claims.iter().rev().find(|c| c.epoch > e && young(c)) {
        Some(c) => FenceVerdict::Lost(format!(
            "a newer claim {} exists; this lease was epoch {e}",
            names::Claims::Branch(b).name(c.epoch)
        )),
        None => FenceVerdict::Held,
    }
}

/// The test hook run right before a mend's write ([`Mend::mend`]).
fn hook(s: &Shared) {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(f) = lock(&s.hooks).before_mend_write.take() {
        f();
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = s;
}

/// The test hook run right before a release step 5 writes (`LetGo::release`, the idle
/// release).
pub(super) fn release_hook(s: &Shared) {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(f) = lock(&s.hooks).before_release_write.take() {
        f();
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = s;
}

/// Stores `pass` (begun at `started`, after `since`: the failed beats and the release writes so
/// far) in the table: for the leases found held, when (the bound's clock) and trust unless a
/// beat failed meanwhile (§3.5: the next fence runs a full check) or a release was written
/// meanwhile (its record may read released already: [`Shared::untrust`]); no trust for those
/// it could not read held; evidence evicts its lease (and any release owed to it). A lease let
/// go is only dropped: its `Drop`
/// ran, so nothing would ever unregister an eviction kept for it, and its fences refuse
/// already. Then every held lease no pass has read held for 2×TTL is lost alone ([`bound`]).
fn apply(s: &Shared, started: Instant, since: (u64, u64), pass: &FencePass) {
    let mut st = lock(&s.state);
    let trusted = (st.failed, st.distrusts) == since;
    for (scope, e, v) in &pass.verdicts {
        let super::super::authority::LeaseScope::Branch(b) = scope else {
            continue;
        };
        let entry = (b.clone(), *e);
        if !st.leases.contains(&entry) {
            continue;
        }
        match v {
            FenceVerdict::Held => {
                let seen = st.seen.entry(entry.clone()).or_insert(started);
                *seen = (*seen).max(started);
                if trusted {
                    st.trust.insert(entry, started);
                }
            }
            FenceVerdict::Unsure(_) => {
                st.trust.remove(&entry);
            }
            FenceVerdict::Lost(why) => {
                let owed = st.let_go.len();
                st.let_go.retain(|p| p.entry != entry);
                let let_go = st.let_go.len() != owed;
                st.forget(&entry);
                if !let_go {
                    st.evicted
                        .insert(entry, LeaseLost::lost(LostKind::Evidence, why.clone()));
                }
            }
        }
    }
    bound(s, &mut st);
    drop(st);
    s.wake.notify_all();
}

/// Every held lease (not let go, not lost already) that no pass has read held for 2×TTL, from
/// its last such pass or its acquisition, is lost alone (module docs): evicted, so its fences
/// refuse, but kept in the table, owed a release (`owed`), which step 5 writes once its lease is
/// dropped and its record reads as ours again.
fn bound(s: &Shared, st: &mut super::State) {
    let now = s.now();
    let limit = s.params.self_fence;
    let expired: Vec<Entry> = st
        .leases
        .iter()
        .filter(|e| !st.owed.contains(*e) && !st.let_go.iter().any(|p| &p.entry == *e))
        .filter(|e| st.seen.get(*e).is_some_and(|t| now >= *t + limit))
        .cloned()
        .collect();
    for entry in expired {
        let why = format!(
            "no fence pass read {}'s lease record held for {} s (2×TTL)",
            entry.0,
            limit.as_secs()
        );
        st.trust.remove(&entry);
        st.menders.remove(&entry);
        st.owed.insert(entry.clone());
        st.evicted
            .insert(entry, LeaseLost::lost(LostKind::Bound, why));
    }
}
