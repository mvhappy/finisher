//! Which sessions `ENCODER_HUNG`'s clock watches (#1016). Not a test fixture that only
//! software encoders can make ([`EncodePurpose::TestFixture`] with no hardware candidate): the
//! watchdog is there for encoders whose driver or service can stop answering, and on a software
//! encoder a call past the deadline only means the host starved it (a cold start after a
//! rebuild, a loaded test run). Such a session waits on its encoder's calls ([`UNWATCHED`]);
//! the frame bound ([`HUNG_FRAMES`](super::HUNG_FRAMES)) still holds, and one that never ends
//! is left to the test runner. The choice is made once for the session's candidates, so a
//! fixture with a hardware candidate keeps the clock on every encoder it falls back to.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use fin_media::backend::EncodePurpose;

use crate::config::EncoderConfig;
use crate::registry::EncoderBackend;

/// The deadline of a session that is not watched: no clock reaches it.
pub(crate) const UNWATCHED: Duration = Duration::MAX;

/// `ENCODER_HUNG`'s deadline for a session over `candidates`: [`UNWATCHED`] for a test fixture
/// that only software encoders can make, else the config's.
pub(crate) fn session_deadline(
    cfg: &EncoderConfig,
    candidates: &VecDeque<Arc<dyn EncoderBackend>>,
) -> Duration {
    if cfg.purpose == EncodePurpose::TestFixture && candidates.iter().all(|c| !c.hw()) {
        UNWATCHED
    } else {
        cfg.hang_deadline()
    }
}

/// Waits until `rx` disconnects, at most `deadline` (already scaled); an unwatched one waits
/// until it does.
pub(crate) fn until_disconnected<T>(rx: &Receiver<T>, deadline: Duration) {
    let Some(until) = Instant::now().checked_add(deadline) else {
        while rx.recv().is_ok() {}
        return;
    };
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if rx.recv_timeout(left).is_err() {
            return;
        }
    }
}
