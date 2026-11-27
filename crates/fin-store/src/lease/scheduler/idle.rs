//! Step 5 of the beat (module docs of [`super`]): the idle releases (spec 4 §4.9.3 "Idle
//! release"; U2 stage 3 Task 5).
//!
//! A held lease whose branch had no commit, no unexported row, no write in flight, no bound
//! session and no pending gate for its window ([`super::super::Params::idle_after`]: 6 beats,
//! 30 s; 10 beats, 10 min, on a sync folder) is released by §3.5's release write. The table
//! reads the store's [`Activity`] at every poll, in memory: a sample that changed, or one that
//! is busy, starts the window again from that poll. A due release runs under the lease's I/O:
//! the activity is looked at again (a maintenance hold, [`Activity::hold`], puts it off to the
//! next beat without restarting the window), then a fresh fence pass over the lease must find
//! it held (it runs the lease's own looks, mending our own torn record), and then the
//! release's own looks and write ([`Idle::release`]). Written, the lease is lost (`released`)
//! and leaves the table; a takeover found right after the write makes it another server's
//! (`NotOurs`). A write that failed leaves the lease held (its record put back) and is retried
//! at the next beat, as long as the branch stays idle; until it lands the lease reads as held.
//! The fresh pass's trust is withdrawn right before the write and again right after it
//! ([`Shared::untrust`]): a write that landed but could not be read back counts as failed while
//! its record may read released to other servers, so the lease's next fence runs a pass of its
//! own and finds that.

use std::sync::Arc;
use std::time::Instant;

use super::super::activity::{Activity, Sample};
use super::super::authority::FenceVerdict;
use super::super::clock::lock;
use super::pass::{Entry, fence_in, release_hook};
use super::{Released, Shared};

/// What a held lease lends its table for its idle release (module docs).
pub(crate) trait Idle: Send + Sync {
    /// The activity the store handed the lease (a fresh one until it does).
    fn activity(&self) -> Activity;

    /// Under the lease's I/O: unless the lease is let go or lost, or `go` (run under that I/O)
    /// says no, its release (looks, write, the claims again after it). `None`: nothing was
    /// written and the lease is as it was. A written release (or one overtaken by a takeover)
    /// loses the lease; a failed write leaves it held. `untrust` runs, under that I/O, once `go`
    /// said yes and again once the release returns (module docs); `before_write` runs right
    /// before the write.
    fn release(
        &self,
        go: &mut dyn FnMut() -> bool,
        untrust: &mut dyn FnMut(),
        before_write: &mut dyn FnMut(),
    ) -> Option<Released>;

    /// The table was fenced (its deadline passed, or a twin was found): nothing of it writes the
    /// lease's record any more, so this process may re-take it at once (`registry`, as a
    /// project lease whose heartbeat thread ended).
    fn stopped(&self) {}
}

/// A held lease's idle window, in its table.
pub(super) struct Watch {
    pub idle: Arc<dyn Idle>,
    /// The activity as last sampled.
    pub seen: Sample,
    /// Since when the lease has been idle (the poll that last saw activity, or its acquisition).
    pub since: Instant,
    /// A release not due before (a failed or declined attempt waits for the next beat).
    pub not_before: Instant,
}

impl Watch {
    pub fn new(idle: Arc<dyn Idle>, stamped: Instant) -> Watch {
        let seen = idle.activity().sample();
        Watch {
            idle,
            seen,
            since: stamped,
            not_before: stamped,
        }
    }
}

/// Step 5's idle releases (module docs) as of `now` (the poll's instant), while the table is
/// not fenced or stopping.
pub(super) fn releases(s: &Shared, now: Instant) {
    let window = s.params.idle_after;
    let due: Vec<(Entry, Arc<dyn Idle>, Sample)> = {
        let mut st = lock(&s.state);
        let st = &mut *st;
        let mut due = Vec::new();
        for (entry, w) in &mut st.idle {
            // Lost already (evidence, or the per-branch bound): not ours to release idle.
            if !st.leases.contains(entry)
                || st.owed.contains(entry)
                || st.evicted.contains_key(entry)
            {
                continue;
            }
            let sample = w.idle.activity().sample();
            if sample != w.seen || sample.busy {
                w.seen = sample;
                w.since = now;
            } else if w.since.checked_add(window).is_some_and(|t| now >= t) && now >= w.not_before {
                due.push((entry.clone(), w.idle.clone(), sample));
            }
        }
        due
    };
    for (entry, idle, sample) in due {
        if s.deadline().is_err() || lock(&s.state).stop {
            return;
        }
        let (branch, epoch) = (entry.0.as_str(), entry.1);
        // A maintenance hold puts the release off (to the next beat), without restarting the
        // window ([`Activity::hold`]).
        let mut go = || {
            !idle.activity().held()
                && idle.activity().sample() == sample
                && s.deadline().is_ok()
                && fence_in(s, branch, epoch, None) == FenceVerdict::Held
        };
        let done = idle.release(&mut go, &mut || s.untrust(&entry), &mut || release_hook(s));
        let mut st = lock(&s.state);
        let retry = |st: &mut super::State| {
            if let Some(w) = st.idle.get_mut(&entry) {
                w.not_before = s.now() + s.params.heartbeat;
            }
        };
        match done {
            None => retry(&mut st),
            Some(Released::Retry) => {
                st.failed_releases += 1;
                retry(&mut st);
            }
            Some(Released::Written) => {
                st.idle_released += 1;
                st.forget(&entry);
            }
            Some(Released::NotOurs) => {
                st.not_ours += 1;
                st.forget(&entry);
            }
        }
        drop(st);
        s.wake.notify_all();
    }
}
