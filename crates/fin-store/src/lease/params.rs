//! The lease's timing ([`Params`], spec §3.5 table).

use std::sync::Arc;
use std::time::Duration;

use super::{MonoClock, SystemClock};
use crate::storage_kind::StorageKind;

/// Lease timing. [`Params::for_kind`] gives the spec's values.
#[derive(Debug, Clone)]
pub struct Params {
    pub ttl: Duration,
    pub heartbeat: Duration,
    /// Server time since the holder's last stamp after which it looks stopped.
    pub stale_after: Duration,
    /// The second stale probe comes at least this long (monotonic) after the first.
    pub confirm_gap: Duration,
    /// A probe slower than this does not count towards staleness (2.5 s, TTL/4 on local and
    /// network storage).
    pub max_rtt: Duration,
    /// The holder self-fences this long (monotonic) after its last successful heartbeat
    /// (2×TTL).
    pub self_fence: Duration,
    /// Staleness is confirmed only once the record has also been seen unchanged this long by
    /// the observer's own monotonic clock (self-fence + heartbeat). A holder that is running
    /// rewrites its record within that time or has already fenced itself, so it is never
    /// taken over, whatever either clock says.
    pub min_unchanged: Duration,
    /// Whether a confirmed-stale lease is taken over without asking (not on sync folders).
    pub auto_takeover: bool,
    pub clock: Arc<dyn MonoClock>,
    /// How often the heartbeat thread looks at the clock.
    pub poll: Duration,
    /// A branch lease with no activity this long is released (spec 4 §4.9.3 "Idle release"):
    /// 6 beats (30 s) on local and network storage, 10 beats (10 min) on a sync folder, where
    /// every release and re-acquisition is an upload to every device.
    pub idle_after: Duration,
}

impl Params {
    /// The spec's values (§3.5 table). On a sync folder the lease is advisory (a takeover
    /// always needs confirmation) and every write is a provider upload, so the holder beats
    /// once a minute (SYNC-8), and the rest is scaled to keep the invariants: the self-fence
    /// (2×TTL) leaves room for a failed beat's retries, staleness (`stale_after`) only after
    /// the holder fenced itself, and `min_unchanged` = self-fence + heartbeat. A probe's round
    /// trip still counts only up to 2.5 s.
    pub fn for_kind(kind: StorageKind) -> Params {
        let (ttl, heartbeat, stale_after) = if kind.is_sync() {
            (
                Duration::from_secs(120),
                Duration::from_secs(60),
                Duration::from_secs(300),
            )
        } else {
            (
                Duration::from_secs(10),
                Duration::from_secs(5),
                Duration::from_secs(45),
            )
        };
        Params {
            ttl,
            heartbeat,
            stale_after,
            confirm_gap: Duration::from_secs(5),
            max_rtt: Duration::from_millis(2500),
            self_fence: ttl * 2,
            min_unchanged: ttl * 2 + heartbeat,
            auto_takeover: !kind.is_sync(),
            clock: Arc::new(SystemClock),
            poll: Duration::from_millis(250),
            idle_after: heartbeat * if kind.is_sync() { 10 } else { 6 },
        }
    }
}
