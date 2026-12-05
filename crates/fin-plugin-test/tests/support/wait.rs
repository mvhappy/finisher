//! The one condition wait of this crate's real-process tests: another process's state (a pid file
//! appearing, a grandchild dying, a file that stopped growing) has no event to wait on, so it is
//! polled here and nowhere else.

use std::time::{Duration, Instant};

/// How often [`wait_for`] checks its condition.
const POLL: Duration = Duration::from_millis(25);

/// Checks `cond` until it holds or `max` passes: `true` when it held. `max` is a cap for a
/// regression to fail on, not a pace, so callers give it generous room (10 s or more).
pub fn wait_for(what: &str, max: Duration, mut cond: impl FnMut() -> bool) -> bool {
    // wall-clock: the one floor of this crate's condition waits; the OS offers no event for another process's state
    let until = Instant::now() + max;
    loop {
        if cond() {
            return true;
        }
        if Instant::now() >= until {
            eprintln!("gave up waiting for {what} after {max:?}");
            return false;
        }
        // wall-clock: the one floor of this crate's condition waits; the OS offers no event for another process's state
        std::thread::sleep(POLL);
    }
}
