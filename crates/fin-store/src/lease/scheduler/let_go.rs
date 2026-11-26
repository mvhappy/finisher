//! Step 5 of the beat (module docs of [`super`]): the releases of leases let go.
//!
//! A lease dropped while held ([`LetGo`]) is not released in its `drop`, which may run while an
//! export past its fence still writes (#429): its entry stays in the table, beaten for, until
//! no fence of it is left anywhere, and then the beat thread writes its release, so other
//! servers take the branch at once instead of finding it held for as long as the table beats.
//! A holder's release whose write failed ([`super::super::branch::BranchLease::release`]) joins
//! this set too, from the next beat on: the authority owns that retry (Task 5), and the record
//! reads held until it lands. Every retry here comes [`RETRY_AFTER`] (1 s) after the last: the
//! lease has no holder left to keep it, so waiting a beat would only keep other servers out
//! longer. The idle releases are [`super::idle`]'s.
//!
//! A lease let go while its activity says the branch has rows not yet exported
//! ([`LetGo::keep`]) is not released: its entry leaves the table unwritten, so its record goes
//! stale and the rows stay this server's to export (the restart shortcut re-takes it), as a
//! store dropped with rows unexported always did (U2 stage 3 Task 5a).

use std::time::Instant;

use super::super::RETRY_AFTER;
use super::super::clock::lock;
use super::Shared;

/// A lease dropped while held, which the beat thread releases (module docs, step 5).
pub(crate) trait LetGo: Send {
    /// Nothing of the lease remains that could still write (no fence of it).
    fn ready(&self) -> bool;
    /// The branch still has rows not yet exported: left to go stale, not released (module
    /// docs).
    fn keep(&self) -> bool {
        false
    }
    /// Writes the release (its looks, the write, the claims again after it); `before_write`
    /// runs right before the write.
    fn release(&self, before_write: &mut dyn FnMut()) -> Released;
}

/// What a [`LetGo::release`] did.
pub(crate) enum Released {
    /// The record reads released (written now, or before).
    Written,
    /// The record is not the lease's any more: nothing written, or our release written over a
    /// takeover's record (its claim found right after the write).
    NotOurs,
    /// A look could not tell or the write failed: try again.
    Retry,
}

pub(super) struct Pending {
    pub entry: (String, u64),
    pub lease: Box<dyn LetGo>,
    pub not_before: Instant,
}

/// Step 5 (module docs) as of `now` (the poll's instant): every lease let go whose fences are all
/// gone is released, while the table is not fenced or stopping; one that cannot be released yet
/// is tried again later.
pub(super) fn releases(s: &Shared, now: Instant) {
    let due: Vec<Pending> = {
        let mut st = lock(&s.state);
        let (due, wait) = std::mem::take(&mut st.let_go)
            .into_iter()
            .partition(|p| p.not_before <= now && p.lease.ready());
        st.let_go = wait;
        due
    };
    for mut p in due {
        // A fenced table writes nothing; a stopping one leaves the rest to staleness.
        if s.deadline().is_err() || lock(&s.state).stop {
            return;
        }
        if p.lease.keep() {
            lock(&s.state).forget(&p.entry);
            s.wake.notify_all();
            continue;
        }
        // No fence of the lease is left; its trust goes anyway, as every release's does.
        s.untrust(&p.entry);
        let done = p.lease.release(&mut || super::pass::release_hook(s));
        s.untrust(&p.entry);
        let mut st = lock(&s.state);
        // A pass that evicted it meanwhile (out of `let_go` while released here) left an
        // eviction no one else would clear: it goes with the entry.
        let entry = p.entry.clone();
        let evicted = !st.leases.contains(&entry);
        match done {
            Released::Written => st.released += 1,
            Released::NotOurs => st.not_ours += 1,
            Released::Retry if !evicted => {
                p.not_before = s.now() + RETRY_AFTER;
                st.let_go.push(p);
            }
            Released::Retry => {}
        }
        if !matches!(done, Released::Retry) || evicted {
            st.forget(&entry);
        }
        drop(st);
        s.wake.notify_all();
    }
}

impl super::Handle {
    /// Leases let go (or released idle) whose record step 5 found another server's (or gone):
    /// nothing written, or ours written over a takeover found right after.
    pub fn let_go_not_ours(&self) -> u64 {
        lock(&self.shared.state).not_ours
    }

    /// Held leases step 5 released after their idle window.
    pub fn idle_released(&self) -> u64 {
        lock(&self.shared.state).idle_released
    }

    /// Release writes that failed and were left to a retry (idle releases, and holders'
    /// releases the authority took over).
    pub fn failed_releases(&self) -> u64 {
        lock(&self.shared.state).failed_releases
    }

    /// Test hook: the evictions the table keeps (leases a pass lost, not yet unregistered).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn evictions_for_test(&self) -> usize {
        lock(&self.shared.state).evicted.len()
    }
}
