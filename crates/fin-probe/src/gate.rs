//! At most [`PROBE_PERMITS`] container parses at once in one process (readiness audit
//! MEDIAIO-2): a parse expands the sample tables of the tracks it reads, so every caller in
//! `finisherd` (`asset.probe`, render facts, a matte's table) waits for a permit instead of
//! adding its tables to the others'. A worker parses one file at a time anyway.
//!
//! The wait is bounded (audit-p review S3): the callers run on libuv's small thread pool, so a
//! waiter gives up after [`PERMIT_WAIT`] with a retryable `MEDIA_BUSY` instead of holding a pool
//! thread for as long as the permits stay taken. A holder still keeps its permit for as long
//! as its own reads take: a stalled mount can hold one until its I/O returns (the shared
//! limiter with deadlines, readiness audit NODE-3, is the real fix).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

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

static RUNNING: Mutex<usize> = Mutex::new(0);
static FREED: Condvar = Condvar::new();
/// The most parses seen running at once (tests read it through [`container_parses_peak`]).
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// [`PERMIT_WAIT`] in ms, lowered by tests ([`set_permit_wait_for_test`]).
static WAIT_MS: AtomicU64 = AtomicU64::new(PERMIT_WAIT.as_millis() as u64);

/// A held permit; dropping it frees it.
pub(crate) struct Permit(());

/// Waits for a permit, at most the permit wait; then `MEDIA_BUSY`. A panic while one is held
/// still frees it (the guard drops on unwind).
pub(crate) fn permit() -> Result<Permit, CoreError> {
    let wait = Duration::from_millis(WAIT_MS.load(Ordering::Relaxed));
    let running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut running, _) = FREED
        .wait_timeout_while(running, wait, |r| *r >= PROBE_PERMITS)
        .unwrap_or_else(PoisonError::into_inner);
    if *running >= PROBE_PERMITS {
        return Err(busy(wait));
    }
    *running += 1;
    PEAK.fetch_max(*running, Ordering::Relaxed);
    Ok(Permit(()))
}

fn busy(wait: Duration) -> CoreError {
    CoreError::new(
        "MEDIA_BUSY",
        format!(
            "the server is reading other media files: no parse slot freed in {} s",
            wait.as_secs_f64()
        ),
    )
    .with_details(json!({ "permits": PROBE_PERMITS, "waitedMs": wait.as_millis() as u64 }))
    .with_fix(
        "try again in a moment; if it keeps happening, a media volume may be stalled (check \
         network shares and removable drives)",
    )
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

/// Sets how long a parse waits for a permit (tests: a short wait).
#[doc(hidden)]
pub fn set_permit_wait_for_test(wait: Duration) {
    WAIT_MS.store(wait.as_millis() as u64, Ordering::Relaxed);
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
