//! Waiting out a file's change-time tick before it is hashed (#338). A file's identity
//! (`store::FileIdentity`) is only as fine as the filesystem's change-time stamp: a same-size
//! rewrite in the tick the identity was taken keeps it equal, so a later check would skip the
//! hash (git's "racily clean" entries). Before a file is hashed, [`settle`] waits until the
//! filesystem stamps a change time newer than the file's: a change before then is read by the
//! hash, a change after it moves the change time. The wait is measured on the filesystem's own
//! clock, with a probe file in the store's root, so it needs no granularity constant.
//!
//! napi-free (the tests include it by path).

// The model store's own directory under server data, never a library path.
#![allow(clippy::disallowed_methods)]

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long [`settle`] waits at most: past it, a change time in the future (a clock step) or a
/// filesystem without one does not block a check, which then proceeds as before.
pub const SETTLE_CAP: Duration = Duration::from_secs(3);

/// The probe's name prefix: `.tmp-` so that the store's start-up sweep removes a leftover.
pub const PROBE_PREFIX: &str = ".tmp-settle-";

static PROBES: AtomicU64 = AtomicU64::new(0);

/// Blocks until a file written in `root` gets a change time later than `ctime_ns`, or `cap`
/// passed; `true` when it saw one. The probe is removed either way.
pub fn settle(root: &Path, ctime_ns: i64, cap: Duration) -> bool {
    let n = PROBES.fetch_add(1, Ordering::Relaxed);
    let name = format!("{PROBE_PREFIX}{}-{n}", std::process::id());
    let probe = root.join(&name);
    let deadline = Instant::now() + cap;
    let mut seen = false;
    while fs::write(&probe, b"settle").is_ok() {
        if super::store::identity(&name, &probe).is_ok_and(|i| i.ctime_ns > ctime_ns) {
            seen = true;
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let _ = fs::remove_file(&probe);
    seen
}
