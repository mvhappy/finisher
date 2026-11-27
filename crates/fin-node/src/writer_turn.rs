//! The engine's writer turn (U2 stage 3 Task 10, (a′)): writes take the store for their
//! transactions in the order they asked for it.
//!
//! finisherd's commit lock is per branch, and a write's folder phase runs without the store
//! (`crate::engine::with_writer`), so writes to different branches meet at the engine's state
//! mutex. That mutex is not fair: a thread that releases it and asks again at once usually gets
//! it back, so one busy writer could keep the others (and reads) waiting for seconds. The turn
//! is a ticket lock taken after the folder phase and before the mutex, for the transaction only:
//! writes queue in arrival order, and at most one of them contends for the mutex with reads and
//! the maintenance tick at a time, as with one commit lock per project. Lock order: finisherd's
//! branch locks → the turn → the state mutex; reads and the tick never take the turn, and a
//! write never asks for it while it holds the mutex.

// `queued` exists for `tests/writer_phases.rs`, which includes this module by path; the crate's
// own cfg(test) build (clippy --all-targets) has no caller for it.
#![cfg_attr(test, allow(dead_code))]

use std::sync::{Condvar, Mutex, MutexGuard};

/// A first-come, first-served lock (module docs).
#[derive(Default)]
pub(crate) struct WriterTurn {
    /// `(next ticket, ticket served)`.
    state: Mutex<(u64, u64)>,
    turn: Condvar,
}

/// One write's turn: the next write's comes when it is dropped (also in a panic's unwinding).
pub(crate) struct Turn<'a>(&'a WriterTurn);

impl WriterTurn {
    fn lock(&self) -> MutexGuard<'_, (u64, u64)> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Waits for this caller's turn, in arrival order.
    pub(crate) fn take(&self) -> Turn<'_> {
        let mut s = self.lock();
        let ticket = s.0;
        s.0 += 1;
        while s.1 != ticket {
            s = self.turn.wait(s).unwrap_or_else(|p| p.into_inner());
        }
        Turn(self)
    }

    /// How many are waiting for a turn or hold one (tests).
    #[cfg(test)]
    pub(crate) fn queued(&self) -> u64 {
        let s = self.lock();
        s.0 - s.1
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.lock().1 += 1;
        self.0.turn.notify_all();
    }
}
