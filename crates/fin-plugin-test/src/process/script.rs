//! A scripted [`Link`] for seam tests: stamped events that reach the queue at scripted host
//! times, a reader busy from each event's read to its queueing (and in scripted spans), an exit
//! visible to polls from a scripted time, writes that can take scripted time or fail, and a
//! clock that moves only when the host waits (or a scripted write takes time). No
//! test using it sleeps; a host that would wait past the script's horizon panics instead of
//! hanging.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_jobs::WorkerMsg;

use super::link::{Exit, Got, Link};
use super::{Event, PluginProcess, Sent};

struct Arrival {
    stamp: Instant,
    queued: Instant,
    event: Event,
}

/// What the host did, for the test to check.
#[derive(Debug, Default)]
pub(crate) struct Log {
    /// Every line the host wrote, with its clock when it wrote it.
    pub sent: Vec<(Instant, String)>,
    /// Every exit poll, by the host's clock.
    pub polls: Vec<Instant>,
    /// The host's clock when the script was last asked anything.
    pub now: Option<Instant>,
    /// Every kill, by the host's clock.
    pub kills: Vec<Instant>,
}

impl Log {
    /// When the host queued its `cancel`, if it did.
    pub fn cancelled(&self) -> Option<Instant> {
        self.sent
            .iter()
            .find(|(_, l)| l.contains(r#""t":"cancel""#))
            .map(|(t, _)| *t)
    }
}

/// How a scripted write ends: the clock it returns at (`None`: its deadline) and its outcome.
struct WriteRule {
    contains: String,
    at: Option<Instant>,
    sent: Sent,
}

pub(crate) struct Script {
    now: Instant,
    horizon: Instant,
    events: VecDeque<Arrival>,
    busy: Vec<(Instant, Instant)>,
    exit: Option<(Instant, Exit)>,
    writes: Vec<WriteRule>,
    log: Arc<Mutex<Log>>,
}

impl Script {
    /// A script whose clock starts at `t0`.
    pub fn new(t0: Instant) -> Script {
        Script {
            now: t0,
            horizon: t0 + Duration::from_secs(3600),
            events: VecDeque::new(),
            busy: Vec::new(),
            exit: None,
            writes: Vec::new(),
            log: Arc::default(),
        }
    }

    /// An event read (stamped) at `stamp` and queued at `queued` (`>= stamp`); events are
    /// queued in the order given.
    pub fn event(mut self, stamp: Instant, queued: Instant, event: Event) -> Script {
        assert!(queued >= stamp, "an event is queued after its read");
        self.events.push_back(Arrival {
            stamp,
            queued,
            event,
        });
        self
    }

    /// An event queued as soon as it was read.
    pub fn at(self, stamp: Instant, event: Event) -> Script {
        self.event(stamp, stamp, event)
    }

    /// A message read and queued at `stamp`.
    pub fn msg(self, stamp: Instant, msg: WorkerMsg) -> Script {
        self.at(stamp, Event::Msg(msg))
    }

    /// The reader busy (between a read returning and its next) in `[from, to)`.
    pub fn busy(mut self, from: Instant, to: Instant) -> Script {
        self.busy.push((from, to));
        self
    }

    /// The leader's exit, visible to polls from `at`.
    pub fn exit(mut self, at: Instant, code: i32) -> Script {
        self.exit = Some((at, Exit { code: Some(code) }));
        self
    }

    /// The first write of a line containing `contains` returns `sent` with the clock at `at`
    /// (`None`: the write's deadline); only a line sent [`Sent::Ok`] is logged. Other writes are
    /// queued at once.
    pub fn on_write(mut self, contains: &str, at: Option<Instant>, sent: Sent) -> Script {
        self.writes.push(WriteRule {
            contains: contains.into(),
            at,
            sent,
        });
        self
    }

    /// The process, and the log of what its host does.
    pub fn process(self, warm: bool) -> (PluginProcess, Arc<Mutex<Log>>) {
        let log = Arc::clone(&self.log);
        (PluginProcess::from_link(Box::new(self), warm), log)
    }

    fn advance(&mut self, t: Instant) {
        self.now = self.now.max(t);
        assert!(self.now < self.horizon, "the host waited past the script");
        self.log.lock().unwrap().now = Some(self.now);
    }

    fn pop_queued(&mut self) -> Got {
        match self.events.front() {
            Some(a) if a.queued <= self.now => {
                let a = self.events.pop_front().expect("front");
                Got::Item((a.event, a.stamp))
            }
            _ => Got::Empty,
        }
    }
}

impl Link for Script {
    fn now(&self) -> Instant {
        self.now
    }

    fn sleep_until(&mut self, t: Instant) {
        self.advance(t);
    }

    fn recv_until(&mut self, until: Instant) -> Got {
        match self.events.front() {
            Some(a) if a.queued <= until => {
                let q = a.queued;
                self.advance(q);
                self.pop_queued()
            }
            _ => {
                self.advance(until);
                Got::Empty
            }
        }
    }

    fn try_recv(&mut self) -> Got {
        self.pop_queued()
    }

    fn reader_idle(&self) -> bool {
        let now = self.now;
        let in_span = |&(a, b): &(Instant, Instant)| a <= now && now < b;
        !self.busy.iter().any(in_span) && !self.events.iter().any(|a| in_span(&(a.stamp, a.queued)))
    }

    fn poll_exit(&mut self) -> Option<Exit> {
        self.log.lock().unwrap().polls.push(self.now);
        self.exit.filter(|(at, _)| *at <= self.now).map(|(_, e)| e)
    }

    fn write(&mut self, line: Vec<u8>, deadline: Instant) -> Sent {
        let line = String::from_utf8(line).expect("utf-8");
        let mut sent = Sent::Ok;
        if let Some(i) = self.writes.iter().position(|w| line.contains(&w.contains)) {
            let rule = self.writes.remove(i);
            self.advance(rule.at.unwrap_or(deadline));
            sent = rule.sent;
        }
        if sent == Sent::Ok {
            self.log.lock().unwrap().sent.push((self.now, line));
        }
        sent
    }

    fn close_stdin(&mut self) {}

    fn kill(&mut self) {
        let now = self.now;
        self.log.lock().unwrap().kills.push(now);
    }

    fn stderr_lines(&self) -> Vec<String> {
        Vec::new()
    }
}

/// `t0` plus `ms` milliseconds.
pub(crate) fn ms(t0: Instant, ms: u64) -> Instant {
    t0 + Duration::from_millis(ms)
}
