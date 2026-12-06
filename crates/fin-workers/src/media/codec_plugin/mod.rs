//! The process codec backend's client (pl §10.1, media §6.5; plan 8H Task 28): the media worker
//! talks to the job's codec helper (`fin-jobs` `HelperKind::Codec`, spawned and attached by
//! finisherd's `jobs/helpers.ts` before the worker starts) through two `fin-shm` rings in the
//! job's `out/` that 5C created at their final size ([`ring_specs`]): it writes requests into
//! the request ring and reads replies from the helper's ring, never mapping it
//! ([`RingReader::open_untrusted`]). The protocol is [`fin_plugin_api::protocol::codec`]'s:
//! lockstep, one request in flight, so reading a reply releases both rings' slots.
//!
//! Sessions: [`CodecPlugin::decoder`] ([`decode`]), [`CodecPlugin::encoder`] ([`encode`]) and
//! [`CodecPlugin::demuxer`] ([`demux`]), the last over the job's one source file, named by its
//! read grant (`media:file`): the helper opens only that grant, so the worker never hands it a
//! path. A session is closed by `close`, or by its drop.
//!
//! **Failures are typed and final.** A reply's error is `HELPER_FAILED {helper, code}` with the
//! helper's code (its message kept); a helper whose liveness counter stops for
//! [`Options::stale`] (or never starts within [`Options::start_grace`]) is gone:
//! `HELPER_FAILED {code: WORKER_CRASHED}`; one that stays alive but does not answer within
//! [`Options::request_timeout`] `HELPER_FAILED {code: WORKER_HUNG}`; a reply that breaks the
//! protocol `HELPER_FAILED {code: PLUGIN_PROTOCOL}`; the job's cancel `JOB_CANCELLED` within
//! a poll (well under 2 s). A reply's error answers its call only; after any of the others the
//! link is broken: every later call answers the same error at once, and no session sends
//! `close` on drop.
// Task 31 opens plugin backends through it (the capability report's `VendorClass::Plugin`);
// until then only the tests drive it.
#![allow(
    dead_code,
    reason = "Task 31 calls the client; the tests drive it until then"
)]

// `pub(crate)`: the `codec` conformance profile (`fin-plugin-test`, Tasks 29 and 30), which
// includes this module, names the session types (`decode::PluginDecoder`,
// `encode::PluginEncoder`).
pub(crate) mod decode;
mod demux;
pub(crate) mod encode;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use fin_core::CoreError;
use fin_jobs::JobError;
use fin_jobs::worker::CancelToken;
use fin_plugin_api::protocol::PluginError;
use fin_plugin_api::protocol::codec::{
    ALIVE_SLOT, ALIVE_STALE_MS, CODEC_PROTOCOL, CodecOutput, CodecRequest, HEADER_BASE_BYTES,
    MAX_HEADER_BYTES, MIN_SLOT_BYTES, REPLY_SLOT, REPLY_SLOTS, REQUEST_SLOT, REQUEST_SLOTS,
    ReplyHeader, RequestHeader, decode_message, encode_header, encode_message, item_header_bytes,
    message_bytes, payload_matches, reply_ring_name, request_ring_name,
};
pub use fin_plugin_api::protocol::codec::{FrameInfo, PacketInfo};
use fin_shm::{JobDir, RingReader, RingSpec, RingWriter, SlotState};

/// The longest sleep between two reads of the reply ring.
const POLL: Duration = Duration::from_millis(1);

/// A packet: its metadata and bytes (`info.bytes` is set from `data` when sent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub info: PacketInfo,
    pub data: Vec<u8>,
}

/// A frame in its session's format (`info.bytes` is set from `data` when sent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub info: FrameInfo,
    pub data: Vec<u8>,
}

/// The rings' shapes for slots of `slot_bytes`: (requests, replies). 5C creates both files at
/// these specs' sizes.
pub fn ring_specs(slot_bytes: u64) -> (RingSpec, RingSpec) {
    (
        RingSpec {
            slot_bytes,
            slots: REQUEST_SLOTS,
        },
        RingSpec {
            slot_bytes,
            slots: REPLY_SLOTS,
        },
    )
}

/// The client's limits.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Both rings' slot size; at least [`MIN_SLOT_BYTES`].
    pub slot_bytes: u64,
    /// How long a request may wait for its reply while the helper is alive.
    pub request_timeout: Duration,
    /// How long the helper has to bump its liveness counter for the first time.
    pub start_grace: Duration,
    /// A liveness counter unchanged for this long is a helper that is gone.
    pub stale: Duration,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            slot_bytes: 8 << 20,
            request_timeout: Duration::from_secs(30),
            start_grace: Duration::from_secs(10),
            stale: Duration::from_millis(ALIVE_STALE_MS),
        }
    }
}

fn shm(e: CoreError) -> JobError {
    JobError::new(e.code, e.message).with_details(e.details)
}

/// `HELPER_FAILED {helper, code}`.
fn helper_failed(helper: &str, code: &str, message: impl std::fmt::Display) -> JobError {
    JobError::new(
        "HELPER_FAILED",
        format!("the codec helper {helper} failed: {message}"),
    )
    .with_details(serde_json::json!({ "helper": helper, "code": code }))
}

/// A session's end: the first error a call on it answered. The helper ends a session on its
/// backend's error (the SDK's `server`), and a reply the client refuses has lost its items, so
/// every later call on the session, `send(&[])` included, answers that error until `close`.
#[derive(Default)]
struct Ended(Option<JobError>);

impl Ended {
    /// The broken link's error first (it answers every later call), then the session's own.
    fn check(&self, plugin: &CodecPlugin) -> Result<(), JobError> {
        if let Some(e) = &plugin.lock()?.broken {
            return Err(e.clone());
        }
        match &self.0 {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    fn keep<T>(&mut self, r: Result<T, JobError>) -> Result<T, JobError> {
        if let Err(e) = &r {
            self.0.get_or_insert_with(|| e.clone());
        }
        r
    }
}

/// A reply: the helper's result and payload, or its error (which leaves the link usable).
type Answer = Result<(CodecOutput, Vec<u8>), JobError>;

/// The liveness counter's last change.
struct Alive {
    seq: u64,
    since: Instant,
    seen: bool,
}

/// The rings and the request in flight.
struct Link {
    helper: String,
    opts: Options,
    cancel: CancelToken,
    requests: RingWriter,
    reply_path: PathBuf,
    replies: Option<RingReader>,
    epoch: u64,
    next: u64,
    alive: Alive,
    started: Instant,
    broken: Option<JobError>,
    buf: Vec<u8>,
}

/// A path under the job directory from a job file's name (`out/codec-<id>.requests`).
fn job_path(root: &Path, name: &str) -> PathBuf {
    name.split('/').fold(root.to_path_buf(), |p, s| p.join(s))
}

/// An epoch no earlier client of these rings had: the clock and this process.
fn epoch() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    nanos ^ (u64::from(std::process::id()) << 32)
}

impl Link {
    fn fail(&mut self, e: JobError) -> JobError {
        self.broken = Some(e.clone());
        e
    }

    /// Sends `request` with its payload `parts`; answers the reply's result and payload.
    fn call(
        &mut self,
        request: CodecRequest,
        parts: &[&[u8]],
    ) -> Result<(CodecOutput, Vec<u8>), JobError> {
        if let Some(e) = &self.broken {
            return Err(e.clone());
        }
        self.next += 1;
        let header = RequestHeader {
            v: CODEC_PROTOCOL,
            epoch: self.epoch,
            id: self.next,
            request,
        };
        let json = encode_header(&header)
            .map_err(|e| JobError::new("INTERNAL", format!("a codec request: {e}")))?;
        let payload: u64 = parts.iter().map(|p| p.len() as u64).sum();
        let len = message_bytes(&json, payload);
        if len > self.opts.slot_bytes {
            return Err(self.over_slot(len));
        }
        let written = self
            .requests
            .write_slot_with(REQUEST_SLOT, len, |out| encode_message(&json, parts, out));
        if let Err(e) = written {
            return Err(self.fail(shm(e)));
        }
        // The helper's own error answers this call only; a broken link answers every later one.
        match self.wait(header.id) {
            Ok(answer) => answer,
            Err(e) => Err(self.fail(e)),
        }
    }

    /// `SHM_REFUSED {file, reason: overCap}`: one item is larger than a slot.
    fn over_slot(&self, len: u64) -> JobError {
        let file = request_ring_name(&self.helper);
        JobError::new(
            "SHM_REFUSED",
            format!(
                "a codec request of {len} bytes is over the ring's slot of {}",
                self.opts.slot_bytes
            ),
        )
        .with_details(serde_json::json!({ "file": file, "reason": "overCap" }))
    }

    fn wait(&mut self, id: u64) -> Result<Answer, JobError> {
        let asked = Instant::now();
        loop {
            if self.cancel.is_cancelled() {
                return Err(JobError::cancelled());
            }
            if let Some(reply) = self.read_reply(id)? {
                self.note_reply()?;
                return Ok(reply);
            }
            self.check_alive(asked)?;
            std::thread::sleep(POLL);
        }
    }

    fn reader(&mut self) -> Result<Option<&mut RingReader>, JobError> {
        if self.replies.is_none() {
            let cap = ring_specs(self.opts.slot_bytes).1.file_bytes().unwrap_or(0);
            match RingReader::open_untrusted(&self.reply_path, cap) {
                Ok(r) => self.replies = Some(r),
                // 5C made the file; the helper has not written its header yet.
                Err(e) if e.details["reason"] == "header" => return Ok(None),
                Err(e) => return Err(shm(e)),
            }
        }
        Ok(self.replies.as_mut())
    }

    fn read_reply(&mut self, id: u64) -> Result<Option<Answer>, JobError> {
        let mut buf = std::mem::take(&mut self.buf);
        let state = match self.reader()? {
            Some(r) => r.read_slot(REPLY_SLOT, &mut buf).map_err(shm)?,
            None => SlotState::Empty,
        };
        let out = match state {
            SlotState::Ready { .. } => self.decode_reply(id, &buf),
            _ => Ok(None),
        };
        self.buf = buf;
        out
    }

    fn decode_reply(&self, id: u64, slot: &[u8]) -> Result<Option<Answer>, JobError> {
        let protocol = |m: String| helper_failed(&self.helper, "PLUGIN_PROTOCOL", m);
        let (header, payload) = decode_message::<ReplyHeader>(slot)
            .map_err(|e| protocol(format!("a reply that does not decode: {e}")))?;
        if (header.epoch, header.id) != (self.epoch, id) {
            // A reply to an earlier request or client: the one asked for is still to come.
            return Ok(None);
        }
        match (header.result, header.error) {
            (Some(out), None) if payload_matches(out.payload_bytes(), payload) => {
                Ok(Some(Ok((out, payload.to_vec()))))
            }
            (Some(_), None) => Err(protocol("a reply whose payload is not its items".into())),
            (None, Some(e)) => Ok(Some(Err(self.reply_error(e)))),
            _ => Err(protocol(
                "a reply with both or neither of result and error".into(),
            )),
        }
    }

    fn reply_error(&self, e: PluginError) -> JobError {
        if e.code == "JOB_CANCELLED" {
            return JobError::cancelled();
        }
        helper_failed(&self.helper, &e.code, format!("{}: {}", e.code, e.message))
    }

    /// Reads `ALIVE_SLOT` and refreshes `self.alive` when its sequence moved.
    fn sample_alive(&mut self, now: Instant) -> Result<(), JobError> {
        let mut buf = std::mem::take(&mut self.buf);
        let state = match self.reader()? {
            Some(r) => r.read_slot(ALIVE_SLOT, &mut buf).map_err(shm)?,
            None => SlotState::Empty,
        };
        self.buf = buf;
        if let SlotState::Ready { seq, .. } = state
            && (!self.alive.seen || seq != self.alive.seq)
        {
            self.alive = Alive {
                seq,
                since: now,
                seen: true,
            };
        }
        Ok(())
    }

    /// A reply proves the helper is past startup: sample `ALIVE_SLOT` and leave `start_grace`
    /// behind so a crash right after an early reply fails at `stale`, not `start_grace`.
    fn note_reply(&mut self) -> Result<(), JobError> {
        let now = Instant::now();
        self.sample_alive(now)?;
        if !self.alive.seen {
            self.alive = Alive {
                seq: 0,
                since: now,
                seen: true,
            };
        }
        Ok(())
    }

    /// `WORKER_CRASHED` once the liveness counter stopped, `WORKER_HUNG` once the request is
    /// older than its timeout.
    fn check_alive(&mut self, asked: Instant) -> Result<(), JobError> {
        let now = Instant::now();
        self.sample_alive(now)?;
        let gone = if self.alive.seen {
            now.duration_since(self.alive.since.max(asked)) > self.opts.stale
        } else {
            now.duration_since(self.started) > self.opts.start_grace
        };
        if gone {
            return Err(helper_failed(
                &self.helper,
                "WORKER_CRASHED",
                "it stopped (its liveness counter no longer moves)",
            ));
        }
        if now.duration_since(asked) > self.opts.request_timeout {
            return Err(helper_failed(
                &self.helper,
                "WORKER_HUNG",
                format!("no reply within {:?}", self.opts.request_timeout),
            ));
        }
        Ok(())
    }
}

/// A connection to the job's codec helper. Clones share it; calls take turns.
#[derive(Clone)]
pub struct CodecPlugin {
    link: Arc<Mutex<Link>>,
}

impl CodecPlugin {
    /// Connects to the helper `helper` of the job at `job_dir` (its rings, by
    /// [`request_ring_name`] and [`reply_ring_name`]); `cancel` is the job's.
    pub fn connect(
        job_dir: &Path,
        helper: &str,
        opts: Options,
        cancel: CancelToken,
    ) -> Result<CodecPlugin, JobError> {
        if opts.slot_bytes < MIN_SLOT_BYTES {
            return Err(JobError::new(
                "INTERNAL",
                format!("codec rings need slots of {MIN_SLOT_BYTES} bytes at least"),
            ));
        }
        let dir = JobDir::resolve(job_dir).map_err(shm)?;
        let (req, _) = ring_specs(opts.slot_bytes);
        let path = job_path(&dir.root, &request_ring_name(helper));
        let requests =
            RingWriter::open_sized(&path, req, req.file_bytes().unwrap_or(0)).map_err(shm)?;
        let now = Instant::now();
        let link = Link {
            helper: helper.to_owned(),
            opts,
            cancel,
            requests,
            reply_path: job_path(&dir.root, &reply_ring_name(helper)),
            replies: None,
            epoch: epoch(),
            next: 0,
            alive: Alive {
                seq: 0,
                since: now,
                seen: false,
            },
            started: now,
            broken: None,
            buf: Vec::new(),
        };
        Ok(CodecPlugin {
            link: Arc::new(Mutex::new(link)),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Link>, JobError> {
        self.link
            .lock()
            .map_err(|_| JobError::new("INTERNAL", "the codec link's lock is poisoned"))
    }

    fn call(
        &self,
        request: CodecRequest,
        parts: &[&[u8]],
    ) -> Result<(CodecOutput, Vec<u8>), JobError> {
        self.lock()?.call(request, parts)
    }

    /// The batches of `items` that fit one request each: their bytes (`size`) in the slot and
    /// their metadata (`meta`, as sent) in a header. A broken link answers its error first.
    fn batches<T, M: serde::Serialize>(
        &self,
        items: &[T],
        size: impl Fn(&T) -> u64,
        meta: impl Fn(&T) -> M,
    ) -> Result<Vec<usize>, JobError> {
        let link = self.lock()?;
        if let Some(e) = &link.broken {
            return Err(e.clone());
        }
        let slot = link.opts.slot_bytes;
        let base = HEADER_BASE_BYTES + 4;
        let mut out = Vec::new();
        let (mut n, mut used, mut header) = (0usize, base, HEADER_BASE_BYTES);
        for item in items {
            let info = item_header_bytes(&meta(item));
            let need = size(item) + info;
            if need + base > slot {
                return Err(link.over_slot(need + base));
            }
            if n > 0 && (used + need > slot || header + info > u64::from(MAX_HEADER_BYTES)) {
                out.push(n);
                (n, used, header) = (0, base, HEADER_BASE_BYTES);
            }
            n += 1;
            used += need;
            header += info;
        }
        if n > 0 {
            out.push(n);
        }
        Ok(out)
    }

    /// Closes `session` unless the link is broken (a drop's best effort).
    fn close_quietly(&self, session: u32) {
        let broken = match self.lock() {
            Ok(l) => l.broken.is_some(),
            Err(_) => true,
        };
        if !broken {
            let close = fin_plugin_api::protocol::CodecSession { session };
            let _ = self.call(CodecRequest::Close(close), &[]);
        }
    }

    fn helper(&self) -> String {
        self.lock().map(|l| l.helper.clone()).unwrap_or_default()
    }
}

/// The reply was not the kind the request asks for.
fn unexpected(plugin: &CodecPlugin, method: &str, got: &CodecOutput) -> JobError {
    let e = helper_failed(
        &plugin.helper(),
        "PLUGIN_PROTOCOL",
        format!("{method} answered {got:?}"),
    );
    if let Ok(mut l) = plugin.lock() {
        l.broken = Some(e.clone());
    }
    e
}

/// Splits `payload` into the parts `sizes` declares (their sum is its length, checked).
fn split(payload: &[u8], sizes: impl Iterator<Item = u32>) -> Vec<Vec<u8>> {
    let mut at = 0usize;
    sizes
        .map(|n| {
            let part = payload[at..at + n as usize].to_vec();
            at += n as usize;
            part
        })
        .collect()
}
