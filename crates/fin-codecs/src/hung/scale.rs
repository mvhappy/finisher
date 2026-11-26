//! `ENCODER_HUNG`'s deadline scales with the process's QoS class (spec 5 §6.2, Gitea #84). The
//! class lives in `fin_jobs::qos`, which this crate does not depend on: a process that runs
//! jobs registers its scale here (`fin-workers`), and every check reads it, so a promotion to
//! utility shortens the deadline of a session already running. Unregistered, the scale is 1.

use std::sync::OnceLock;
use std::time::Duration;

static SOURCE: OnceLock<fn() -> u32> = OnceLock::new();

/// Registers where the scale comes from (once per process; a later call is ignored).
pub fn set_hang_scale_source(source: fn() -> u32) {
    let _ = SOURCE.set(source);
}

/// The multiplier now (at least 1).
pub fn hang_scale() -> u32 {
    SOURCE.get().map_or(1, |f| f().max(1))
}

/// `base` (an [`EncoderConfig::hang_deadline`](crate::EncoderConfig::hang_deadline)) as it
/// applies now.
pub fn scaled_hang_deadline(base: Duration) -> Duration {
    base.saturating_mul(hang_scale())
}
