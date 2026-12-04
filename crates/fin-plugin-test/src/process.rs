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
#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_jobs::codec::{self, Decoded, Line, MAX_LINE};
use fin_jobs::plugin_wire::{self, PLUGIN_PROTOCOL_MINOR, PluginStart};
use fin_jobs::{HostMsg, WorkerMsg};
use fin_plugin_api::protocol::Handle;
use fin_plugin_api::protocol::handles::root_env_name;

use crate::HarnessError;
use crate::plugin::{Plugin, Program};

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

/// The environment a plugin process gets: the allow-list, then the protocol, ONNX Runtime's
/// telemetry switch, the roots of its handles and its temp.
pub fn child_env(plugin_dir: &Path, dirs: &RunDirs) -> Vec<(OsString, OsString)> {
    let tmp = dirs.tmp.as_path();
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(k, _)| {
            let k = k.to_string_lossy();
            ALLOWED.contains(&k.as_ref())
                || k.starts_with("LC_")
                || (cfg!(windows) && ALLOWED_WINDOWS.contains(&k.as_ref()))
        })
        .collect();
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
    /// Stdout closed.
    Eof,
}

/// Bounded queue depth for the stdin writer thread: enough for bursts of replies and a cancel
/// without blocking the host loop when a worker stops reading stdin.
const WRITER_QUEUE: usize = 16;

pub struct PluginProcess {
    child: Child,
    #[cfg(windows)]
    kill_job: fin_jobhost::KillJob,
    writer_tx: Option<SyncSender<Vec<u8>>>,
    writer_dead: Arc<AtomicBool>,
    seq: u64,
    rx: Receiver<Event>,
    stderr: Arc<Mutex<Vec<String>>>,
    pub warm: bool,
    /// The job kinds its `hello` named (set by [`crate::fake_host::FakeHost::hello`]).
    pub hello_kinds: Vec<fin_jobs::KindVersion>,
    ended: bool,
    reaped: bool,
    exit: Option<ExitStatus>,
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
        let mut cmd = Command::new(program);
        cmd.args(&args)
            .env_clear()
            .envs(child_env(&plugin.dir, dirs))
            .current_dir(&dirs.tmp)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Spawn the plugin as leader of its own process group (`setpgid(0, 0)`) so `kill()`
        // terminates both the leader and any subprocesses it spawned.
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd.spawn().map_err(|e| {
            HarnessError::new(
                "PLUGIN_RUNTIME_UNAVAILABLE",
                format!("{} does not start: {e}", program.display()),
            )
            .with("reason", "spawn")
        })?;
        // On Windows, attach the worker to a kill-on-close Job Object from `fin-jobhost` so any
        // descendant subprocesses terminate with it on cleanup or host exit.
        #[cfg(windows)]
        let kill_job = {
            let job = fin_jobhost::KillJob::new().map_err(|e| {
                let _ = child.kill();
                let _ = child.wait();
                HarnessError::new(
                    "PLUGIN_RUNTIME_UNAVAILABLE",
                    format!("cannot create Windows job object: {e}"),
                )
                .with("reason", "jobObject")
            })?;
            if let Err(e) = job.assign_child(&child)
                && !matches!(child.try_wait(), Ok(Some(_)))
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(HarnessError::new(
                    "PLUGIN_RUNTIME_UNAVAILABLE",
                    format!(
                        "cannot assign {} to Windows job object: {e}",
                        program.display()
                    ),
                )
                .with("reason", "jobObject"));
            }
            job
        };
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let (writer_tx, writer_rx) = mpsc::sync_channel::<Vec<u8>>(WRITER_QUEUE);
        let writer_dead = Arc::new(AtomicBool::new(false));
        let dead_flag = Arc::clone(&writer_dead);
        std::thread::spawn(move || write_worker(stdin, writer_rx, &dead_flag));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || read_worker(stdout, &tx));
        let lines = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&lines);
        std::thread::spawn(move || read_stderr(stderr, &kept));
        Ok(PluginProcess {
            child,
            #[cfg(windows)]
            kill_job,
            writer_tx: Some(writer_tx),
            writer_dead,
            seq: 0,
            rx,
            stderr: lines,
            warm,
            hello_kinds: Vec::new(),
            ended: false,
            reaped: false,
            exit: None,
        })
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
        let Ok(mut line) = line else {
            return Sent::TooLarge;
        };
        if self.writer_dead.load(Ordering::Acquire) || self.try_wait_no_reap().is_some() {
            return Sent::Gone;
        }
        let Some(tx) = self.writer_tx.as_ref() else {
            return Sent::Gone;
        };
        loop {
            match tx.try_send(line) {
                Ok(()) => {
                    self.seq += 1;
                    return Sent::Ok;
                }
                Err(TrySendError::Disconnected(_)) => return Sent::Gone,
                Err(TrySendError::Full(returned)) => {
                    if self.writer_dead.load(Ordering::Acquire) || self.try_wait_no_reap().is_some()
                    {
                        return Sent::Gone;
                    }
                    if Instant::now() >= deadline {
                        return Sent::TimedOut;
                    }
                    line = returned;
                    let left = deadline.saturating_duration_since(Instant::now());
                    std::thread::sleep(left.min(Duration::from_millis(5)));
                }
            }
        }
    }

    /// Observes an exited child without reaping it on Unix (`WNOWAIT`), keeping its process
    /// group id reserved until [`PluginProcess::kill`] signals the whole group and reaps it.
    fn try_wait_no_reap(&mut self) -> Option<ExitStatus> {
        if let Some(status) = self.exit {
            return Some(status);
        }
        if self.reaped {
            return None;
        }
        #[cfg(unix)]
        {
            if let Ok(Some(status)) = fin_jobhost::try_wait_nowait(self.child.id()) {
                self.exit = Some(status);
                return Some(status);
            }
            None
        }
        #[cfg(not(unix))]
        {
            if let Ok(Some(status)) = self.child.try_wait() {
                self.reaped = true;
                self.exit = Some(status);
                return Some(status);
            }
            None
        }
    }

    /// The next event other than `alive` before `deadline`; `None` when none came. After
    /// [`Event::Eof`] or [`Event::Bad`] every call answers `Eof`.
    pub fn recv(&mut self, deadline: Instant) -> Option<Event> {
        if self.ended {
            return Some(Event::Eof);
        }
        loop {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let left = deadline.saturating_duration_since(now);
            match self.rx.recv_timeout(left) {
                Ok(Event::Msg(WorkerMsg::Alive {})) => continue,
                Ok(e) => {
                    if matches!(e, Event::Eof | Event::Bad(_)) {
                        self.ended = true;
                    }
                    return Some(e);
                }
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => {
                    self.ended = true;
                    return Some(Event::Eof);
                }
            }
        }
    }

    /// Closes stdin (the host is gone: a runtime exits 70).
    pub fn close_stdin(&mut self) {
        self.writer_tx = None;
    }

    /// The exit status once the process ends within `within`; `None` if it is still running.
    pub fn wait_exit(&mut self, within: Duration) -> Option<ExitStatus> {
        let until = Instant::now() + within;
        loop {
            if let Some(status) = self.try_wait_no_reap() {
                return Some(status);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Kills the process (its whole process group on Unix, its Job Object on Windows) and reaps
    /// it.
    pub fn kill(&mut self) {
        self.writer_tx = None;
        // On Windows, terminate the Job Object unconditionally so descendants die even if the
        // leader already exited and was observed by `try_wait`.
        #[cfg(windows)]
        let _ = self.kill_job.terminate();
        if !self.reaped {
            // On Unix, signal the process group before reaping the leader; `try_wait_no_reap`
            // keeps an exited leader unreaped (`WNOWAIT`) so `pgid` cannot be recycled first.
            #[cfg(unix)]
            if let Ok(pgid) = i32::try_from(self.child.id()) {
                let _ = fin_jobhost::kill_pgid(pgid);
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.reaped = true;
        }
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

fn write_worker(mut stdin: ChildStdin, rx: Receiver<Vec<u8>>, dead: &AtomicBool) {
    while let Ok(line) = rx.recv() {
        if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
            dead.store(true, Ordering::Release);
            return;
        }
    }
}

fn read_worker(stdout: impl Read, tx: &mpsc::Sender<Event>) {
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
        seq += 1;
        let last = matches!(event, Event::Eof | Event::Bad(_));
        if tx.send(event).is_err() || last {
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
mod tests {
    use super::*;

    /// The roots in the environment are the directories the grants name (`family.ts`'s rule).
    #[test]
    fn roots_are_the_grants() {
        let dirs = RunDirs {
            tmp: PathBuf::from("/run/tmp"),
            data: Some((PathBuf::from("/run/data"), false)),
            job: None,
        };
        let env: Vec<(String, String)> = child_env(Path::new("/pkg"), &dirs)
            .into_iter()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.to_string_lossy().into_owned(),
                )
            })
            .collect();
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("FIN_PLUGIN_PROTOCOL"), Some("1.0"));
        assert_eq!(get("FIN_PLUGIN_ROOT_PKG"), Some("/pkg"));
        assert_eq!(get("FIN_PLUGIN_ROOT_TMP"), Some("/run/tmp"));
        assert_eq!(get("FIN_PLUGIN_ROOT_DATA"), Some("/run/data"));
        // ONNX Runtime's telemetry switch, as the host sets it (#157).
        assert_eq!(get("ORT_DISABLE_TELEMETRY"), Some("1"));
        let sdk = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../fin-plugin-sdk/src/onnx_telemetry.rs"),
        )
        .unwrap();
        let (name, value) = ORT_TELEMETRY_ENV;
        assert!(sdk.contains(&format!("pub const DISABLE_ENV: &str = \"{name}\";")));
        assert!(sdk.contains(&format!("pub const DISABLE_VALUE: &str = \"{value}\";")));
        let roots: Vec<_> = env
            .iter()
            .filter(|(k, _)| k.starts_with("FIN_PLUGIN_ROOT_"))
            .collect();
        assert_eq!(roots.len(), 3);
        let args = node_args(Path::new("/pkg"), Path::new("/pkg/main.mjs"), &dirs).unwrap();
        let args: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        for (_, root) in roots {
            assert!(args.contains(&format!("--allow-fs-read={root}")), "{root}");
        }
        let none = RunDirs {
            tmp: PathBuf::from("/run/tmp"),
            data: None,
            job: None,
        };
        let env = child_env(Path::new("/pkg"), &none);
        assert!(!env.iter().any(|(k, _)| k == "FIN_PLUGIN_ROOT_DATA"));
    }
}
