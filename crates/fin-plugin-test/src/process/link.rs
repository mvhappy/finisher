//! What a [`super::PluginProcess`] reads its process through: the host's clock, the reader's
//! stamped events and idle flag, the exit probe and stdin. [`TreeLink`] is a real process tree;
//! tests script one (`script.rs`), so every timing verdict is decided on stamps, exit samples and
//! an injected clock.

use std::process::ChildStdin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_jobhost::ProcessTree;

use super::reader::{read_stderr, read_worker};
use super::{Event, Sent};

/// An event with its stamp: when the reader's `read` returned the bytes that completed it.
pub(crate) type Stamped = (Event, Instant);

/// Bounded queue depth for the stdin writer thread: enough for bursts of replies and a cancel
/// without blocking the host loop when a worker stops reading stdin.
const WRITER_QUEUE: usize = 16;

/// How a process ended: its exit code, `None` when a signal ended it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exit {
    pub code: Option<i32>,
}

impl Exit {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// What a receive found.
#[derive(Debug)]
pub(crate) enum Got {
    Item(Stamped),
    /// Nothing queued (by the time asked for).
    Empty,
    /// The reader is gone without a last event.
    Gone,
}

pub(crate) trait Link: Send {
    /// The host's clock.
    fn now(&self) -> Instant;
    fn sleep_until(&mut self, t: Instant);
    /// The next queued event, waiting while the clock reads before `until`.
    fn recv_until(&mut self, until: Instant) -> Got;
    fn try_recv(&mut self) -> Got;
    /// The reader is blocked in `read` with everything from its earlier reads queued. Loaded
    /// before the [`Link::try_recv`] it qualifies.
    fn reader_idle(&self) -> bool;
    /// One sample of the leader's exit.
    fn poll_exit(&mut self) -> Option<Exit>;
    /// Queues a line for stdin, giving up at `deadline` while the queue is full; with the
    /// host's clock when the line entered the queue (or, unsent, when the write gave up).
    fn write(&mut self, line: Vec<u8>, deadline: Instant) -> (Sent, Instant);
    fn close_stdin(&mut self);
    fn kill(&mut self);
    fn stderr_lines(&self) -> Vec<String>;
}

/// A started process tree: its stdin writer, stamping stdout reader and stderr threads.
pub(crate) struct TreeLink {
    tree: ProcessTree,
    writer_tx: Option<SyncSender<Vec<u8>>>,
    writer_dead: Arc<AtomicBool>,
    rx: Receiver<Stamped>,
    /// Set by the reader when a `read` returns, cleared when it enters the next.
    busy: Arc<AtomicBool>,
    stderr: Arc<Mutex<Vec<String>>>,
}

impl TreeLink {
    pub(crate) fn new(mut tree: ProcessTree) -> TreeLink {
        let stdin = tree.take_stdin().expect("piped stdin");
        let stdout = tree.take_stdout().expect("piped stdout");
        let stderr = tree.take_stderr().expect("piped stderr");
        let (writer_tx, writer_rx) = mpsc::sync_channel::<Vec<u8>>(WRITER_QUEUE);
        let writer_dead = Arc::new(AtomicBool::new(false));
        let dead_flag = Arc::clone(&writer_dead);
        std::thread::spawn(move || write_worker(stdin, writer_rx, &dead_flag));
        let (tx, rx) = mpsc::channel();
        // Busy until the reader first enters `read`.
        let busy = Arc::new(AtomicBool::new(true));
        let flag = Arc::clone(&busy);
        std::thread::spawn(move || read_worker(stdout, &tx, flag, Instant::now));
        let lines = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&lines);
        std::thread::spawn(move || read_stderr(stderr, &kept));
        TreeLink {
            tree,
            writer_tx: Some(writer_tx),
            writer_dead,
            rx,
            busy,
            stderr: lines,
        }
    }
}

impl Link for TreeLink {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn sleep_until(&mut self, t: Instant) {
        std::thread::sleep(t.saturating_duration_since(Instant::now()));
    }

    fn recv_until(&mut self, until: Instant) -> Got {
        match self
            .rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            Ok(item) => Got::Item(item),
            Err(RecvTimeoutError::Timeout) => Got::Empty,
            Err(RecvTimeoutError::Disconnected) => Got::Gone,
        }
    }

    fn try_recv(&mut self) -> Got {
        match self.rx.try_recv() {
            Ok(item) => Got::Item(item),
            Err(TryRecvError::Empty) => Got::Empty,
            Err(TryRecvError::Disconnected) => Got::Gone,
        }
    }

    fn reader_idle(&self) -> bool {
        !self.busy.load(Ordering::SeqCst)
    }

    fn poll_exit(&mut self) -> Option<Exit> {
        let status = self.tree.try_wait().ok().flatten()?;
        Some(Exit {
            code: status.code(),
        })
    }

    fn write(&mut self, line: Vec<u8>, deadline: Instant) -> (Sent, Instant) {
        let Some(tx) = self.writer_tx.clone() else {
            return (Sent::Gone, Instant::now());
        };
        let dead = &self.writer_dead;
        let tree = &mut self.tree;
        enqueue(&tx, line, deadline, || {
            dead.load(Ordering::Acquire) || tree.try_wait().ok().flatten().is_some()
        })
    }

    fn close_stdin(&mut self) {
        self.writer_tx = None;
    }

    fn kill(&mut self) {
        self.writer_tx = None;
        let _ = self.tree.kill();
    }

    fn stderr_lines(&self) -> Vec<String> {
        self.stderr.lock().map(|l| l.clone()).unwrap_or_default()
    }
}

/// Queues `line` for the stdin writer, retrying while the bounded queue is full. The deadline
/// and `gone` are checked before every attempt, the first included, so nothing is queued once
/// the deadline has passed (however long the line took to encode). With the outcome, the clock
/// taken as `try_send` accepted the line (a cancel's C), or when the write gave up.
pub(crate) fn enqueue(
    tx: &SyncSender<Vec<u8>>,
    mut line: Vec<u8>,
    deadline: Instant,
    mut gone: impl FnMut() -> bool,
) -> (Sent, Instant) {
    loop {
        if gone() {
            return (Sent::Gone, Instant::now());
        }
        let now = Instant::now();
        if now >= deadline {
            return (Sent::TimedOut, now);
        }
        match tx.try_send(line) {
            Ok(()) => return (Sent::Ok, Instant::now()),
            Err(TrySendError::Disconnected(_)) => return (Sent::Gone, Instant::now()),
            Err(TrySendError::Full(returned)) => {
                line = returned;
                let left = deadline.saturating_duration_since(now);
                std::thread::sleep(left.min(Duration::from_millis(5)));
            }
        }
    }
}

fn write_worker(mut stdin: ChildStdin, rx: Receiver<Vec<u8>>, dead: &AtomicBool) {
    use std::io::Write as _;
    while let Ok(line) = rx.recv() {
        if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
            dead.store(true, Ordering::Release);
            return;
        }
    }
}
