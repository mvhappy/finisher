//! A plugin process started as the real host starts it (sp8b Task 4's family): the runtime's
//! program with a trailing `--warm` for a warm process, the environment allow-list plus
//! `FIN_PLUGIN_PROTOCOL=1.0`, `ORT_DISABLE_TELEMETRY=1` (#157), the roots of its handles
//! (`FIN_PLUGIN_ROOT_PKG|TMP|DATA`, and a cold job's `IN|OUT`; arch D46, as `family.ts` and
//! `cold.ts` set them) and the private temp as
//! `TMPDIR`/`TEMP`/`TMP` and working directory, and stdio only. Its stdout is decoded strictly as
//! the envelope's worker side (a plugin whose `hello` names a newer plugin protocol minor gets
//! unknown types dropped, Decision 21); its stderr is kept. Its `start` is the plugin-facing
//! [`PluginStart`].

use std::ffi::OsString;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_jobhost::{ProcessTree, TreeCommand};
use fin_jobs::codec::{self, Decoded, Line, MAX_LINE};
use fin_jobs::plugin_wire::{self, PLUGIN_PROTOCOL_MINOR, PluginStart};
use fin_jobs::{HostMsg, WorkerMsg};
use fin_plugin_api::protocol::Handle;
use fin_plugin_api::protocol::handles::root_env_name;

use crate::HarnessError;
use crate::plugin::{Plugin, Program};

mod drain;
use drain::{Drain, Next};

/// The argument that makes a process warm: the last one.
pub const WARM_ARG: &str = "--warm";
/// The plugin protocol the process speaks (`FIN_PLUGIN_PROTOCOL`, informational).
pub const PLUGIN_PROTOCOL: &str = plugin_wire::PLUGIN_PROTOCOL;
/// ONNX Runtime's telemetry switch (#157): `fin_plugin_sdk::onnx_telemetry`'s `DISABLE_ENV` and
/// `DISABLE_VALUE`, mirrored so the harness does not link the SDK (held equal by a test).
pub const ORT_TELEMETRY_ENV: (&str, &str) = ("ORT_DISABLE_TELEMETRY", "1");
/// Lines of stderr kept per process.
const STDERR_LINES: usize = 1000;

/// The directories a run gives its processes.
#[derive(Debug, Clone)]
pub struct RunDirs {
    /// The private temp: the working directory and `TMPDIR`.
    pub tmp: PathBuf,
    /// `pluginData` (when `fs pluginData` is declared) and whether it is writable.
    pub data: Option<(PathBuf, bool)>,
    /// A cold job's halves (the `analyzer` profile), for processes started while set.
    pub job: Option<JobDirs>,
}

/// A cold job's directories: `in/` (read) and `out/` (write), the handles `in` and `out`.
#[derive(Debug, Clone)]
pub struct JobDirs {
    pub input: PathBuf,
    pub output: PathBuf,
}

/// Variables copied from the harness's environment when present (`childEnv`'s allow-list).
const ALLOWED: &[&str] = &["PATH", "HOME", "LANG", "TMPDIR"];
const ALLOWED_WINDOWS: &[&str] = &[
    "Path",
    "USERPROFILE",
    "SYSTEMROOT",
    "SystemRoot",
    "TEMP",
    "TMP",
    "LOCALAPPDATA",
];

/// The roots of a process's handles (`family.ts`): `pkg` its package, `tmp` its temp, `data`
/// its `pluginData` when declared; the same directories its grants (Node's flags) name.
pub fn roots(plugin_dir: &Path, dirs: &RunDirs) -> Vec<(Handle, PathBuf)> {
    let mut r = vec![
        (Handle::Pkg, plugin_dir.to_path_buf()),
        (Handle::Tmp, dirs.tmp.clone()),
    ];
    if let Some((d, _)) = &dirs.data {
        r.push((Handle::Data, d.clone()));
    }
    if let Some(j) = &dirs.job {
        r.push((Handle::In, j.input.clone()));
        r.push((Handle::Out, j.output.clone()));
    }
    r
}

/// The harness's variables on `childEnv`'s allow-list: what every process it starts gets (a
/// plugin, and the Node version probe).
pub fn base_env() -> Vec<(OsString, OsString)> {
    std::env::vars_os()
        .filter(|(k, _)| {
            let k = k.to_string_lossy();
            ALLOWED.contains(&k.as_ref())
                || k.starts_with("LC_")
                || (cfg!(windows) && ALLOWED_WINDOWS.contains(&k.as_ref()))
        })
        .collect()
}

/// The environment a plugin process gets: the allow-list, then the protocol, ONNX Runtime's
/// telemetry switch, the roots of its handles and its temp.
pub fn child_env(plugin_dir: &Path, dirs: &RunDirs) -> Vec<(OsString, OsString)> {
    let tmp = dirs.tmp.as_path();
    let mut env = base_env();
    env.retain(|(k, _)| !["TMPDIR", "TEMP", "TMP"].contains(&k.to_string_lossy().as_ref()));
    env.push(("FIN_PLUGIN_PROTOCOL".into(), PLUGIN_PROTOCOL.into()));
    // ONNX Runtime's telemetry off, as `family.ts` sets it (#157): the SDK checks it before it
    // loads ORT, so an analyzer runs under this harness as under the host.
    env.push((ORT_TELEMETRY_ENV.0.into(), ORT_TELEMETRY_ENV.1.into()));
    for (h, root) in roots(plugin_dir, dirs) {
        env.push((root_env_name(&h).into(), root.into()));
    }
    for k in ["TMPDIR", "TEMP", "TMP"] {
        env.push((k.into(), tmp.into()));
    }
    env
}

/// Node's permission flags for a `node` plugin (`node-runtime.ts`'s `nodeArgs`): read its
/// package, read (and write, when granted) `pluginData`, read and write its temp; no child
/// processes, addons, workers or WASI.
pub fn node_args(
    plugin_dir: &Path,
    main: &Path,
    dirs: &RunDirs,
) -> Result<Vec<OsString>, HarnessError> {
    // Node expands `*` in a flag's path and warns on `,` (`node-runtime.ts`'s `flagPath`).
    let mut paths = vec![plugin_dir, main, dirs.tmp.as_path()];
    if let Some((d, _)) = &dirs.data {
        paths.push(d);
    }
    if let Some(j) = &dirs.job {
        paths.extend([j.input.as_path(), j.output.as_path()]);
    }
    if paths
        .iter()
        .any(|p| p.to_string_lossy().contains(['*', ',']))
    {
        return Err(HarnessError::new(
            "PLUGIN_RUNTIME_UNAVAILABLE",
            "a plugin path holds a character Node's permission flags cannot take",
        )
        .with("runtime", "node")
        .with("reason", "pathCharacter"));
    }
    let flag = |name: &str, p: &Path| {
        let mut s = OsString::from(format!("--allow-fs-{name}="));
        s.push(p);
        s
    };
    let mut args = vec![OsString::from("--permission"), flag("read", plugin_dir)];
    if let Some((data, write)) = &dirs.data {
        args.push(flag("read", data));
        if *write {
            args.push(flag("write", data));
        }
    }
    args.push(flag("read", &dirs.tmp));
    args.push(flag("write", &dirs.tmp));
    if let Some(j) = &dirs.job {
        args.push(flag("read", &j.input));
        args.push(flag("read", &j.output));
        args.push(flag("write", &j.output));
    }
    args.push(main.into());
    Ok(args)
}

/// What became of a message to the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    Ok,
    /// The process no longer reads.
    Gone,
    /// Over the envelope's 1 MiB line: not sent.
    TooLarge,
    /// The bounded stdin writer queue stayed full until the deadline: not sent, `seq` unchanged.
    TimedOut,
}

/// What the process sent, or how its output ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Msg(WorkerMsg),
    /// A type this host does not know from a plugin of a newer minor (dropped).
    Unknown(String),
    /// A line that breaks the envelope (framing, `seq`, `v`, an unknown type, the shape of a
    /// known type, over 1 MiB): the process is killed, as the host kills it.
    Bad(String),
    /// Stdout closed: final, every later call answers `Eof` too.
    Eof,
    /// Provisional, never terminal: the call's deadline came after the process exited but
    /// before its output ended. What is queued or still on its way stays readable by a later
    /// call, which ends in a message, [`Event::Bad`] or [`Event::Eof`]. Never sent by the reader.
    Exited,
}

/// Bounded queue depth for the stdin writer thread: enough for bursts of replies and a cancel
/// without blocking the host loop when a worker stops reading stdin.
const WRITER_QUEUE: usize = 16;

pub struct PluginProcess {
    /// The process in its own process group (Unix) or Job Object (Windows): killing it ends its
    /// descendants too.
    tree: ProcessTree,
    writer_tx: Option<SyncSender<Vec<u8>>>,
    writer_dead: Arc<AtomicBool>,
    seq: u64,
    /// Each event with when the reader read it from stdout.
    rx: Receiver<(Event, Instant)>,
    /// The stdout reader has finished: its last event is queued or on its way.
    reader_done: Arc<AtomicBool>,
    stderr: Arc<Mutex<Vec<String>>>,
    pub warm: bool,
    /// The job kinds its `hello` named (set by [`crate::fake_host::FakeHost::hello`]).
    pub hello_kinds: Vec<fin_jobs::KindVersion>,
    ended: bool,
    /// Its reading between calls: when its exit was first seen, and an event received past a
    /// call's deadline ([`Drain`]).
    drain: Drain<(Event, Instant)>,
}

impl PluginProcess {
    pub fn spawn(
        plugin: &Plugin,
        dirs: &RunDirs,
        warm: bool,
    ) -> Result<PluginProcess, HarnessError> {
        let (program, mut args): (&Path, Vec<OsString>) = match &plugin.program {
            Program::Native { exe } => (exe, Vec::new()),
            Program::Node { node, main } => (node, node_args(&plugin.dir, main, dirs)?),
        };
        if warm {
            args.push(WARM_ARG.into());
        }
        let cmd = TreeCommand {
            program: program.to_path_buf(),
            args,
            env: child_env(&plugin.dir, dirs),
            cwd: dirs.tmp.clone(),
        };
        // In a kill domain of its own before it runs (a new process group on Unix; created
        // suspended and placed in a kill-on-close Job Object on Windows), so `kill` also ends
        // every subprocess it starts. A failed placement fails the start.
        let tree = ProcessTree::spawn(&cmd).map_err(|e| {
            HarnessError::new(
                "PLUGIN_RUNTIME_UNAVAILABLE",
                format!("{} does not start: {e}", program.display()),
            )
            .with("reason", "spawn")
        })?;
        Ok(PluginProcess::from_tree(tree, warm))
    }

    /// Takes over a started tree: its stdin writer, stdout reader and stderr threads.
    fn from_tree(tree: ProcessTree, warm: bool) -> PluginProcess {
        PluginProcess::from_tree_with(tree, warm, Duration::ZERO)
    }

    /// [`PluginProcess::from_tree`] whose stdout reader waits `reader_delay` before it passes on
    /// each event (tests: a reader descheduled at the wrong moment, made deterministic).
    pub(crate) fn from_tree_with(
        mut tree: ProcessTree,
        warm: bool,
        reader_delay: Duration,
    ) -> PluginProcess {
        let stdin = tree.take_stdin().expect("piped stdin");
        let stdout = tree.take_stdout().expect("piped stdout");
        let stderr = tree.take_stderr().expect("piped stderr");
        let (writer_tx, writer_rx) = mpsc::sync_channel::<Vec<u8>>(WRITER_QUEUE);
        let writer_dead = Arc::new(AtomicBool::new(false));
        let dead_flag = Arc::clone(&writer_dead);
        std::thread::spawn(move || write_worker(stdin, writer_rx, &dead_flag));
        let (tx, rx) = mpsc::channel();
        let reader_done = Arc::new(AtomicBool::new(false));
        let done_flag = Arc::clone(&reader_done);
        std::thread::spawn(move || read_worker(stdout, &tx, &done_flag, reader_delay));
        let lines = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&lines);
        std::thread::spawn(move || read_stderr(stderr, &kept));
        PluginProcess {
            tree,
            writer_tx: Some(writer_tx),
            writer_dead,
            seq: 0,
            rx,
            reader_done,
            stderr: lines,
            warm,
            hello_kinds: Vec::new(),
            ended: false,
            drain: Drain::new(),
        }
    }

    /// Sends `msg`: [`Sent::Gone`] when the process no longer reads (it exited),
    /// [`Sent::TooLarge`] (nothing sent, `seq` unchanged) when it does not fit one line,
    /// [`Sent::TimedOut`] (nothing sent, `seq` unchanged) when the bounded stdin writer queue
    /// stays full past the deadline.
    pub fn send(&mut self, msg: &HostMsg) -> Sent {
        self.send_by(msg, Instant::now() + Duration::from_millis(50))
    }

    /// [`PluginProcess::send`], bounded by `deadline` when the writer queue is full.
    pub fn send_by(&mut self, msg: &HostMsg, deadline: Instant) -> Sent {
        let line = codec::encode(self.seq + 1, msg);
        self.write(line, deadline)
    }

    /// Sends the plugin-facing `start` ([`Sent`] as [`PluginProcess::send`]).
    pub fn send_start(&mut self, start: &PluginStart) -> Sent {
        self.send_start_by(start, Instant::now() + Duration::from_millis(50))
    }

    /// [`PluginProcess::send_start`], bounded by `deadline` when the writer queue is full.
    pub fn send_start_by(&mut self, start: &PluginStart, deadline: Instant) -> Sent {
        let line = plugin_wire::encode_start(self.seq + 1, start);
        self.write(line, deadline)
    }

    fn write<E>(&mut self, line: Result<Vec<u8>, E>, deadline: Instant) -> Sent {
        let Ok(line) = line else {
            return Sent::TooLarge;
        };
        let Some(tx) = self.writer_tx.clone() else {
            return Sent::Gone;
        };
        let sent = enqueue(&tx, line, deadline, || {
            self.writer_dead.load(Ordering::Acquire) || self.exited().is_some()
        });
        if sent == Sent::Ok {
            self.seq += 1;
        }
        sent
    }

    /// The exit status once the process exited; on Unix it stays unreaped (see
    /// [`ProcessTree::try_wait`]) until [`PluginProcess::kill`] has ended its group.
    fn exited(&mut self) -> Option<ExitStatus> {
        self.tree.try_wait().ok().flatten()
    }

    /// The next event other than `alive` before `deadline`; `None` when none came while the
    /// process ran. The deadline is absolute: `alive` events, however many are queued, never
    /// hold the call past it. Its exit is watched too: a stdout another process still holds
    /// open never reaches EOF, so once the exit is seen the output is read until the reader's
    /// EOF, for at most [`drain::EXIT_GRACE`] while the reader is blocked, and then
    /// [`Event::Eof`] is reported, never a timeout. The deadline is a hard cutoff in either
    /// state: past it nothing more is delivered (an event received across it is kept, first for
    /// the next call), and a process that has exited by then answers [`Event::Exited`], which
    /// is provisional: a later call still reads what is queued or still to come. After `Eof` or [`Event::Bad`], every call answers `Eof`.
    pub fn recv(&mut self, deadline: Instant) -> Option<Event> {
        self.recv_stamped(deadline).map(|(e, _)| e)
    }

    /// [`PluginProcess::recv`] with when the event was received: when the reader read it from
    /// stdout (however long it then waited in the queue), or when the end was reported for
    /// [`Event::Eof`] after the grace and [`Event::Exited`]. A job's verdict counts only what
    /// was received by its cutoff.
    pub fn recv_stamped(&mut self, deadline: Instant) -> Option<(Event, Instant)> {
        if self.ended {
            return Some((Event::Eof, Instant::now()));
        }
        loop {
            let tree = &mut self.tree;
            let done = &self.reader_done;
            let next = self.drain.next(
                &self.rx,
                deadline,
                || tree.try_wait().ok().flatten().is_some(),
                || done.load(Ordering::Acquire),
            );
            match next {
                Next::Item((Event::Msg(WorkerMsg::Alive {}), _)) => continue,
                Next::Item((e, at)) => {
                    if matches!(e, Event::Eof | Event::Bad(_)) {
                        self.ended = true;
                    }
                    return Some((e, at));
                }
                Next::Ended => {
                    self.ended = true;
                    return Some((Event::Eof, Instant::now()));
                }
                Next::Exited => return Some((Event::Exited, Instant::now())),
                Next::TimedOut => return None,
            }
        }
    }

    /// When [`PluginProcess::recv`] first saw the process's exit, if it has: the verdict of a
    /// job whose deadline passed while its output was still being read depends on it (an exit
    /// seen before the deadline is a crash, not a timeout).
    pub fn exit_seen(&self) -> Option<Instant> {
        self.drain.exit_seen
    }

    /// Closes stdin (the host is gone: a runtime exits 70).
    pub fn close_stdin(&mut self) {
        self.writer_tx = None;
    }

    /// The exit status once the process ends within `within`; `None` if it is still running.
    pub fn wait_exit(&mut self, within: Duration) -> Option<ExitStatus> {
        self.wait_exit_by(Instant::now() + within)
    }

    /// The exit status if it is observed by `deadline`; `None` otherwise. The deadline is
    /// checked before every poll and after it, so an exit seen past the deadline is never
    /// reported as within it, and the sleeps between polls never cross it.
    pub fn wait_exit_by(&mut self, deadline: Instant) -> Option<ExitStatus> {
        loop {
            if Instant::now() >= deadline {
                return None;
            }
            let status = self.exited();
            let now = Instant::now();
            if now > deadline {
                return None;
            }
            if status.is_some() {
                return status;
            }
            let left = deadline.saturating_duration_since(now);
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
    }

    /// Kills the process and its descendants (its process group on Unix, its Job Object on
    /// Windows) and reaps it.
    pub fn kill(&mut self) {
        self.writer_tx = None;
        let _ = self.tree.kill();
        self.ended = true;
    }

    /// The stderr lines so far.
    pub fn stderr_lines(&self) -> Vec<String> {
        self.stderr.lock().map(|l| l.clone()).unwrap_or_default()
    }
}

impl Drop for PluginProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Queues `line` for the stdin writer, retrying while the bounded queue is full. The deadline
/// and `gone` are checked before every attempt, the first included, so nothing is queued once
/// the deadline has passed (however long the line took to encode).
fn enqueue(
    tx: &SyncSender<Vec<u8>>,
    mut line: Vec<u8>,
    deadline: Instant,
    mut gone: impl FnMut() -> bool,
) -> Sent {
    loop {
        if gone() {
            return Sent::Gone;
        }
        let now = Instant::now();
        if now >= deadline {
            return Sent::TimedOut;
        }
        match tx.try_send(line) {
            Ok(()) => return Sent::Ok,
            Err(TrySendError::Disconnected(_)) => return Sent::Gone,
            Err(TrySendError::Full(returned)) => {
                line = returned;
                let left = deadline.saturating_duration_since(now);
                std::thread::sleep(left.min(Duration::from_millis(5)));
            }
        }
    }
}

fn write_worker(mut stdin: ChildStdin, rx: Receiver<Vec<u8>>, dead: &AtomicBool) {
    while let Ok(line) = rx.recv() {
        if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
            dead.store(true, Ordering::Release);
            return;
        }
    }
}

/// Decodes stdout into events; `done` is set just before the last one (EOF or a bad line) is
/// sent.
fn read_worker(
    stdout: impl Read,
    tx: &mpsc::Sender<(Event, Instant)>,
    done: &AtomicBool,
    delay: Duration,
) {
    let mut r = BufReader::new(stdout);
    let mut buf = Vec::new();
    let mut seq = 1;
    // Decided by `hello`: a newer plugin protocol minor's unknown types are dropped (the job
    // host's rule for the `plugin` family).
    let mut lenient = false;
    loop {
        let event = match codec::read_line(&mut r, &mut buf, MAX_LINE) {
            Ok(Line::Line) => match codec::decode_worker(&buf, seq, lenient) {
                Ok(Decoded::Msg(m)) => {
                    if let WorkerMsg::Hello(h) = &m {
                        lenient = h
                            .plugin
                            .as_ref()
                            .and_then(|p| plugin_wire::parse_protocol(&p.protocol))
                            .is_some_and(|(_, minor)| minor > PLUGIN_PROTOCOL_MINOR);
                    }
                    Event::Msg(m)
                }
                Ok(Decoded::Unknown { t, .. }) => Event::Unknown(t),
                Err(e) => Event::Bad(e.to_string()),
            },
            Ok(Line::TooLong { len }) => Event::Bad(format!("a line of {len} bytes, over 1 MiB")),
            Ok(Line::Eof) | Err(_) => Event::Eof,
        };
        // Received when read: a delay before it is passed on (a descheduled reader) is not.
        let at = Instant::now();
        seq += 1;
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        let last = matches!(event, Event::Eof | Event::Bad(_));
        if last {
            done.store(true, Ordering::Release);
        }
        if tx.send((event, at)).is_err() || last {
            return;
        }
    }
}

fn read_stderr(stderr: impl Read, lines: &Mutex<Vec<String>>) {
    let mut r = BufReader::new(stderr);
    let mut buf = Vec::new();
    while let Ok(Line::Line | Line::TooLong { .. }) = codec::read_line(&mut r, &mut buf, 64 * 1024)
    {
        let line = String::from_utf8_lossy(&buf).into_owned();
        if let Ok(mut l) = lines.lock()
            && l.len() < STDERR_LINES
        {
            l.push(line);
        }
    }
}

#[cfg(test)]
mod tests;
