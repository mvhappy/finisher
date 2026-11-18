//! `ENGINE_BUSY` on read-only calls (readiness audit NODE-3 review; owner decision D4): a short
//! engine call answers `ENGINE_BUSY` at once while a long call (verify, rebuild, compact,
//! takeover, recover) has the project, and the caller retries. `fin` retries the calls listed in
//! [`READ_ONLY_RPCS`] a few times within about a second, as finisherd's own readers do
//! (`apps/finisherd/src/busy-retry.ts`, the same waits); a write is never retried here: its
//! `ENGINE_BUSY` is the answer (exit 5), and the agent retries with its idempotency key.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

use fin_core::CoreError;

/// RPCs that only read a project's engine: retried on `ENGINE_BUSY`.
pub const READ_ONLY_RPCS: &[&str] = &[
    "snapshot.get",
    "tx.get",
    "branch.list",
    "history.log",
    "project.status",
    "fonts.status",
    "fonts.plan",
    "eval.frame",
    "eval.audio",
];

/// The waits before each retry, in ms, each jittered to 50–150 %: three retries, at most
/// 1.5 × 485 ms ≈ 0.73 s of waiting in all. A long call runs for seconds or more, so these cover
/// only the short windows (a call landing as a long call gives the store back, a takeover's
/// swap); the jitter keeps callers that met the same long call apart.
pub const BUSY_RETRY_DELAYS_MS: &[u64] = &[50, 125, 310];

/// `call()`, tried again after each `ENGINE_BUSY` when `tag` is read-only.
pub fn retry_busy<T>(
    tag: &str,
    call: impl FnMut() -> Result<T, CoreError>,
) -> Result<T, CoreError> {
    retry_busy_with(tag, call, std::thread::sleep)
}

fn retry_busy_with<T>(
    tag: &str,
    mut call: impl FnMut() -> Result<T, CoreError>,
    mut sleep: impl FnMut(Duration),
) -> Result<T, CoreError> {
    let read_only = READ_ONLY_RPCS.contains(&tag);
    let mut delays = BUSY_RETRY_DELAYS_MS.iter();
    loop {
        match call() {
            Err(e) if read_only && e.code == "ENGINE_BUSY" => match delays.next() {
                Some(ms) => sleep(jittered(*ms)),
                None => return Err(e),
            },
            other => return other,
        }
    }
}

/// `ms`, scaled by a random factor in 50–150 %.
fn jittered(ms: u64) -> Duration {
    let mut h = RandomState::new().build_hasher();
    h.write_u64(ms);
    let permille = 500 + h.finish() % 1001;
    Duration::from_millis(ms * permille / 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A call that answers `code` for its first `n` tries, then `ok`; the waits it was given.
    fn run(
        tag: &str,
        n: usize,
        code: &'static str,
    ) -> (Result<&'static str, CoreError>, usize, Vec<Duration>) {
        let mut calls = 0;
        let mut waits = vec![];
        let out = retry_busy_with(
            tag,
            || {
                calls += 1;
                if calls <= n {
                    Err(CoreError::new(code, "busy"))
                } else {
                    Ok("ok")
                }
            },
            |d| waits.push(d),
        );
        (out, calls, waits)
    }

    #[test]
    fn a_read_answered_engine_busy_once_is_tried_again() {
        let (out, calls, waits) = run("snapshot.get", 1, "ENGINE_BUSY");
        assert_eq!(out.unwrap(), "ok");
        assert_eq!(calls, 2);
        assert!(waits[0] >= Duration::from_millis(25) && waits[0] <= Duration::from_millis(75));
    }

    #[test]
    fn retries_are_bounded_within_a_second() {
        let (out, calls, waits) = run("history.log", 99, "ENGINE_BUSY");
        assert_eq!(out.unwrap_err().code, "ENGINE_BUSY");
        assert_eq!(calls, BUSY_RETRY_DELAYS_MS.len() + 1);
        assert!(waits.iter().sum::<Duration>() < Duration::from_secs(1));
    }

    #[test]
    fn writes_and_other_errors_are_not_retried() {
        let (out, calls, _) = run("tx.commit", 1, "ENGINE_BUSY");
        assert_eq!(out.unwrap_err().code, "ENGINE_BUSY");
        assert_eq!(calls, 1);
        let (out, calls, _) = run("snapshot.get", 1, "ENGINE_CLOSED");
        assert_eq!(out.unwrap_err().code, "ENGINE_CLOSED");
        assert_eq!(calls, 1);
    }
}
