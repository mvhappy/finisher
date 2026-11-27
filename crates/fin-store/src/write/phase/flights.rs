//! Which branches a write's folder phase is acquiring (`super`): one phase acquires a branch
//! at a time, a second waits for it without the store.

use std::collections::BTreeSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a phase waits for another phase's acquisition of its branches before it goes on
/// without acquiring them (the write's own checks then answer).
pub(super) const FLIGHT_WAIT: Duration = Duration::from_secs(30);

/// The branches being acquired by a phase, and their waiters.
#[derive(Default)]
pub(super) struct Flights {
    set: Mutex<BTreeSet<String>>,
    pub(super) cv: Condvar,
}

impl Flights {
    pub(super) fn lock(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.set.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Waits (without the store) until none of `branches` is in flight, at most `FLIGHT_WAIT`.
    pub(super) fn wait_for(&self, branches: &[String]) {
        let until = Instant::now() + FLIGHT_WAIT;
        let mut set = self.lock();
        while branches.iter().any(|b| set.contains(b)) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            set = self
                .cv
                .wait_timeout(set, left)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }
}

/// A phase's branches in flight; dropping it (also on a panic) ends the flight.
pub(super) struct Flight {
    pub(super) flights: Arc<Flights>,
    pub(super) branches: Vec<String>,
}

impl Drop for Flight {
    fn drop(&mut self) {
        let mut set = self.flights.lock();
        for b in &self.branches {
            set.remove(b);
        }
        drop(set);
        self.flights.cv.notify_all();
    }
}
