//! One process: its state, its stdout and stderr readers and its waiter (Decisions 4, 11a,
//! 19, 19a). The readers hand events to the sink and may block there; a [`Gauge`] records when
//! a reader is waiting on its pipe, so liveness counts only that time. The waiter observes the
//! exit, lets the readers drain (EOF, or `exit_drain_ms` of an empty pipe since the exit: the
//! reader waiting on it and the pipe holding no unread byte, so a reader the OS has not yet
//! scheduled with the last line in its pipe is waited for), then
//! sends `Exit` through the same lock as the messages, so a `result` written just before
//! `exit(0)` always comes first.

use std::io::{self, BufReader, PipeReader, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak, mpsc};
use std::time::{Duration, Instant};

use fin_jobs::codec::{self, Line, MAX_LINE};
use fin_jobs::qos::QosClass;
use fin_jobs::{HostMsg, JobError, WorkerMsg};

use crate::exit::{ExitReason, MAX_STDERR_LINE, RawExit, Tail};
use crate::framing::{Expect, Frame, Framing};
use crate::host::Inner;
use crate::writer::Writer;
use crate::{EventSink, ExitInfo, GroupId, HostEvent, ProcId, SendError, Watch};

/// When a reader started waiting on its pipe, and whether it reached EOF.
pub(crate) struct Gauge {
    base: Instant,
    /// Microseconds since `base` + 1 while waiting; 0 while busy.
    since: AtomicU64,
    eof: AtomicBool,
    /// A second handle on the pipe, to see whether it holds bytes the reader has not read.
    probe: OnceLock<PipeReader>,
    /// The same wait on the test's deadline clock (`HostOptions::deadline_clock_for_test`).
    #[cfg(feature = "test-hooks")]
    deadline: std::sync::OnceLock<DeadlineGauge>,
}

/// A [`Gauge`]'s wait on the test's deadline clock.
#[cfg(feature = "test-hooks")]
struct DeadlineGauge {
    clock: crate::DeadlineClock,
    base: Instant,
    since: AtomicU64,
}

#[cfg(feature = "test-hooks")]
impl DeadlineGauge {
    fn mark(&self, waiting: bool) {
        let us = if waiting {
            (self.clock)()
                .saturating_duration_since(self.base)
                .as_micros() as u64
                + 1
        } else {
            0
        };
        self.since.store(us, Ordering::Release);
    }
}

impl Gauge {
    fn new(base: Instant) -> Arc<Gauge> {
        Arc::new(Gauge {
            base,
            since: AtomicU64::new(0),
            eof: AtomicBool::new(false),
            #[cfg(feature = "test-hooks")]
            deadline: std::sync::OnceLock::new(),
            probe: OnceLock::new(),
        })
    }

    /// Records the waits on `clock` too, for the hung check (before the reader starts).
    #[cfg(feature = "test-hooks")]
    pub(crate) fn use_deadline_clock(&self, clock: crate::DeadlineClock) {
        let base = clock();
        let _ = self.deadline.set(DeadlineGauge {
            clock,
            base,
            since: AtomicU64::new(0),
        });
    }

    /// [`Gauge::waiting_since`] on the host's deadline clock (`Inner::deadline_now`).
    pub fn waiting_since_deadline(&self) -> Option<Instant> {
        #[cfg(feature = "test-hooks")]
        if let Some(d) = self.deadline.get() {
            return match d.since.load(Ordering::Acquire) {
                0 => None,
                us => Some(d.base + Duration::from_micros(us - 1)),
            };
        }
        self.waiting_since()
    }

    /// Since when the reader has been waiting on its pipe, if it is.
    pub fn waiting_since(&self) -> Option<Instant> {
        match self.since.load(Ordering::Acquire) {
            0 => None,
            us => Some(self.base + Duration::from_micros(us - 1)),
        }
    }

    pub fn eof(&self) -> bool {
        self.eof.load(Ordering::Acquire)
    }

    pub(crate) fn set_eof(&self) {
        self.eof.store(true, Ordering::Release);
    }

    /// Keeps `probe` (a clone of the reader's pipe) to check the pipe for unread bytes. Without
    /// one (the clone failed) the drain trusts the reader's waiting mark alone.
    pub(crate) fn set_probe(&self, probe: PipeReader) {
        let _ = self.probe.set(probe);
    }

    /// Drained since `exit`: EOF, or waiting on an empty pipe for `drain` since `exit`. A
    /// reader marked waiting may be one the OS woke with data but has not run yet (a loaded
    /// host): while the pipe still holds bytes it is not drained.
    fn drained(&self, exit: Instant, drain: Duration, now: Instant) -> bool {
        self.eof()
            || (self
                .waiting_since()
                .is_some_and(|s| now.saturating_duration_since(s.max(exit)) >= drain)
                && !self.probe.get().is_some_and(crate::os::pipe_has_unread))
    }
}

/// A pipe whose reads are recorded on a [`Gauge`].
struct Gauged {
    pipe: PipeReader,
    gauge: Arc<Gauge>,
    #[cfg(feature = "test-hooks")]
    stall: Option<Duration>,
}

impl Read for Gauged {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let us = self.gauge.base.elapsed().as_micros() as u64 + 1;
        self.gauge.since.store(us, Ordering::Release);
        #[cfg(feature = "test-hooks")]
        if let Some(d) = self.gauge.deadline.get() {
            d.mark(true);
        }
        #[cfg(feature = "test-hooks")]
        if let Some(d) = self.stall {
            std::thread::sleep(d);
        }
        let r = self.pipe.read(buf);
        self.gauge.since.store(0, Ordering::Release);
        #[cfg(feature = "test-hooks")]
        if let Some(d) = self.gauge.deadline.get() {
            d.mark(false);
        }
        r
    }
}

/// What the timers and the kills look at.
pub(crate) struct ProcState {
    pub hello: bool,
    /// The job last started on it (`send(start)`) or attached to it (`send(attach)`).
    pub job: Option<String>,
    pub watch: Option<Watch>,
    pub watch_gen: u64,
    /// Its QoS class for the hung clock (spec 5 §6.2, Gitea #84): `hung_ms` scales with it.
    pub qos: QosClass,
    /// The hung check's chain: a `promote` starts a new one at the shorter limit.
    pub hung_gen: u64,
    /// The last `begin`, `item` or `progress`, on the stall clock (`Inner::deadline_now`).
    pub last_progress: Instant,
    /// The reason it will be reported with, once the host decided to kill it.
    pub kill: Option<ExitReason>,
    /// The protocol error its stdout reader saw, its kill posted: the reason should it exit
    /// before the kill marks one.
    pub broke: Option<ExitReason>,
    pub exited: bool,
    /// The waiter released its pid (`waitpid`; not a Unix leader): the pid may be reused.
    pub reaped: bool,
    /// Reported `Abandoned` after the kill wait; its real exit is only logged.
    pub abandoned: bool,
    /// The waiter holds the observed exit this long (tests: a kill that seems not to work,
    /// so the process is abandoned and exits later).
    #[cfg(feature = "test-hooks")]
    pub hold_exit_for_test: Option<Duration>,
}

pub(crate) struct Proc {
    pub id: ProcId,
    pub group: GroupId,
    pub pid: u32,
    /// The group's first process (Unix: the pgid's owner, reaped only at close).
    pub leader: bool,
    pub started: Instant,
    /// The self-sandbox profile requested (`hello.selfSandbox` must match).
    pub self_sandbox: Option<String>,
    pub writer: Writer,
    pub out: Arc<Gauge>,
    pub err: Arc<Gauge>,
    state: Mutex<ProcState>,
    /// Held while an event is handed to the sink; `true` once `Exit` went out.
    emit: Mutex<bool>,
    sink: EventSink,
    tail: Mutex<Tail>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Proc {
    pub fn new(
        id: ProcId,
        group: GroupId,
        pid: u32,
        leader: bool,
        self_sandbox: Option<String>,
        plugin: bool,
        sink: EventSink,
    ) -> Proc {
        let started = Instant::now();
        Proc {
            id,
            group,
            pid,
            leader,
            started,
            self_sandbox,
            writer: Writer::new(plugin),
            out: Gauge::new(started),
            err: Gauge::new(started),
            state: Mutex::new(ProcState {
                hello: false,
                job: None,
                watch: None,
                watch_gen: 0,
                qos: QosClass::Default,
                hung_gen: 0,
                last_progress: started,
                kill: None,
                broke: None,
                exited: false,
                reaped: false,
                abandoned: false,
                #[cfg(feature = "test-hooks")]
                hold_exit_for_test: None,
            }),
            emit: Mutex::new(false),
            sink,
            tail: Mutex::default(),
        }
    }

    pub fn state(&self) -> MutexGuard<'_, ProcState> {
        lock(&self.state)
    }

    /// Records the reason it will be reported with, unless it already has one or exited.
    /// `true` if the reason was taken.
    pub fn mark_kill(&self, reason: ExitReason) -> bool {
        let mut st = self.state();
        if st.exited || st.kill.is_some() {
            return false;
        }
        st.kill = Some(reason);
        true
    }

    pub(crate) fn emit(&self, e: HostEvent) {
        let closed = lock(&self.emit);
        if !*closed {
            self.sink.send(e);
        }
    }

    /// Marks it abandoned unless it already exited, and reports `info` as its `Exit`, both
    /// under the emit lock: the waiter takes that lock before it reports `AbandonedExit`, so
    /// the real exit never overtakes the `Exit {abandoned}` (9b review H2). `true` if it was.
    pub fn abandon_with_exit(&self, info: ExitInfo, delay: Option<Duration>) -> bool {
        let mut closed = lock(&self.emit);
        {
            let mut st = self.state();
            if st.exited || st.abandoned {
                return false;
            }
            st.abandoned = true;
        }
        if let Some(d) = delay {
            std::thread::sleep(d);
        }
        *closed = true;
        self.sink.send(HostEvent::Exit {
            proc: self.id,
            info,
        });
        true
    }

    pub fn emit_exit(&self, info: ExitInfo) {
        let mut closed = lock(&self.emit);
        *closed = true;
        self.sink.send(HostEvent::Exit {
            proc: self.id,
            info,
        });
    }

    pub fn stderr_tail(&self) -> String {
        lock(&self.tail).text()
    }
}

/// The stdout reader thread: frames, checks and forwards every line.
pub(crate) fn read_stdout(p: Arc<Proc>, inner: Weak<Inner>, pipe: PipeReader, expect: Expect) {
    let gauge = p.out.clone();
    let mut r = BufReader::with_capacity(
        64 << 10,
        Gauged {
            pipe,
            gauge,
            #[cfg(feature = "test-hooks")]
            stall: inner.upgrade().and_then(|i| i.opts.reader_stall_for_test),
        },
    );
    let mut framing = Framing::new(expect);
    let mut buf = Vec::new();
    loop {
        let frame = match codec::read_line(&mut r, &mut buf, MAX_LINE) {
            Ok(Line::Line) => {
                let job = p.state().job.clone();
                framing.line(&buf, job.as_deref())
            }
            Ok(Line::TooLong { .. }) => framing.too_long(),
            Ok(Line::Eof) | Err(_) => break,
        };
        match frame {
            Frame::Hello(hello) => {
                p.state().hello = true;
                if let Some(i) = inner.upgrade() {
                    i.on_hello(&p);
                }
                p.emit(HostEvent::Hello { proc: p.id, hello });
            }
            Frame::Msg(msg) => {
                if matches!(
                    msg,
                    WorkerMsg::Begin { .. } | WorkerMsg::Item { .. } | WorkerMsg::Progress(_)
                ) {
                    let now = inner
                        .upgrade()
                        .map_or_else(Instant::now, |i| i.deadline_now());
                    p.state().last_progress = now;
                }
                let memory = match msg {
                    WorkerMsg::Ready {} => inner.upgrade().and_then(|i| i.group_memory(p.group)),
                    WorkerMsg::Result { .. } => {
                        if let Some(i) = inner.upgrade() {
                            i.scan_foreign(p.group);
                        }
                        None
                    }
                    _ => None,
                };
                p.emit(HostEvent::Message {
                    proc: p.id,
                    msg,
                    memory,
                });
            }
            Frame::Alive | Frame::DropUnknown => {}
            Frame::ReplyUnknown(id) => {
                let error = JobError::new("UNKNOWN_MESSAGE", "this host does not know the message");
                let r = p.writer.send(&HostMsg::Reply {
                    id,
                    value: None,
                    error: Some(error),
                });
                // As for `Host::send`: a process that does not read its stdin is hung.
                if r == Err(SendError::QueueFull)
                    && let Some(i) = inner.upgrade()
                {
                    i.kill_for(p.id, ExitReason::Hung);
                }
            }
            Frame::Fail(reason) => {
                p.state().broke = Some(reason.clone());
                if let Some(i) = inner.upgrade() {
                    i.kill_for(p.id, reason);
                }
                // The pipe stays open until the kill lands, its lines dropped: closed, the
                // worker's next write would end it on EPIPE before the kill, and its own exit
                // would hide the protocol error.
                let _ = io::copy(&mut r, &mut io::sink());
                break;
            }
        }
    }
    p.out.set_eof();
}

/// The stderr reader thread: keeps the tail and forwards lines (≤ 4 KiB; the rest of a longer
/// line is dropped).
pub(crate) fn read_stderr(p: Arc<Proc>, pipe: PipeReader) {
    let gauge = p.err.clone();
    let mut r = Gauged {
        pipe,
        gauge,
        #[cfg(feature = "test-hooks")]
        stall: None,
    };
    let mut chunk = vec![0u8; 8 << 10];
    let mut line = Vec::new();
    loop {
        let n = match r.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        lock(&p.tail).push(&chunk[..n]);
        for part in chunk[..n].split_inclusive(|&b| b == b'\n') {
            let (text, end) = match part.strip_suffix(b"\n") {
                Some(t) => (t, true),
                None => (part, false),
            };
            let room = MAX_STDERR_LINE.saturating_sub(line.len());
            line.extend_from_slice(&text[..text.len().min(room)]);
            if end {
                send_stderr(&p, &mut line);
            }
        }
    }
    if !line.is_empty() {
        send_stderr(&p, &mut line);
    }
    p.err.set_eof();
}

fn send_stderr(p: &Proc, line: &mut Vec<u8>) {
    let text = String::from_utf8_lossy(line)
        .trim_end_matches('\r')
        .to_owned();
    line.clear();
    p.emit(HostEvent::Stderr {
        proc: p.id,
        line: text,
    });
}

/// The waiter thread: observes the exit (a leader stays a zombie), lets the readers drain,
/// sends `Exit`, updates the tables, and reaps a leader once its group is closed (`reap`'s
/// sender is dropped).
pub(crate) fn wait_exit(
    p: Arc<Proc>,
    inner: Weak<Inner>,
    os: crate::os::OsProc,
    drain: Duration,
    reap: Option<mpsc::Receiver<()>>,
) {
    #[cfg(feature = "test-hooks")]
    if let Some(d) = inner.upgrade().and_then(|i| i.opts.waiter_delay_for_test) {
        std::thread::sleep(d);
    }
    let raw = crate::os::wait(&os, p.pid, !p.leader).unwrap_or(RawExit {
        code: None,
        signal: None,
    });
    // Before any hold: a kill by pid must not reach a process that reused it.
    p.state().reaped = !p.leader;
    #[cfg(feature = "test-hooks")]
    {
        let hold = p.state().hold_exit_for_test;
        if let Some(d) = hold {
            std::thread::sleep(d);
        }
    }
    let abandoned = {
        let mut st = p.state();
        st.exited = true;
        st.abandoned
    };
    p.writer.kill();
    if abandoned {
        if let Some(i) = inner.upgrade() {
            i.log(&format!(
                "{} (pid {}), abandoned earlier, exited now ({raw:?})",
                p.id, p.pid
            ));
        }
        // After the kill wait's `Exit {abandoned}`, which is sent under the emit lock.
        drop(lock(&p.emit));
        p.sink.send(HostEvent::AbandonedExit { proc: p.id });
        return reap_leader(&p, reap);
    }
    let exit = Instant::now();
    loop {
        let now = Instant::now();
        if p.out.drained(exit, drain, now) && p.err.drained(exit, drain, now) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let info = match inner.upgrade() {
        Some(i) => i.exit_info(&p, raw),
        None => crate::exit::bare_exit_info(&p, raw),
    };
    p.emit_exit(info);
    if let Some(i) = inner.upgrade() {
        i.exited(&p);
    }
    reap_leader(&p, reap);
}

fn reap_leader(p: &Proc, reap: Option<mpsc::Receiver<()>>) {
    if let Some(rx) = reap {
        // Returns when the group is closed (its sender dropped).
        let _ = rx.recv();
        crate::os::reap(p.pid);
    }
}
