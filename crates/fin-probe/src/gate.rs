//! At most [`PROBE_PERMITS`] container parses at once in one process (readiness audit
//! MEDIAIO-2): a parse expands the sample tables of the tracks it reads, so every caller in
//! `finisherd` (`asset.probe`, render facts, a matte's table) waits for a permit instead of
//! adding its tables to the others'. A worker parses one file at a time anyway.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};

/// How many container parses run at once in one process.
pub const PROBE_PERMITS: usize = 2;

static RUNNING: Mutex<usize> = Mutex::new(0);
static FREED: Condvar = Condvar::new();
/// The most parses seen running at once (tests read it through [`container_parses_peak`]).
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// A held permit; dropping it frees it.
pub(crate) struct Permit(());

/// Waits for a permit. A panic while one is held still frees it (the guard drops on unwind).
pub(crate) fn permit() -> Permit {
    let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    while *running >= PROBE_PERMITS {
        running = FREED.wait(running).unwrap_or_else(PoisonError::into_inner);
    }
    *running += 1;
    PEAK.fetch_max(*running, Ordering::Relaxed);
    Permit(())
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        *running -= 1;
        drop(running);
        FREED.notify_one();
    }
}

/// The most container parses this process has run at once.
#[doc(hidden)]
pub fn container_parses_peak() -> usize {
    PEAK.load(Ordering::Relaxed)
}
