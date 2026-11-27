//! The engine's door (U2 stage 3 Task 10, (a′)): the store is entered in arrival order.
//!
//! The engine's state mutex is not fair: a thread that releases it and asks again at once usually
//! gets it back. Before stage 3 one busy writer could already keep reads waiting for hundreds of
//! ms (U2 stage 3 Task 0's benchmark, N = 1); with finisherd's commit lock per branch and a
//! write's folder phase run in steps without the store (`crate::engine::with_writer`), writes to
//! different branches, their phases' steps, reads and the maintenance tick all meet there. The
//! door is a ticket lock held while the mutex is: every short call ([`crate::engine::with_store`]),
//! status and each step of the tick and of a write's phase (`crate::maintenance::Access`) enters
//! through it, so each waits only for those that asked before it. Lock order: finisherd's branch
//! locks → the door → the state mutex; nothing holding the mutex asks for the door. The rare
//! paths that lock the mutex alone (a long call's take and put back, close, automatic backup's
//! checks) are not ordered by it.

// `queued` exists for `tests/writer_phases.rs`, which includes this module by path; the crate's
// own cfg(test) build (clippy --all-targets) has no caller for it.
#![cfg_attr(test, allow(dead_code))]

use std::sync::{Condvar, Mutex, MutexGuard};

/// A first-come, first-served lock (module docs).
#[derive(Default)]
pub(crate) struct Door {
    /// `(next ticket, ticket served)`.
    state: Mutex<(u64, u64)>,
    turn: Condvar,
}

/// One caller's way in: the next caller's comes when it is dropped (also in a panic's unwinding).
pub(crate) struct Entry<'a>(&'a Door);

impl Door {
    fn lock(&self) -> MutexGuard<'_, (u64, u64)> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Waits for this caller's turn, in arrival order.
    pub(crate) fn enter(&self) -> Entry<'_> {
        let mut s = self.lock();
        let ticket = s.0;
        s.0 += 1;
        while s.1 != ticket {
            s = self.turn.wait(s).unwrap_or_else(|p| p.into_inner());
        }
        Entry(self)
    }

    /// How many are waiting at the door or are in (tests).
    #[cfg(test)]
    pub(crate) fn queued(&self) -> u64 {
        let s = self.lock();
        s.0 - s.1
    }
}

impl Drop for Entry<'_> {
    fn drop(&mut self) {
        self.0.lock().1 += 1;
        self.0.turn.notify_all();
    }
}
