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
    /// Writes the release: `true` once done (or the record is not the lease's any more),
    /// `false` to try again.
    fn release(&self) -> bool;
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
        if done {
            st.leases.remove(&p.entry);
            st.released += 1;
        } else {
            p.not_before = s.now() + RETRY_AFTER;
            st.let_go.push(p);
        }
        s.wake.notify_all();
    }
}
