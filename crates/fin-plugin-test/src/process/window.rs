//! Reading a process's output up to a cutoff, by the verdict-timing rule (#922):
//!
//! - **Stamps are the only event times.** An event counts for a cutoff K iff its stamp is
//!   `<= K`; the host's clock at receipt is never compared with K.
//! - **Settle, then decide.** K is acted on only once the host's clock reads past it, and only
//!   after every event stamped `<= K` has been consumed, in stream order. The reader is settled
//!   for K when an event stamped past K arrived (kept for the next window), when it finished, or
//!   when it was seen idle and the queue was then found empty.
//! - **Exit is a sampled level.** The leader counts as exited at K when any poll, the one made at
//!   the cutoff included, reported it. X, the clock right after the first such poll, only sets
//!   the exit grace G = X + [`EXIT_GRACE`]: once the exit is seen, the cutoff is `min(K, G)`, so
//!   a descendant holding the pipe cannot hold the host to K.

use std::time::{Duration, Instant};

use fin_jobs::WorkerMsg;

use super::link::{Exit, Got};
use super::{Event, PluginProcess};

/// How long output still counts after the leader's exit was first seen.
pub(crate) const EXIT_GRACE: Duration = Duration::from_millis(500);
/// How often the exit is polled while waiting for a cutoff.
const POLL: Duration = Duration::from_millis(10);
/// How long a settle waits on a busy reader between checks.
const BUSY_POLL: Duration = Duration::from_millis(1);

/// What [`PluginProcess::next_by`] found.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// An event stamped by the cutoff (`alive` skipped), with its stamp.
    Event(Event, Instant),
    /// The cutoff it acted on, settled with no event left stamped by it, and the leader's exit
    /// if any poll has seen it.
    Cutoff { at: Instant, exit: Option<Exit> },
}

/// The first instant past `k`: the host acts on a cutoff once its clock reads it.
pub(crate) fn past(k: Instant) -> Instant {
    k + Duration::from_nanos(1)
}

impl PluginProcess {
    /// The next event stamped `<= k` (or by the exit grace, once the exit is seen), in stream
    /// order; [`Step::Cutoff`] once the reader is settled for the cutoff with none left. An
    /// event stamped past it is kept for the next call. After [`Event::Eof`] or [`Event::Bad`],
    /// every call answers [`Event::Eof`] with the stamp of the end.
    pub fn next_by(&mut self, k: Instant) -> Step {
        loop {
            if let Some(at) = self.end {
                return Step::Event(Event::Eof, at);
            }
            let cut = self.cutoff(k);
            if let Some((_, at)) = &self.held {
                let at = *at;
                if at <= cut {
                    let (e, at) = self.held.take().expect("held");
                    if e == Event::Msg(WorkerMsg::Alive {}) {
                        continue;
                    }
                    if matches!(e, Event::Eof | Event::Bad(_)) {
                        self.end = Some(at);
                    }
                    return Step::Event(e, at);
                }
                // Settled by an event stamped past the cutoff.
                if self.link.now() > cut {
                    return self.decide(cut);
                }
                self.link.sleep_until(past(cut));
                continue;
            }
            let now = self.link.now();
            if now <= cut {
                if self.exit.is_none() && self.poll_exit().is_some() {
                    continue; // the cutoff may now be the grace's
                }
                let got = self.link.recv_until(past(cut).min(now + POLL));
                self.take(got);
                continue;
            }
            // Settle: the idle flag first, then the queue.
            let idle = self.link.reader_idle();
            let got = match self.link.try_recv() {
                Got::Empty if idle => return self.decide(cut),
                Got::Empty => self.link.recv_until(now + BUSY_POLL),
                got => got,
            };
            self.take(got);
        }
    }

    /// The effective cutoff for `k`: `min(k, G)` once the exit has been seen.
    fn cutoff(&self, k: Instant) -> Instant {
        self.exit.map_or(k, |(_, x)| k.min(x + EXIT_GRACE))
    }

    fn take(&mut self, got: Got) {
        match got {
            Got::Item(item) => self.held = Some(item),
            // The reader died without its last event: the output has ended now.
            Got::Gone => self.held = Some((Event::Eof, self.link.now())),
            Got::Empty => {}
        }
    }

    fn decide(&mut self, at: Instant) -> Step {
        Step::Cutoff {
            at,
            exit: self.poll_exit(),
        }
    }

    /// The leader's exit if a poll has seen it, polling once more if none has.
    pub(crate) fn poll_exit(&mut self) -> Option<Exit> {
        if self.exit.is_none()
            && let Some(e) = self.link.poll_exit()
        {
            self.exit = Some((e, self.link.now()));
        }
        self.exit.map(|(e, _)| e)
    }

    /// The exit if a poll sees it by `deadline`; `None` otherwise. The clock is read before each
    /// poll, so the poll made after the clock passed the deadline is the last one: an exit it
    /// sees is reported, and the wait stays bounded.
    pub fn wait_exit_by(&mut self, deadline: Instant) -> Option<Exit> {
        loop {
            let now = self.link.now();
            if let Some(e) = self.poll_exit() {
                return Some(e);
            }
            if now > deadline {
                return None;
            }
            self.link.sleep_until(past(deadline).min(now + POLL));
        }
    }
}
