//! A minimal host for the `library` family tests: spawns `fin-workers library`, answers
//! host calls through a closure and records everything the worker sends, in order.
// Tests build and inspect trees by path; never a library reader (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use fin_jobs::codec::{self, Decoded};
use fin_jobs::{
    CancelReason, Dirs, FileGrant, FileMode, HostMsg, JobError, Limits, Start, StartJob, WorkerMsg,
};
use fin_library::{Expect, RawRel, VolumeIdentity};
use serde_json::{Value, json};

pub const BIN: &str = env!("CARGO_BIN_EXE_fin-workers");
const WAIT: Duration = Duration::from_secs(20);

/// What the worker sent, in order.
#[derive(Debug, Clone)]
pub enum Ev {
    Begin(String),
    Item(String, Option<Value>),
    ItemFailed(String, String),
    Call(String, Value),
    Progress(f64),
    Checkpoint(Value),
    /// A `diag` message: its kind and payload.
    Diag(String, Value),
}

/// How a job ended.
#[derive(Debug)]
pub enum End {
    Result(Value),
    Error(JobError),
    /// The process died without answering.
    Died(ExitStatus),
}

#[derive(Debug)]
pub struct Run {
    pub events: Vec<Ev>,
    /// Non-`alive` messages that were already waiting when a call was about to be answered:
    /// a worker that waits for replies has none.
    pub early: Vec<String>,
    /// Each `progress` message's phase, in order.
    pub phases: Vec<Option<String>>,
    /// Each failed item's whole error, in order (`Ev::ItemFailed` keeps the code).
    pub item_errors: Vec<(String, JobError)>,
    pub end: End,
}

impl Run {
    pub fn calls(&self, method: &str) -> Vec<&Value> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Ev::Call(m, p) if m == method => Some(p),
                _ => None,
            })
            .collect()
    }

    /// The payloads of the `diag` messages of `kind`, in order.
    pub fn diags(&self, kind: &str) -> Vec<&Value> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Ev::Diag(k, p) if k == kind => Some(p),
                _ => None,
            })
            .collect()
    }

    pub fn items(&self) -> Vec<&str> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Ev::Item(i, _) => Some(i.as_str()),
                _ => None,
            })
            .collect()
    }

    pub fn progress(&self) -> Vec<f64> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Ev::Progress(d) => Some(*d),
                _ => None,
            })
            .collect()
    }

    pub fn result(&self) -> &Value {
        match &self.end {
            End::Result(v) => v,
            e => panic!("a result, got {e:?}"),
        }
    }

    pub fn error(&self) -> &JobError {
        match &self.end {
            End::Error(e) => e,
            e => panic!("an error, got {e:?}"),
        }
    }
}

pub struct Proc {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Vec<u8>>,
    host_seq: u64,
    worker_seq: u64,
    /// Set while a cancelled job is awaited ([`Proc::cancel_and_drive`]): `alive` messages do
    /// not extend it.
    end_by: Option<Instant>,
}

pub fn spawn(family: &str) -> Proc {
    spawn_with(&[family], &[])
}

/// `fin-workers <args…>` with a cleared environment plus `env`. Its stderr is dropped, unless
/// the test runs with `FIN_TEST_WORKER_STDERR_DIR=<dir>`: then each worker's stderr is kept in
/// a new `<dir>/<test pid>-<n>-<k>.log` (#287: a test worker's backtrace on a fatal signal).
pub fn spawn_with(args: &[&str], env: &[(&str, String)]) -> Proc {
    let stderr = match std::env::var_os("FIN_TEST_WORKER_STDERR_DIR") {
        Some(d) => {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // A new file each time: a reused test pid never truncates an earlier worker's log.
            let pid = std::process::id();
            let file = (0..)
                .map(|k| {
                    let p = std::path::Path::new(&d).join(format!("{pid}-{n}-{k}.log"));
                    std::fs::File::create_new(p)
                })
                .find(|f| !matches!(f, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists))
                .unwrap()
                .unwrap();
            Stdio::from(file)
        }
        None => Stdio::null(),
    };
    spawn_inner(args, env, stderr)
}

/// The worker's stderr, line by line: what a test hook in the worker reports.
pub struct Stderr(Receiver<String>);

impl Stderr {
    /// Blocks until the worker writes `line` (other lines are skipped).
    pub fn wait_for(&self, line: &str) {
        loop {
            match self.0.recv_timeout(WAIT) {
                Ok(l) if l.trim_end() == line => return,
                Ok(_) => {}
                Err(e) => panic!("no {line:?} on the worker's stderr: {e:?}"),
            }
        }
    }
}

/// [`spawn_with`], reading the worker's stderr ([`Stderr::wait_for`]).
pub fn spawn_watching_stderr(args: &[&str], env: &[(&str, String)]) -> (Proc, Stderr) {
    let mut p = spawn_inner(args, env, Stdio::piped());
    let stderr = p.child.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { return };
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    (p, Stderr(rx))
}

fn spawn_inner(args: &[&str], env: &[(&str, String)], stderr: Stdio) -> Proc {
    let mut child = Command::new(BIN)
        .args(args)
        .env_clear()
        .env("FIN_TEST_MARKER", "1")
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(stderr)
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        let mut r = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            match r.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {
                    if tx.send(line).is_err() {
                        return;
                    }
                }
            }
        }
    });
    Proc {
        stdin: child.stdin.take(),
        child,
        lines,
        host_seq: 0,
        worker_seq: 0,
        end_by: None,
    }
}

impl Proc {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    fn decode(&mut self, line: &[u8]) -> WorkerMsg {
        self.worker_seq += 1;
        match codec::decode_worker(line, self.worker_seq, false).unwrap() {
            Decoded::Msg(m) => m,
            Decoded::Unknown { t, .. } => panic!("unknown message {t}"),
        }
    }

    /// The next message other than `alive`, or `None` when the process ended.
    pub fn recv(&mut self) -> Option<WorkerMsg> {
        loop {
            match self.lines.recv_timeout(WAIT) {
                Ok(line) => match self.decode(&line) {
                    WorkerMsg::Alive {} => {
                        // A worker that is only alive has not ended its job.
                        assert!(
                            self.end_by.is_none_or(|t| Instant::now() < t),
                            "the cancelled job did not end within {WAIT:?}"
                        );
                    }
                    m => return Some(m),
                },
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => panic!("no message within {WAIT:?}"),
            }
        }
    }

    pub fn hello(&mut self) -> fin_jobs::Hello {
        match self.recv() {
            Some(WorkerMsg::Hello(h)) => h,
            m => panic!("hello first, got {m:?}"),
        }
    }

    pub fn send(&mut self, msg: &HostMsg) {
        self.host_seq += 1;
        let line = codec::encode(self.host_seq, msg).unwrap();
        let _ = self.stdin.as_mut().unwrap().write_all(&line);
    }

    pub fn cancel(&mut self, job: &str) {
        self.send(&HostMsg::Cancel {
            job: job.into(),
            reason: CancelReason::Cancel,
        });
    }

    /// Sends a `cancel` for `job` and reads until the job ends, failing if it takes longer than
    /// `WAIT` even while the worker keeps sending `alive`: a hang guard (a broken cancel fails
    /// here, not at the test hang scale's ten-minute deadline), not a timing assertion.
    #[allow(dead_code, reason = "not every test binary cancels")]
    pub fn cancel_and_drive(&mut self, job: &str) -> Run {
        self.end_by = Some(Instant::now() + WAIT);
        self.cancel(job);
        let run = self.drive(no_calls);
        self.end_by = None;
        run
    }

    /// Reads until the job ends, answering each call with `reply(method, params)`. Messages
    /// already waiting when a reply is about to go out are recorded in `early`.
    pub fn drive(&mut self, reply: impl FnMut(&str, &Value) -> Result<Value, JobError>) -> Run {
        self.drive_cancelling(None, reply)
    }

    /// [`Proc::drive`], sending a `cancel` for `j1` just before the reply to the `n`th call
    /// (counted from 1), and giving the worker 50 ms to see it.
    pub fn drive_cancelling(
        &mut self,
        cancel_at_call: Option<usize>,
        mut reply: impl FnMut(&str, &Value) -> Result<Value, JobError>,
    ) -> Run {
        let mut calls = 0;
        let mut events = Vec::new();
        let mut early = Vec::new();
        let mut phases = Vec::new();
        let mut item_errors = Vec::new();
        let end = loop {
            let Some(msg) = self.recv() else {
                break End::Died(self.wait());
            };
            match msg {
                WorkerMsg::Begin { item, .. } => events.push(Ev::Begin(item)),
                WorkerMsg::Item {
                    item, value, error, ..
                } => events.push(match error {
                    Some(e) => {
                        item_errors.push((item.clone(), e.clone()));
                        Ev::ItemFailed(item, e.code)
                    }
                    None => Ev::Item(item, value),
                }),
                WorkerMsg::Progress(p) => {
                    phases.push(p.phase.clone());
                    events.push(Ev::Progress(p.done));
                }
                WorkerMsg::Checkpoint { data, .. } => events.push(Ev::Checkpoint(data)),
                WorkerMsg::Call { id, method, params } => {
                    events.push(Ev::Call(method.clone(), params.clone()));
                    let answer = reply(&method, &params);
                    calls += 1;
                    if cancel_at_call == Some(calls) {
                        self.cancel("j1");
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    while let Ok(line) = self.lines.try_recv() {
                        match self.decode(&line) {
                            WorkerMsg::Alive {} => {}
                            m => early.push(m.type_name().to_owned()),
                        }
                    }
                    let (value, error) = match answer {
                        Ok(v) => (Some(v), None),
                        Err(e) => (None, Some(e)),
                    };
                    self.send(&HostMsg::Reply { id, value, error });
                }
                WorkerMsg::Result { value, .. } => break End::Result(value),
                WorkerMsg::Error { error, .. } => break End::Error(error),
                WorkerMsg::Diag { kind, payload, .. } => events.push(Ev::Diag(kind, payload)),
                WorkerMsg::Ready {} | WorkerMsg::Hello(_) => {}
                other => panic!("unexpected {other:?}"),
            }
        };
        Run {
            events,
            early,
            phases,
            item_errors,
            end,
        }
    }

    /// The exit status, if the process has exited.
    #[allow(dead_code, reason = "not every test binary polls")]
    pub fn try_wait(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().unwrap()
    }

    pub fn wait(&mut self) -> ExitStatus {
        let until = Instant::now() + WAIT;
        loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s;
            }
            assert!(Instant::now() < until, "the process did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A job directory with `out/` and `in/`, and the grants for the files a test names.
pub struct Job {
    pub dir: tempfile::TempDir,
}

impl Job {
    pub fn new() -> Job {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("out")).unwrap();
        std::fs::create_dir_all(dir.path().join("in")).unwrap();
        Job { dir }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name.trim_end_matches('/'))
    }

    pub fn out(&self) -> PathBuf {
        self.path("out")
    }

    pub fn write_in(&self, name: &str, lines: &[Value]) {
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(self.path(name), text).unwrap();
    }

    /// The `start` of `kind` with `grants`; the job's inputs (`in/inputs.json`,
    /// `in/inputs.local.json`, #327) are granted too when they are on disk.
    pub fn start(&self, kind: &str, params: Value, grants: &[&str]) -> Start {
        let mut grants: Vec<&str> = grants.to_vec();
        for f in [fin_media::jobs::INPUTS_FILE, fin_media::jobs::BINDING_FILE] {
            if !grants.contains(&f) && self.path(f).exists() {
                grants.insert(0, f);
            }
        }
        let files = grants
            .iter()
            .map(|name| FileGrant {
                name: (*name).into(),
                path: self.path(name),
                mode: if name.ends_with('/') {
                    FileMode::ReadWrite
                } else {
                    FileMode::Read
                },
                bytes: None,
            })
            .collect();
        Start {
            job: StartJob {
                id: "j1".into(),
                kind: kind.into(),
                // `media.capabilities` is v2 (6B-1 Task 8), the checks v2 (6D Decision 29); every
                // other kind here is v1.
                kind_version: match kind {
                    "media.capabilities" | "media.svgCheck" | "media.templateCheck" => 2,
                    _ => 1,
                },
                params,
                checkpoint: None,
                attempt: 1,
                extra: None,
            },
            limits: Limits::default(),
            files,
            helpers: vec![],
            dirs: Dirs {
                job: self.dir.path().to_path_buf(),
                tmp: self.path("tmp"),
            },
            diagnostics: false,
        }
    }
}

/// Spawns the `library` family and starts `start` on it.
pub fn run_job(start: Start) -> Proc {
    let mut p = spawn("library");
    p.hello();
    p.send(&HostMsg::Start(start));
    p
}

pub fn write_file(root: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, bytes).unwrap();
    p
}

/// What the catalog would expect for the file at `path`.
#[cfg(unix)]
pub fn expect_of(path: &Path) -> Expect {
    let m = std::fs::symlink_metadata(path).unwrap();
    Expect {
        size: m.len(),
        mtime_ns: m.mtime() * 1_000_000_000 + m.mtime_nsec(),
        file_id: Some(m.ino().to_be_bytes().to_vec()),
        dev: None,
    }
}

/// What the catalog would expect for the file at `path`: on Windows its entry as the native
/// source lists it (size, 100 ns mtime, 128-bit id).
#[cfg(windows)]
pub fn expect_of(path: &Path) -> Expect {
    use fin_library::Source;
    let src = fin_library::source::NativeSource::new(path.parent().unwrap());
    let dir = src.open_dir(&RawRel::root()).unwrap();
    let name = path.file_name().unwrap().to_str().unwrap().as_bytes();
    let e = src.stat_child(&dir, name).unwrap().expect("listed");
    Expect {
        size: e.size,
        mtime_ns: e.mtime_ns,
        file_id: e.file_id,
        dev: None,
    }
}

pub fn rel(parts: &[&str]) -> RawRel {
    RawRel::new(parts.iter().map(|p| p.as_bytes().to_vec()).collect()).unwrap()
}

/// The identity of `root` as `library.add` would have stored it.
pub fn identity_of(root: &Path) -> VolumeIdentity {
    fin_library::identity(root).unwrap()
}

/// The overlay file of a root.
pub fn overlay(root: &Path, spec: Value) {
    std::fs::write(root.join(fin_library::overlay::FILE), spec.to_string()).unwrap();
}

pub fn no_calls(_: &str, _: &Value) -> Result<Value, JobError> {
    Ok(json!({}))
}

/// What the host's materialiser records of the file at `path` (#327): `fin_library::Expect`'s
/// wire form of its facts, with its path.
pub fn bound_facts(path: &Path) -> fin_media::jobs::BoundFile {
    let e = serde_json::to_value(expect_of(path)).unwrap();
    fin_media::jobs::BoundFile {
        path: path.to_str().unwrap().into(),
        size: e["size"].as_u64().unwrap(),
        mtime_ns: e["mtimeNs"].as_str().unwrap().into(),
        file_id: e.get("fileId").and_then(Value::as_str).map(str::to_owned),
    }
}

/// The file at `path`, bound present.
pub fn bound_file(path: &Path) -> fin_media::jobs::Bound {
    fin_media::jobs::Bound::Present(bound_facts(path))
}

/// The directory at `dir`, bound present.
pub fn bound_dir(dir: &Path) -> fin_media::jobs::Bound {
    fin_media::jobs::Bound::PresentDir {
        dir: dir.to_str().unwrap().into(),
    }
}

/// `name` as `in/inputs.json` lists it (a worker reads only its name and kind).
pub fn job_input(name: &fin_media::jobs::InputName) -> fin_media::jobs::JobInput {
    use fin_media::jobs::{CacheEntry, InputSource, Scheme};
    let source = match name.scheme() {
        Scheme::Asset => InputSource::Asset {
            asset: name.id().into(),
            location: None,
            legacy: true,
        },
        Scheme::Font => InputSource::Font {
            asset: name.id().into(),
            location: None,
            legacy: true,
            sha256: String::new(),
        },
        Scheme::Cache => InputSource::Cache {
            key: name.id().into(),
            entry: CacheEntry::Proxy,
        },
        Scheme::Library => InputSource::Library {
            library: name.id().into(),
            rel: json!({ "components": [] }),
        },
        Scheme::Fonts => InputSource::Fonts {},
    };
    fin_media::jobs::JobInput {
        name: name.clone(),
        kind: name.kind(),
        source,
        identity: None,
    }
}

/// Writes `in/inputs.json`, listing every input `manifest` names and every one `binding`
/// binds, and `binding` as `in/inputs.local.json`.
pub fn write_inputs(
    job: &Job,
    manifest: Option<&fin_media::jobs::RenderManifest>,
    binding: &fin_media::jobs::InputBinding,
) {
    let mut names: Vec<fin_media::jobs::InputName> = binding.inputs.keys().cloned().collect();
    if let Some(m) = manifest {
        names.extend(m.names().into_iter().cloned());
    }
    let list = fin_media::jobs::JobInputs::new(names.iter().map(job_input).collect());
    let write = |name: &str, v: Vec<u8>| std::fs::write(job.path(name), v).unwrap();
    write(
        fin_media::jobs::INPUTS_FILE,
        serde_json::to_vec(&list).unwrap(),
    );
    write(
        fin_media::jobs::BINDING_FILE,
        serde_json::to_vec(binding).unwrap(),
    );
}

/// Writes `manifest` as `in/manifest.json` and its inputs ([`write_inputs`]).
pub fn write_manifest(
    job: &Job,
    manifest: &fin_media::jobs::RenderManifest,
    binding: &fin_media::jobs::InputBinding,
) {
    std::fs::write(
        job.path("in/manifest.json"),
        serde_json::to_vec(manifest).unwrap(),
    )
    .unwrap();
    write_inputs(job, Some(manifest), binding);
}

/// A binding of `pairs`.
pub fn binding<I: IntoIterator<Item = (fin_media::jobs::InputName, fin_media::jobs::Bound)>>(
    pairs: I,
) -> fin_media::jobs::InputBinding {
    let mut b = fin_media::jobs::InputBinding::new();
    b.inputs.extend(pairs);
    b
}

/// Binds library file `f` below `root` in `job` as the host's materialiser does (the catalogue's
/// `expect` and `hydrate`, which the host's `f` carries), lists it, and answers `f` as a worker's
/// params carry it: neither `expect` nor `hydrate` (host only, #654).
pub fn bind_library(
    job: &Job,
    f: &fin_media::jobs::ProxyLibraryFile,
    root: &Path,
) -> fin_media::jobs::ProxyLibraryFile {
    let b = binding([(
        f.input.clone(),
        fin_media::jobs::Bound::LibraryFile {
            root: root.to_str().unwrap().into(),
            expect: f
                .expect
                .clone()
                .expect("the host's file carries its expect"),
            hydrate: f.hydrate,
        },
    )]);
    write_inputs(job, None, &b);
    fin_media::jobs::ProxyLibraryFile {
        expect: None,
        hydrate: false,
        ..f.clone()
    }
}

/// Adds `name`, bound as `b`, to the inputs `job` lists and binds.
pub fn add_input(job: &Job, name: fin_media::jobs::InputName, b: fin_media::jobs::Bound) {
    let read = |f: &str| std::fs::read(job.path(f)).ok();
    let mut list: fin_media::jobs::JobInputs = read(fin_media::jobs::INPUTS_FILE)
        .map(|v| serde_json::from_slice(&v).unwrap())
        .unwrap_or_else(|| fin_media::jobs::JobInputs::new(Vec::new()));
    let mut binding: fin_media::jobs::InputBinding = read(fin_media::jobs::BINDING_FILE)
        .map(|v| serde_json::from_slice(&v).unwrap())
        .unwrap_or_default();
    binding.version = fin_media::jobs::BINDING_VERSION;
    list.add(job_input(&name));
    binding.inputs.insert(name, b);
    let write = |f: &str, v: Vec<u8>| std::fs::write(job.path(f), v).unwrap();
    write(
        fin_media::jobs::INPUTS_FILE,
        serde_json::to_vec(&list).unwrap(),
    );
    write(
        fin_media::jobs::BINDING_FILE,
        serde_json::to_vec(&binding).unwrap(),
    );
}

/// Rebinds every asset input of `job` absent with `reason` (the host refused or found nothing).
pub fn unbind_assets(job: &Job, reason: Option<&str>) {
    let path = job.path(fin_media::jobs::BINDING_FILE);
    let mut b: fin_media::jobs::InputBinding =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for (n, bound) in b.inputs.iter_mut() {
        if n.scheme() == fin_media::jobs::Scheme::Asset {
            *bound = fin_media::jobs::Bound::absent(reason);
        }
    }
    std::fs::write(&path, serde_json::to_vec(&b).unwrap()).unwrap();
}
