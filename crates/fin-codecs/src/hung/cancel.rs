//! A session's cancel token ([`EncoderSession::with_cancel`](super::EncoderSession::with_cancel),
//! 6E plan Task 11): waits on the encoder in short slices that look at the token.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use fin_core::CoreError;

/// How often a session waiting on an encoder looks at its cancel token.
const CANCEL_POLL: Duration = Duration::from_millis(10);

/// `JOB_CANCELLED`: the session's cancel token was set while it waited.
pub(crate) fn cancelled() -> CoreError {
    CoreError::new("JOB_CANCELLED", "the job was cancelled")
}

pub(crate) fn is_set(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|c| c.load(Ordering::SeqCst))
}

/// Waits up to `deadline` for `rx`, in slices that look at `cancel` (one wait without it).
pub(crate) fn wait<T>(
    rx: &Receiver<T>,
    deadline: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<T, Option<RecvTimeoutError>> {
    let Some(c) = cancel else {
        return rx.recv_timeout(deadline).map_err(Some);
    };
    let until = Instant::now() + deadline;
    loop {
        if c.load(Ordering::SeqCst) {
            return Err(None);
        }
        let left = until.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left.min(CANCEL_POLL)) {
            Err(RecvTimeoutError::Timeout) if !left.is_zero() => {}
            r => return r.map_err(Some),
        }
    }
}
