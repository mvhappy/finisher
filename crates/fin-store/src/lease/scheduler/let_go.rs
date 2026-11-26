//! Step 5 of the beat (module docs of [`super`]): the releases of leases let go.
//!
//! A lease dropped while held ([`LetGo`]) is not released in its `drop`, which may run while an
//! export past its fence still writes (#429): its entry stays in the table, beaten for, until
//! no fence of it is left anywhere, and then the beat thread writes its release, so other
//! servers take the branch at once instead of finding it held for as long as the table beats.
//! Task 5 adds the idle releases here.

use std::time::Instant;

use super::super::RETRY_AFTER;
use super::super::clock::lock;
use super::Shared;

/// A lease dropped while held, which the beat thread releases (module docs, step 5).
pub(crate) trait LetGo: Send {
    /// Nothing of the lease remains that could still write (no fence of it).
    fn ready(&self) -> bool;
    /// Writes the release.
    fn release(&self) -> Released;
}

/// What a [`LetGo::release`] did.
pub(crate) enum Released {
    /// The record reads released (written now, or before).
    Written,
    /// The record is not the lease's any more: nothing written.
    NotOurs,
    /// A look could not tell or the write failed: try again.
    Retry,
}

pub(super) struct Pending {
    pub entry: (String, u64),
    pub lease: Box<dyn LetGo>,
    pub not_before: Instant,
}

/// Step 5 (module docs): every lease let go whose fences are all gone is released, while the
/// table is not fenced or stopping; one that cannot be released yet is tried again later.
pub(super) fn releases(s: &Shared) {
    let now = s.now();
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
        let done = p.lease.release();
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
            st.leases.remove(&entry);
            st.trust.remove(&entry);
            st.evicted.remove(&entry);
        }
        drop(st);
        s.wake.notify_all();
    }
}

impl super::Handle {
    /// Leases let go whose record step 5 found another server's (or gone): nothing written.
    pub fn let_go_not_ours(&self) -> u64 {
        lock(&self.shared.state).not_ours
    }

    /// Test hook: the evictions the table keeps (leases a pass lost, not yet unregistered).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn evictions_for_test(&self) -> usize {
        lock(&self.shared.state).evicted.len()
    }
}
