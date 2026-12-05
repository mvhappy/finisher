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

/// How long a VM's gate session check (the VideoToolbox gate's, and the AV1 decoder gate's in a
/// VM; #228) is waited for: a fixed 8 s, never scaled. The scale is for sessions that run for a
/// whole job on a starved or loaded process; a gate check is one 64 × 64 open, under a second on
/// a VM where VideoToolbox works, and a wedged VM codec service does not recover within any
/// scaled window either. Scaled, a stalled check cost every cold background worker 80 s (QoS
/// ×20) and a test worker 600 s or more (`FIN_TEST_HANG_SCALE`). 8 s is twice the gate
/// encoder's own 4 s deadline, margin for a loaded VM; timer coalescing at background QoS can
/// only stretch the wait, never cut it short. Host-neutral so it is tested on every host.
const VM_GATE_CHECK_DEADLINE: Duration = Duration::from_secs(8);

/// A VM gate check's deadline (8 s), whatever scale is registered ([`set_hang_scale_source`]).
pub fn vm_gate_check_deadline() -> Duration {
    VM_GATE_CHECK_DEADLINE
}
