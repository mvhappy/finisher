//! The runner's waits: for the next user line, for a control request, and a timed pause.

use std::time::{Duration, Instant};

use super::{Ev, Runner};

impl Runner {
    /// Takes the next user line (queued first) and starts its turn; false on EOF.
    pub(super) fn wait_user(&mut self) -> bool {
        loop {
            if self.take_queued() {
                self.start_turn();
                return true;
            }
            match self.next(None) {
                Ev::User(u) => self.pending.push_back(u),
                Ev::Eof => return false,
                _ => {}
            }
        }
    }

    /// Waits for a control request (of `subtype`); stdin's end ends the wait.
    pub(super) fn wait_control(&mut self, subtype: Option<&str>) {
        loop {
            match self.next(None) {
                Ev::Control(s) if subtype.is_none_or(|w| w == s) => return,
                Ev::Interrupted | Ev::Eof => return,
                Ev::User(u) => self.pending.push_back(u),
                _ => {}
            }
        }
    }

    /// Serves the host for `d`, queueing user lines (steers); an interrupt ends it early.
    pub(super) fn pause(&mut self, d: Duration) {
        let end = Instant::now() + d;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.next(Some(left)) {
                Ev::Timeout | Ev::Interrupted => return,
                Ev::User(u) => self.pending.push_back(u),
                _ => {}
            }
        }
    }
}
