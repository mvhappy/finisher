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
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fin_jobhost::{ProcessTree, TreeCommand};
use fin_jobs::codec;
use fin_jobs::plugin_wire::{self, PluginStart};
use fin_jobs::{HostMsg, WorkerMsg};
use fin_plugin_api::protocol::Handle;
use fin_plugin_api::protocol::handles::root_env_name;

use crate::HarnessError;
use crate::plugin::{Plugin, Program};

mod link;
mod reader;
#[cfg(test)]
pub(crate) mod script;
mod window;
pub use link::Exit;
use link::{Link, Stamped, TreeLink};
#[cfg(test)]
pub(crate) use reader::read_worker;
pub use window::Step;
#[cfg(test)]
pub(crate) use window::{EXIT_GRACE, past};

/// The argument that makes a process warm: the last one.
pub const WARM_ARG: &str = "--warm";
/// The plugin protocol the process speaks (`FIN_PLUGIN_PROTOCOL`, informational).
pub const PLUGIN_PROTOCOL: &str = plugin_wire::PLUGIN_PROTOCOL;
/// ONNX Runtime's telemetry switch (#157): `fin_plugin_sdk::onnx_telemetry`'s `DISABLE_ENV` and
/// `DISABLE_VALUE`, mirrored so the harness does not link the SDK (held equal by a test).
pub const ORT_TELEMETRY_ENV: (&str, &str) = ("ORT_DISABLE_TELEMETRY", "1");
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
}

pub struct PluginProcess {
    /// The process (in its own process group on Unix, Job Object on Windows: killing it ends
    /// its descendants too), or a script in tests.
    link: Box<dyn Link>,
    seq: u64,
    pub warm: bool,
    /// The job kinds its `hello` named (set by [`crate::fake_host::FakeHost::hello`]).
    pub hello_kinds: Vec<fin_jobs::KindVersion>,
    /// An event received stamped past the last call's cutoff: the next call's first.
    held: Option<Stamped>,
    /// The stamp of the output's end ([`Event::Eof`] or [`Event::Bad`]) once delivered.
    end: Option<Instant>,
    /// The leader's exit and X, the clock right after the first poll that saw it.
    exit: Option<(Exit, Instant)>,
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
    pub(crate) fn from_tree(tree: ProcessTree, warm: bool) -> PluginProcess {
        PluginProcess::from_link(Box::new(TreeLink::new(tree)), warm)
    }

    pub(crate) fn from_link(link: Box<dyn Link>, warm: bool) -> PluginProcess {
        PluginProcess {
            link,
            seq: 0,
            warm,
            hello_kinds: Vec::new(),
            held: None,
            end: None,
            exit: None,
        }
    }

    /// The host's clock (a script's in tests).
    pub fn now(&self) -> Instant {
        self.link.now()
    }

    /// Sends `msg`: [`Sent::Gone`] when the process no longer reads (it exited),
    /// [`Sent::TooLarge`] (nothing sent, `seq` unchanged) when it does not fit one line,
    /// [`Sent::TimedOut`] (nothing sent, `seq` unchanged) when the bounded stdin writer queue
    /// stays full past the deadline.
    pub fn send(&mut self, msg: &HostMsg) -> Sent {
        let deadline = self.now() + Duration::from_millis(50);
        self.send_by(msg, deadline)
    }

    /// [`PluginProcess::send`], bounded by `deadline` when the writer queue is full.
    pub fn send_by(&mut self, msg: &HostMsg, deadline: Instant) -> Sent {
        self.send_queued_by(msg, deadline).0
    }

    /// [`PluginProcess::send_by`], with the host's clock taken as the line entered the writer
    /// queue ([`Sent::Ok`]; a cancel's C), or when the write gave up.
    pub fn send_queued_by(&mut self, msg: &HostMsg, deadline: Instant) -> (Sent, Instant) {
        let line = codec::encode(self.seq + 1, msg);
        self.write(line, deadline)
    }

    /// Sends the plugin-facing `start` ([`Sent`] as [`PluginProcess::send`]).
    pub fn send_start(&mut self, start: &PluginStart) -> Sent {
        let deadline = self.now() + Duration::from_millis(50);
        self.send_start_by(start, deadline)
    }

    /// [`PluginProcess::send_start`], bounded by `deadline` when the writer queue is full.
    pub fn send_start_by(&mut self, start: &PluginStart, deadline: Instant) -> Sent {
        let line = plugin_wire::encode_start(self.seq + 1, start);
        self.write(line, deadline).0
    }

    fn write<E>(&mut self, line: Result<Vec<u8>, E>, deadline: Instant) -> (Sent, Instant) {
        let Ok(line) = line else {
            return (Sent::TooLarge, self.now());
        };
        let (sent, at) = self.link.write(line, deadline);
        if sent == Sent::Ok {
            self.seq += 1;
        }
        (sent, at)
    }

    /// The next event stamped by `deadline` ([`PluginProcess::next_by`]); `None` at the cutoff.
    pub fn recv(&mut self, deadline: Instant) -> Option<Event> {
        match self.next_by(deadline) {
            Step::Event(e, _) => Some(e),
            Step::Cutoff { .. } => None,
        }
    }

    /// Closes stdin (the host is gone: a runtime exits 70).
    pub fn close_stdin(&mut self) {
        self.link.close_stdin();
    }

    /// The exit once a poll sees it within `within`; `None` if it is still running.
    pub fn wait_exit(&mut self, within: Duration) -> Option<Exit> {
        let deadline = self.now() + within;
        self.wait_exit_by(deadline)
    }

    /// Kills the process and its descendants (its process group on Unix, its Job Object on
    /// Windows) and reaps it. Its output has ended.
    pub fn kill(&mut self) {
        self.link.kill();
        if self.end.is_none() {
            self.end = Some(self.now());
        }
    }

    /// The stderr lines so far.
    pub fn stderr_lines(&self) -> Vec<String> {
        self.link.stderr_lines()
    }
}

impl Drop for PluginProcess {
    fn drop(&mut self) {
        self.link.kill();
    }
}

#[cfg(test)]
mod tests;
