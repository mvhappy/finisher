//! A code plugin's codec backend as the media worker reaches it (pl §10.1, media §6.5): the
//! helper started over the `fin-jobs` envelope (`hello {role: helper, kind: codec, id}`, then
//! `attach` with its two rings and its temp), and the worker's own client
//! (`fin-workers`' `media/codec_plugin`, included as is) over the rings 5C lays out in the
//! job's `out/` at their final size. After every check the rings are audited ([`rings`]).
//!
//! A helper is started by a [`Launch`]: the plugin's executable ([`program`], what
//! `fin-plugin test` runs), or a [`fin_jobs::helper::Helper`] on a thread over pipes
//! ([`in_process`], for the harness's tests). One that crashed, broke the protocol or the ring
//! rules, or was stopped, is started again by the next `open`.

use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use fin_jobhost::{ProcessTree, TreeCommand};
use fin_jobs::codec::{self, Decoded as Line, MAX_LINE};
use fin_jobs::worker::{CancelToken, Channel};
use fin_jobs::{Attach, Dirs, FileGrant, FileMode, HelperKind, HostMsg, JobError, WorkerMsg};
use fin_plugin_api::manifest::{CodecBackendContribution, CodecChroma};
use fin_plugin_api::protocol::codec::{reply_ring_name, request_ring_name};
use serde_json::{Map, Value};

use super::fixtures::{GOP, raw_frames, stream};
use super::{CodecCaps, Fixture, Frame, Ids, Packet, Session, Subject, rings};
use crate::Finding;

/// The worker's codec client, compiled into the harness as it is into the worker.
#[path = "../../../../fin-workers/src/media/codec_plugin/mod.rs"]
mod client;
/// The helper's encoders as the encoder profile's subject.
mod encode;

/// How long a helper has to say `hello`.
const HELLO: Duration = Duration::from_secs(10);
/// How long a stopped helper is waited for before it is killed.
const STOP_WAIT: Duration = Duration::from_secs(3);

/// A started helper: the host's ends of its stdin and stdout, and its end.
pub struct HelperIo {
    pub to: Box<dyn Write + Send>,
    pub from: Box<dyn Read + Send>,
    pub end: Box<dyn End>,
}

/// How a helper ends.
pub trait End: Send {
    /// Its exit code once it exits within `within`.
    fn wait_exit(&mut self, within: Duration) -> Option<i32>;
    fn kill(&mut self);
}

/// Starts a helper (again after a stop).
pub type Launch = Box<dyn FnMut() -> std::io::Result<HelperIo>>;

/// A plugin executable's process tree, and the private directory it runs in.
struct ChildEnd {
    tree: ProcessTree,
    _tmp: tempfile::TempDir,
}

impl End for ChildEnd {
    fn wait_exit(&mut self, within: Duration) -> Option<i32> {
        // wall-clock: a deadline on the helper's exit, which has no event to block on.
        let until = Instant::now() + within;
        loop {
            match self.tree.try_wait() {
                Ok(Some(s)) => return Some(s.code().unwrap_or(-1)),
                Err(_) => return None,
                Ok(None) => {}
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn kill(&mut self) {
        let _ = self.tree.kill();
    }
}

impl Drop for ChildEnd {
    /// The tree (the helper and anything it started) ends before its directory is removed.
    fn drop(&mut self) {
        let _ = self.tree.kill();
    }
}

/// The plugin's executable as the harness runs a plugin process (`crate::process`): in a
/// kill domain of its own (`ProcessTree`), with the environment allow-list and nothing else,
/// its working directory and `TMPDIR`/`TEMP`/`TMP` a private directory of its own. Its stderr
/// is drained and dropped.
pub fn program(exe: PathBuf) -> Launch {
    Box::new(move || {
        let tmp = tempfile::tempdir()?;
        // Absolute (`plugin::absolute`), never Windows' verbatim `\\?\` form, which
        // `CreateProcessW` refuses as a working directory.
        let dir =
            crate::plugin::absolute(tmp.path()).map_err(|e| std::io::Error::other(e.message))?;
        let temp = ["TMPDIR", "TEMP", "TMP"];
        let mut env = crate::process::base_env();
        env.retain(|(k, _)| !temp.contains(&k.to_string_lossy().as_ref()));
        env.extend(temp.map(|k| (k.into(), dir.clone().into_os_string())));
        let mut tree = ProcessTree::spawn(&TreeCommand {
            program: exe.clone(),
            args: Vec::new(),
            env,
            cwd: dir,
        })?;
        let missing = || std::io::Error::other("no pipe");
        let to = Box::new(tree.take_stdin().ok_or_else(missing)?);
        let from = Box::new(tree.take_stdout().ok_or_else(missing)?);
        if let Some(mut err) = tree.take_stderr() {
            std::thread::spawn(move || std::io::copy(&mut err, &mut std::io::sink()));
        }
        Ok(HelperIo {
            to,
            from,
            end: Box::new(ChildEnd { tree, _tmp: tmp }),
        })
    })
}

struct ThreadEnd {
    code: Receiver<i32>,
    got: Option<i32>,
}

impl End for ThreadEnd {
    fn wait_exit(&mut self, within: Duration) -> Option<i32> {
        if self.got.is_none() {
            self.got = self.code.recv_timeout(within).ok();
        }
        self.got
    }

    /// A thread cannot be killed: its stdin closes with the host's end, and it exits when idle.
    fn kill(&mut self) {}
}

/// `make()`'s helper on a thread of this process, over pipes (`fin_jobs::helper::run_on`).
pub fn in_process<H: fin_jobs::helper::Helper + 'static>(
    make: impl Fn() -> H + Send + 'static,
) -> Launch {
    Box::new(move || {
        let (in_r, in_w) = std::io::pipe()?;
        let (out_r, out_w) = std::io::pipe()?;
        let chan = Channel {
            input: Box::new(in_r),
            output: Box::new(out_w),
            hard_exit: false,
            self_sandbox: None,
            pid: std::process::id(),
        };
        let helper = make();
        let (tx, code) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(fin_jobs::helper::run_on(helper, chan));
        });
        Ok(HelperIo {
            to: Box::new(in_w),
            from: Box::new(out_r),
            end: Box::new(ThreadEnd { code, got: None }),
        })
    })
}

/// The client's limits and the rings' size.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Both rings' slot size.
    pub slot_bytes: u64,
    /// How long one request may wait for its reply (a hang past it is `WORKER_HUNG`).
    pub request_timeout: Duration,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            slot_bytes: 4 << 20,
            request_timeout: Duration::from_secs(10),
        }
    }
}

/// A running helper and its job directory.
struct Live {
    _dir: tempfile::TempDir,
    root: PathBuf,
    id: String,
    to: Box<dyn Write + Send>,
    seq: u64,
    end: Box<dyn End>,
    /// Set by a session whose helper broke: the next `open` starts another.
    broken: Arc<AtomicBool>,
    _messages: Receiver<WorkerMsg>,
    audit: rings::Audit,
}

impl Live {
    fn send(&mut self, msg: &HostMsg) -> std::io::Result<()> {
        self.seq += 1;
        let line =
            codec::encode(self.seq, msg).map_err(|e| std::io::Error::other(e.to_string()))?;
        self.to.write_all(&line)?;
        self.to.flush()
    }
}

/// A codec plugin's backend through its helper.
pub struct PluginSubject {
    launch: Launch,
    opts: Options,
    live: Option<Live>,
    /// Ring findings of helpers already stopped.
    pending: Vec<Finding>,
    /// The backend's decoders, the encoder profile's reference ([`PluginSubject::with_decoder`]).
    decoder: Option<super::Declared>,
}

fn start_failed(what: impl std::fmt::Display) -> JobError {
    JobError::new(
        "WORKER_CRASHED",
        format!("the codec helper did not start: {what}"),
    )
}

/// A helper id that names its rings (`out/codec-<id>.requests`): `[a-z0-9-]`, 1–64.
fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl PluginSubject {
    pub fn new(launch: Launch, opts: Options) -> PluginSubject {
        PluginSubject {
            launch,
            opts,
            live: None,
            pending: Vec::new(),
            decoder: None,
        }
    }

    /// Decodes the streams `decoder` covers, through the same helper, for the encoder profile's
    /// round trip (an encoder's reference decoder is the backend's own).
    pub fn with_decoder(mut self, decoder: super::Declared) -> PluginSubject {
        self.decoder = Some(decoder);
        self
    }

    /// The running helper, started (and attached) if there is none or it broke.
    fn live(&mut self) -> Result<&mut Live, JobError> {
        if self
            .live
            .as_ref()
            .is_some_and(|l| l.broken.load(Ordering::Acquire))
        {
            let _ = self.stop();
        }
        if self.live.is_none() {
            self.live = Some(self.start()?);
        }
        self.live.as_mut().ok_or_else(|| start_failed("no helper"))
    }

    fn start(&mut self) -> Result<Live, JobError> {
        let io = (self.launch)().map_err(start_failed)?;
        let (tx, messages) = mpsc::channel();
        let from = io.from;
        std::thread::spawn(move || read_lines(from, tx));
        let hello = match messages.recv_timeout(HELLO) {
            Ok(WorkerMsg::Hello(h)) => h,
            Ok(other) => return Err(start_failed(format!("{} before hello", other.type_name()))),
            Err(_) => return Err(start_failed("no hello within 10 s")),
        };
        let id = hello.id.unwrap_or_default();
        if hello.kind != Some(HelperKind::Codec) || !valid_id(&id) {
            return Err(start_failed(format!(
                "a hello of kind {:?}, id {id:?}: not a codec helper",
                hello.kind
            )));
        }
        let (dir, root) = job_dir(&id, self.opts.slot_bytes).map_err(start_failed)?;
        let mut live = Live {
            _dir: dir,
            root: root.clone(),
            id: id.clone(),
            to: io.to,
            seq: 0,
            end: io.end,
            broken: Arc::default(),
            _messages: messages,
            audit: rings::Audit::new(&root, &id, self.opts.slot_bytes),
        };
        let attach = attach(&root, &id, self.opts.slot_bytes);
        live.send(&HostMsg::Attach(attach)).map_err(start_failed)?;
        Ok(live)
    }

    fn client_opts(&self) -> client::Options {
        client::Options {
            slot_bytes: self.opts.slot_bytes,
            request_timeout: self.opts.request_timeout,
            ..client::Options::default()
        }
    }

    /// The fixtures of `backend`'s decode entries that its own encoder can make (8-bit 4:2:0,
    /// the generated pictures, a key frame every [`GOP`]), and what could not be made, why.
    pub fn fixtures(&mut self, backend: &CodecBackendContribution) -> (Vec<Fixture>, Vec<String>) {
        let (mut set, mut skipped) = (Vec::new(), Vec::new());
        for c in &backend.decode {
            let eight = c.bit_depths.contains(&8) && c.chroma.contains(&CodecChroma::Yuv420);
            let encodes = backend.encode.iter().any(|e| {
                e.codec == c.codec
                    && e.bit_depths.contains(&8)
                    && e.chroma.contains(&CodecChroma::Yuv420)
            });
            if !eight || !encodes {
                skipped.push(format!(
                    "{}: no fixture (made with the backend's own 8-bit 4:2:0 encoder of the codec)",
                    c.codec
                ));
                continue;
            }
            let s = stream(&c.codec, c.profiles.first().cloned());
            match self.encode(&s) {
                Ok(packets) => {
                    if backend.bit_exact {
                        skipped.push(format!(
                            "{}: T3 (the harness has no reference decoder of it)",
                            c.codec
                        ));
                    }
                    set.push(Fixture {
                        name: format!("{}-{}x{}", c.codec, s.width, s.height),
                        stream: s,
                        extradata: Vec::new(),
                        packets,
                        ids: Ids::Pattern,
                        reference: None,
                    });
                }
                Err(e) => skipped.push(format!("{}: its encoder failed ({e})", c.codec)),
            }
        }
        (set, skipped)
    }

    fn encode(&mut self, s: &super::CodecStream) -> Result<Vec<Packet>, JobError> {
        let opts = self.client_opts();
        let live = self.live()?;
        let link = client::CodecPlugin::connect(&live.root, &live.id, opts, CancelToken::new())?;
        let mut config = Map::new();
        config.insert("gop".into(), Value::from(GOP));
        let enc = link.encoder(s, &[], config);
        live.audit.note();
        let mut enc = enc?;
        let frames: Vec<client::Frame> = raw_frames(s)
            .into_iter()
            .map(|f| client::Frame {
                info: f.info,
                data: f.data,
            })
            .collect();
        enc.send(&frames)?;
        enc.flush()?;
        let mut out = Vec::new();
        for _ in 0..=frames.len() * 2 + 8 {
            let (got, eos) = enc.receive(0)?;
            out.extend(got.into_iter().map(|p| Packet {
                info: p.info,
                data: p.data,
            }));
            if eos {
                enc.close()?;
                return Ok(out);
            }
        }
        Err(JobError::new("PLUGIN_PROTOCOL", "the encoder never ended"))
    }
}

impl Subject for PluginSubject {
    fn open(
        &mut self,
        fixture: &Fixture,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Session + '_>, JobError> {
        let opts = self.client_opts();
        let live = self.live()?;
        let broken = Arc::clone(&live.broken);
        let link = client::CodecPlugin::connect(&live.root, &live.id, opts, cancel.clone())?;
        let dec = link.decoder(&fixture.stream, &fixture.extradata, Map::new());
        // The client's epoch, from the request it published (the audit's "no reply to a
        // request never asked").
        live.audit.note();
        let dec = dec.map_err(|e| mark(&broken, e))?;
        Ok(Box::new(PluginSession { dec, broken }))
    }

    fn audit(&mut self) -> Vec<Finding> {
        let mut out = std::mem::take(&mut self.pending);
        if let Some(l) = self.live.as_mut() {
            out.extend(l.audit.check());
        }
        out
    }

    fn stop(&mut self) -> Result<(), JobError> {
        let Some(mut live) = self.live.take() else {
            return Ok(());
        };
        let sent = live.send(&HostMsg::Shutdown {});
        let code = live.end.wait_exit(STOP_WAIT);
        if code.is_none() {
            live.end.kill();
        }
        // Once it has exited: what it left in the rings is final.
        self.pending.extend(live.audit.check());
        match (sent, code) {
            (Ok(()), Some(0)) => Ok(()),
            (_, code) => Err(JobError::new(
                "JOB_NOT_CANCELLED",
                format!("the helper's shutdown ended with {code:?}"),
            )),
        }
    }
}

impl Drop for PluginSubject {
    fn drop(&mut self) {
        if let Some(mut live) = self.live.take() {
            let _ = live.send(&HostMsg::Shutdown {});
            if live.end.wait_exit(STOP_WAIT).is_none() {
                live.end.kill();
            }
        }
    }
}

/// Marks the helper broken on an error that leaves it unusable.
fn mark(broken: &AtomicBool, e: JobError) -> JobError {
    let root = e
        .details
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or(&e.code);
    if matches!(
        root,
        "WORKER_CRASHED" | "WORKER_HUNG" | "PLUGIN_PROTOCOL" | "SHM_REFUSED" | "JOB_CANCELLED"
    ) || e.code == "SHM_REFUSED"
    {
        broken.store(true, Ordering::Release);
    }
    e
}

struct PluginSession {
    dec: client::decode::PluginDecoder,
    broken: Arc<AtomicBool>,
}

impl Session for PluginSession {
    fn caps(&self) -> CodecCaps {
        self.dec.caps().clone()
    }

    fn send(&mut self, packets: &[Packet]) -> Result<(), JobError> {
        let packets: Vec<client::Packet> = packets
            .iter()
            .map(|p| client::Packet {
                info: p.info,
                data: p.data.clone(),
            })
            .collect();
        self.dec.send(&packets).map_err(|e| mark(&self.broken, e))
    }

    fn receive(&mut self) -> Result<(Vec<Frame>, bool), JobError> {
        let (frames, eos) = self.dec.receive(0).map_err(|e| mark(&self.broken, e))?;
        let frames = frames
            .into_iter()
            .map(|f| Frame {
                info: f.info,
                data: f.data,
            })
            .collect();
        Ok((frames, eos))
    }

    fn flush(&mut self) -> Result<(), JobError> {
        self.dec.flush().map_err(|e| mark(&self.broken, e))
    }
}

/// Decodes the helper's stdout into `tx` until it ends or breaks the envelope.
fn read_lines(from: Box<dyn Read + Send>, tx: mpsc::Sender<WorkerMsg>) {
    let mut r = BufReader::new(from);
    let mut buf = Vec::new();
    let mut seq = 1;
    while let Ok(codec::Line::Line) = codec::read_line(&mut r, &mut buf, MAX_LINE) {
        match codec::decode_worker(&buf, seq, true) {
            Ok(Line::Msg(m)) => {
                if tx.send(m).is_err() {
                    return;
                }
            }
            Ok(_) => {}
            Err(_) => return,
        }
        seq += 1;
    }
}

/// A job directory as 5C lays one out for a codec helper: `in/`, `out/` with the two rings at
/// their final size (zero-filled), the helper's temp.
fn job_dir(id: &str, slot_bytes: u64) -> std::io::Result<(tempfile::TempDir, PathBuf)> {
    let dir = tempfile::tempdir()?;
    let root = plugin_root(dir.path())?.join("job");
    for d in [
        "in".to_owned(),
        "out".to_owned(),
        format!("helpers/{id}/tmp"),
    ] {
        std::fs::create_dir_all(root.join(d))?;
    }
    let (req, rep) = client::ring_specs(slot_bytes);
    for (name, spec) in [(request_ring_name(id), req), (reply_ring_name(id), rep)] {
        let bytes = spec
            .file_bytes()
            .ok_or_else(|| std::io::Error::other("ring size"))?;
        std::fs::File::create(job_file(&root, &name))?.set_len(bytes)?;
    }
    Ok((dir, root))
}

/// `dir` canonical, as the host's job directories are (fin-shm refuses a link in a path, and a
/// Windows temp such as `C:\Users\RUNNER~1` names a link-free path only once resolved).
fn plugin_root(dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(dir)
}

fn job_file(root: &Path, name: &str) -> PathBuf {
    name.split('/').fold(root.to_path_buf(), |p, s| p.join(s))
}

/// `attach`: the request ring to read, the reply ring to write, the helper's temp.
fn attach(root: &Path, id: &str, slot_bytes: u64) -> Attach {
    let (req, rep) = client::ring_specs(slot_bytes);
    let grant = |name: String, mode, bytes| FileGrant {
        path: job_file(root, &name),
        name,
        mode,
        bytes,
    };
    Attach {
        job: "codec-profile".into(),
        files: vec![
            grant(request_ring_name(id), FileMode::Read, req.file_bytes()),
            grant(reply_ring_name(id), FileMode::ReadWrite, rep.file_bytes()),
        ],
        dirs: Dirs {
            job: root.to_path_buf(),
            tmp: root.join("helpers").join(id).join("tmp"),
        },
    }
}
