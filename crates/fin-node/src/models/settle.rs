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
//! a filesystem without a change time), bounded by the same deadline. Not covered (8C Decision
//! 10's residual): a write still in flight during the check, or a handle held open across it, by
//! a writer with `finisherd`'s rights; a change time further in the future than the deadline.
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

/// Blocks until a file written in `root` gets a change time later than `ctime_ns`, else (see the
/// module docs) until the wall clock's fallback; `true` when the filesystem's own stamp passed.
/// The probe is removed either way. Its name is the pid and a per-process counter; a probe
/// another store instance swept is written again on the next poll.
pub fn settle(root: &Path, ctime_ns: i64, mtime_ns: i64, deadline: Instant) -> bool {
    let n = PROBES.fetch_add(1, Ordering::Relaxed);
    let name = format!("{PROBE_PREFIX}{}-{n}", std::process::id());
    let probe = root.join(&name);
    let mut stamp = || {
        fs::write(&probe, b"settle").ok()?;
        super::store::identity(&name, &probe)
            .ok()
            .map(|i| i.ctime_ns)
    };
    let seen = settle_with(ctime_ns, mtime_ns, deadline, &mut stamp);
    let _ = fs::remove_file(&probe);
    seen
}

/// [`settle`] over `stamp` (a fresh change time from the filesystem, `None` when it cannot give
/// one): the unit under test.
pub fn settle_with(
    ctime_ns: i64,
    mtime_ns: i64,
    deadline: Instant,
    stamp: &mut dyn FnMut() -> Option<i64>,
) -> bool {
    loop {
        match stamp() {
            Some(c) if c > ctime_ns => return true,
            Some(_) => {}
            None => break,
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let until = ctime_ns
        .max(mtime_ns)
        .saturating_add(FALLBACK.as_nanos() as i64);
    while wall_ns() < until && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn wall_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
}
