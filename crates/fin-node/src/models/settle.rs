//! Waiting out a file's change-time tick before it is hashed (#338). A file's identity
//! (`store::FileIdentity`) is only as fine as the filesystem's change-time stamp: a same-size
//! rewrite in the tick the identity was taken keeps it equal, so a later check would skip the
//! hash (git's "racily clean" entries). Before a file is hashed, [`settle`] waits until the
//! filesystem stamps a change time newer than the file's: a write completed before then is read
//! by the hash, one after it moves the change time. The wait is measured on the filesystem's own
//! clock, with a probe file in the store's root (where models are placed by `rename`), so it
//! needs no granularity constant.
//!
//! When the probe cannot be written or stamped, or no newer stamp comes before the deadline, it
//! falls back to the wall clock: until `max(ctime, mtime) + 2 s` (FAT's granularity; mtime covers
//! a filesystem without a change time) and at least 2 s of monotonic time (a wall clock ahead of
//! the filesystem's), bounded by the same deadline. Not covered (8C Decision
//! 10's residual): a write still in flight during the check, or a handle held open across it, by
//! a writer with `finisherd`'s rights; and once the deadline has passed (a change time in the
//! future, or an earlier file using the budget), a file is hashed and recorded without settling.
//!
//! napi-free (the tests include it by path).

// The model store's own directory under server data, never a library path.
#![allow(clippy::disallowed_methods)]

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long one verification waits at most, all its files together.
pub const SETTLE_CAP: Duration = Duration::from_secs(3);

/// The probe's name prefix: `.tmp-` so that the store's start-up sweep removes a leftover.
pub const PROBE_PREFIX: &str = ".tmp-settle-";

/// The fallback's margin: the coarsest timestamp granularity in use (FAT, exFAT).
const FALLBACK: Duration = Duration::from_secs(2);

static PROBES: AtomicU64 = AtomicU64::new(0);

/// The clocks [`settle_with`] reads: monotonic and wall time, and its sleep (tests inject them).
pub trait Clock {
    /// Monotonic time, as a duration since any fixed point.
    fn mono(&mut self) -> Duration;
    /// Wall time in ns since 1970 (the unit of `FileIdentity`'s times on every OS).
    fn wall_ns(&mut self) -> i64;
    fn sleep(&mut self, d: Duration);
}

/// The process's own clocks.
pub struct RealClock;

impl Clock for RealClock {
    fn mono(&mut self) -> Duration {
        static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        EPOCH.get_or_init(Instant::now).elapsed()
    }
    fn wall_ns(&mut self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
    }
    fn sleep(&mut self, d: Duration) {
        std::thread::sleep(d);
    }
}

/// Blocks until a file written in `root` gets a change time later than `ctime_ns`, else (see the
/// module docs) until the wall clock's fallback, or `deadline` ([`RealClock::mono`]); `true`
/// when the filesystem's own stamp passed. The probe is removed either way. Its name is the pid
/// and a per-process counter; a probe another store instance swept is written again on the next
/// poll. A missing change time (0) goes to the fallback at once.
pub fn settle(root: &Path, ctime_ns: i64, mtime_ns: i64, deadline: Duration) -> bool {
    let n = PROBES.fetch_add(1, Ordering::Relaxed);
    let name = format!("{PROBE_PREFIX}{}-{n}", std::process::id());
    let probe = root.join(&name);
    let mut stamp = || {
        fs::write(&probe, b"settle").ok()?;
        let c = super::store::identity(&name, &probe).ok()?.ctime_ns;
        (c > 0).then_some(c)
    };
    let seen = settle_with(ctime_ns, mtime_ns, deadline, &mut stamp, &mut RealClock);
    let _ = fs::remove_file(&probe);
    seen
}

/// [`settle`] over `stamp` (a fresh change time from the filesystem, `None` when it cannot give
/// one) and `clock`: the unit under test.
pub fn settle_with(
    ctime_ns: i64,
    mtime_ns: i64,
    deadline: Duration,
    stamp: &mut dyn FnMut() -> Option<i64>,
    clock: &mut dyn Clock,
) -> bool {
    let left = |clock: &mut dyn Clock| deadline.saturating_sub(clock.mono());
    if ctime_ns > 0 {
        while !left(clock).is_zero() {
            match stamp() {
                Some(c) if c > ctime_ns => return true,
                Some(_) => {}
                None => break,
            }
            let d = left(clock).min(Duration::from_millis(1));
            clock.sleep(d);
        }
    }
    // The wall clock past the file's times, and the margin on the monotonic clock too: a wall
    // clock ahead of the filesystem's would otherwise end the wait before its tick passed.
    let until = ctime_ns
        .max(mtime_ns)
        .saturating_add(FALLBACK.as_nanos() as i64);
    let margin = clock.mono() + FALLBACK;
    while (clock.wall_ns() < until || clock.mono() < margin) && !left(clock).is_zero() {
        let d = left(clock).min(Duration::from_millis(5));
        clock.sleep(d);
    }
    false
}
