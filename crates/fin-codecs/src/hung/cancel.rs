//! A session's cancel token ([`EncoderSession::with_cancel`](super::EncoderSession::with_cancel),
//! 6E plan Task 11): waits on the encoder in short slices that look at the token.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use fin_core::CoreError;

use super::scale::scaled_hang_deadline;

/// How often a session waiting on an encoder looks at its cancel token and its deadline.
const CANCEL_POLL: Duration = Duration::from_millis(10);

/// `JOB_CANCELLED`: the session's cancel token was set while it waited.
pub(crate) fn cancelled() -> CoreError {
    CoreError::new("JOB_CANCELLED", "the job was cancelled")
}

pub(crate) fn is_set(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|c| c.load(Ordering::SeqCst))
}

/// Waits up to `deadline` (the base: scaled at each slice, so a promotion applies at once) for
/// `rx`, in slices that look at `cancel`. A deadline no clock reaches
/// ([`UNWATCHED`](super::deadline::UNWATCHED)) waits for `rx` or `cancel` alone.
pub(crate) fn wait<T>(
    rx: &Receiver<T>,
    deadline: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<T, Option<RecvTimeoutError>> {
    let from = Instant::now();
    loop {
        if is_set(cancel) {
            return Err(None);
        }
        let left = from
            .checked_add(scaled_hang_deadline(deadline))
            .map_or(Duration::MAX, |end| {
                end.saturating_duration_since(Instant::now())
            });
        match rx.recv_timeout(left.min(CANCEL_POLL)) {
            Err(RecvTimeoutError::Timeout) if !left.is_zero() => {}
            r => return r.map_err(Some),
        }
    }
}
