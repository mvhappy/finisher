//! The analyzer's progress (plan 8C Task 12, Decision 13: `stallS` 120, so the analyzer reports
//! at least every 10 s): `{phase: vad|asr|align|assemble, done, total}`.
//!
//! A stage reports when it moves ([`Ticker::set`]); a [`Ticker`] thread sends the latest report
//! again whenever nothing was sent for its interval, so the cadence holds while one model call
//! blocks for longer than that (a 30 s chunk through whisper on a slow CPU). The interval is the
//! caller's ([`INTERVAL`] in the analyzer; the tests shorten it).

use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The analyzer's interval: half the 10 s the kind promises.
pub const INTERVAL: Duration = Duration::from_secs(5);

/// A pipeline phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Vad,
    Asr,
    Align,
    Assemble,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Vad => "vad",
            Phase::Asr => "asr",
            Phase::Align => "align",
            Phase::Assemble => "assemble",
        }
    }
}

/// One report: `done` of `total` in `phase` (input milliseconds for `vad`, chunks for `asr`
/// and `align`, 0 or 1 for `assemble`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    pub done: u64,
    pub total: u64,
}

/// Where reports go (the host's `progress` message). **Contract:** it is called from the
/// ticker's thread as well as the job's, under the ticker's lock, so it must be safe from any
/// thread and must never wait on the job's thread (the SDK's reporter writes the message
/// itself); a sink that waited for the job's thread to drain it would deadlock `set` and drop.
pub type Sink = Arc<dyn Fn(Progress) + Send + Sync>;

struct State {
    latest: Option<Progress>,
    sent_at: Instant,
    stop: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    sink: Sink,
}

/// Sends each report at once and the latest again after `interval` of quiet; stopped (and its
/// thread joined) on drop.
pub struct Ticker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Ticker {
    pub fn start(sink: Sink, interval: Duration) -> Ticker {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                latest: None,
                sent_at: Instant::now(),
                stop: false,
            }),
            wake: Condvar::new(),
            sink,
        });
        let s = Arc::clone(&shared);
        let thread = std::thread::spawn(move || {
            let mut st = s.state.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                if st.stop {
                    return;
                }
                let due = st.sent_at + interval;
                let now = Instant::now();
                if now < due {
                    st = s
                        .wake
                        .wait_timeout(st, due - now)
                        .unwrap_or_else(|p| p.into_inner())
                        .0;
                    continue;
                }
                st.sent_at = now;
                // Sent under the lock, as `set` sends: reports never overtake each other.
                if let Some(p) = st.latest {
                    (s.sink)(p);
                }
            }
        });
        Ticker {
            shared,
            thread: Some(thread),
        }
    }

    /// Reports `p` now.
    pub fn set(&self, phase: Phase, done: u64, total: u64) {
        let p = Progress { phase, done, total };
        let mut st = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        st.latest = Some(p);
        st.sent_at = Instant::now();
        (self.shared.sink)(p);
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        {
            let mut st = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            st.stop = true;
        }
        self.shared.wake.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
