//! At most [`PROBE_PERMITS`] container parses at once in one process (readiness audit
//! MEDIAIO-2): a parse expands the sample tables of the tracks it reads, so every caller in
//! `finisherd` (`asset.probe`, render facts, a matte's table) waits for a permit instead of
//! adding its tables to the others'. A worker parses one file at a time anyway.
//!
//! The wait is bounded (audit-p review S3): the callers run on libuv's small thread pool, so a
//! waiter gives up after [`PERMIT_WAIT`] with a retryable `MEDIA_BUSY` instead of holding a pool
//! thread for as long as the permits stay taken.
//!
//! A holder stalled in I/O lets go of its permit (#218, readiness audit NODE-10): a permit held
//! past [`PERMIT_HOLD`] (far past the longest legitimate parse) no longer counts against
//! [`PROBE_PERMITS`], so a dead mount under one parse does not stop every other file's. Its read
//! cannot be cancelled, so it still holds its thread and its tables: at most [`STALLED_PERMITS`]
//! holders are let go this way (a bound on the extra tables in memory); past it, waiters wait as
//! before. A stalled holder that returns frees its place. `finisherd` cuts the call itself at its
//! own deadline (`media/original-fs.ts`), counting the thread as taken until it returns.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fin_core::CoreError;
use serde_json::json;

/// How many container parses run at once in one process.
pub const PROBE_PERMITS: usize = 2;

/// How long a parse waits for a permit before `MEDIA_BUSY`. A permit is held for one parse: a
/// few ms for a typical file, tens of ms for an hour of 60 fps tables, a few seconds for the
/// largest tables the container accepts; queued behind the few callers libuv's pool runs at
/// once, a legitimate wait stays well under it (6 concurrent long parses waited 60–90 ms at
/// worst). Waiting longer means a holder is stuck in I/O. It matches `fin`'s 30 s call
/// timeout, so a caller sees `MEDIA_BUSY` rather than a timeout with no cause.
pub const PERMIT_WAIT: Duration = Duration::from_secs(30);

/// How long a permit counts against [`PROBE_PERMITS`] (#218): past it, its holder is taken as
/// stalled in I/O. Several times the largest tables' parse (a few seconds); `finisherd`'s deadline
/// on a probe (`media/original-fs.ts`, `PROBE_DEADLINE_MS`) is this plus [`PERMIT_WAIT`].
pub const PERMIT_HOLD: Duration = Duration::from_secs(15);

/// The most holders past [`PERMIT_HOLD`] let go of their permit at once (#218).
pub const STALLED_PERMITS: usize = 2;

struct Holders {
    next: u64,
    /// Each held permit: its id and when it was taken.
    held: Vec<(u64, Instant)>,
}

static HOLDERS: Mutex<Holders> = Mutex::new(Holders {
    next: 0,
    held: Vec::new(),
});
static FREED: Condvar = Condvar::new();
/// The most parses seen counting at once (tests read it through [`container_parses_peak`]).
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// [`PERMIT_WAIT`] in ms, lowered by tests ([`set_permit_wait_for_test`]).
static WAIT_MS: AtomicU64 = AtomicU64::new(PERMIT_WAIT.as_millis() as u64);
/// [`PERMIT_HOLD`] in ms, lowered by tests ([`set_permit_hold_for_test`]).
static HOLD_MS: AtomicU64 = AtomicU64::new(PERMIT_HOLD.as_millis() as u64);

fn holders() -> MutexGuard<'static, Holders> {
    HOLDERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A held permit; dropping it frees it.
pub(crate) struct Permit(u64);

/// Waits for a permit, at most the permit wait; then `MEDIA_BUSY`. A panic while one is held
/// still frees it (the guard drops on unwind).
pub(crate) fn permit() -> Result<Permit, CoreError> {
    let wait = Duration::from_millis(WAIT_MS.load(Ordering::Relaxed));
    let hold = Duration::from_millis(HOLD_MS.load(Ordering::Relaxed));
    let end = Instant::now() + wait;
    let mut h = holders();
    loop {
        let now = Instant::now();
        let counting = h
            .held
            .iter()
            .filter(|(_, at)| now.duration_since(*at) < hold)
            .count();
        let all = h.held.len();
        if counting < PROBE_PERMITS && all < PROBE_PERMITS + STALLED_PERMITS {
            let id = h.next;
            h.next += 1;
            h.held.push((id, now));
            PEAK.fetch_max(counting + 1, Ordering::Relaxed);
            return Ok(Permit(id));
        }
        if now >= end {
            return Err(busy(wait, all - counting));
        }
        // Woken by a freed permit, else when the next holder passes the hold (while a stalled
        // one may still be let go), else at the end of the wait.
        let mut until = end;
        if all < PROBE_PERMITS + STALLED_PERMITS
            && let Some(t) = h
                .held
                .iter()
                .map(|(_, at)| *at + hold)
                .filter(|t| *t > now)
                .min()
        {
            until = until.min(t);
        }
        h = FREED
            .wait_timeout(h, until.saturating_duration_since(now))
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

fn busy(wait: Duration, stalled: usize) -> CoreError {
    CoreError::new(
        "MEDIA_BUSY",
        format!(
            "the server is reading other media files: no parse slot freed in {} s",
            wait.as_secs_f64()
        ),
    )
    .with_details(json!({ "permits": PROBE_PERMITS, "waitedMs": wait.as_millis() as u64, "stalled": stalled }))
    .with_fix(
        "try again in a moment; if it keeps happening, a media volume may be stalled (check \
         network shares and removable drives)",
    )
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut h = holders();
        h.held.retain(|(id, _)| *id != self.0);
        drop(h);
        FREED.notify_all();
    }
}

/// The most container parses this process has run at once.
#[doc(hidden)]
pub fn container_parses_peak() -> usize {
    PEAK.load(Ordering::Relaxed)
}

/// Sets how long a parse waits for a permit (tests: a short wait).
#[doc(hidden)]
pub fn set_permit_wait_for_test(wait: Duration) {
    WAIT_MS.store(wait.as_millis() as u64, Ordering::Relaxed);
}

/// Sets how long a permit counts before its holder is taken as stalled (tests: a short hold).
#[doc(hidden)]
pub fn set_permit_hold_for_test(hold: Duration) {
    HOLD_MS.store(hold.as_millis() as u64, Ordering::Relaxed);
}

/// A permit a test holds, as a stalled parse would.
#[doc(hidden)]
pub struct HeldPermit {
    _permit: Permit,
}

/// Takes a permit for a test (waiting as a parse does).
#[doc(hidden)]
pub fn hold_permit_for_test() -> Result<HeldPermit, CoreError> {
    permit().map(|p| HeldPermit { _permit: p })
}
