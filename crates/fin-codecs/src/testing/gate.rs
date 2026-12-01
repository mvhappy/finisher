//! A gate a test shares with a fake encoder ([`super::fake::FakeEncoderBackend::gated`]): the
//! test waits on a condition (frame `n` has entered `send`) instead of a timer, and opens the
//! gate a [`super::fake::EncodeBehaviour::GateAt`] frame waits behind.

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// How long a wait may last before the test fails instead of hanging (a guard against a run
/// that never reaches the awaited state, not a timing the test depends on).
const GUARD: Duration = Duration::from_secs(120);

#[derive(Default)]
struct State {
    /// Frames whose `send` has been entered, all told.
    entered: u32,
    open: bool,
}

#[derive(Default)]
pub struct Gate {
    state: Mutex<State>,
    cv: Condvar,
}

impl Gate {
    pub fn new() -> Gate {
        Gate::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The encoder: frame `n` (0-based) has entered `send`.
    pub(super) fn enter(&self, n: u32) {
        let mut s = self.lock();
        s.entered = s.entered.max(n + 1);
        self.cv.notify_all();
    }

    /// The encoder: blocks until [`Self::open`].
    pub(super) fn wait_open(&self) {
        let mut s = self.lock();
        while !s.open {
            let (g, t) = self
                .cv
                .wait_timeout(s, GUARD)
                .unwrap_or_else(|e| e.into_inner());
            s = g;
            assert!(s.open || !t.timed_out(), "the gate was never opened");
        }
    }

    /// The test: blocks until frame `n` (0-based) has entered `send`.
    pub fn wait_entered(&self, n: u32) {
        let mut s = self.lock();
        while s.entered <= n {
            let (g, t) = self
                .cv
                .wait_timeout(s, GUARD)
                .unwrap_or_else(|e| e.into_inner());
            s = g;
            assert!(
                s.entered > n || !t.timed_out(),
                "frame {n} never reached the encoder"
            );
        }
    }

    /// The test: lets the frames waiting behind the gate through (for good).
    pub fn open(&self) {
        self.lock().open = true;
        self.cv.notify_all();
    }
}
