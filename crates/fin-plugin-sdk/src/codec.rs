//! Codec backends (pl §10.1, media §6.5; plan 8H Task 28; feature `files`): the helper side of
//! the process codec protocol ([`fin_plugin_api::protocol::codec`]). A plugin implements
//! [`CodecBackend`] (its decoders, encoders and demuxer) and runs it with [`run`] as the job's
//! codec helper (`fin-jobs` `HelperKind::Codec`): `hello {role: helper}`, `attach`, then
//! requests served from the two rings in the job's `out/` until `shutdown`.
//!
//! The runtime owns the protocol: it finds the rings among the attach's files, bumps the
//! liveness counter every [`ALIVE_MS`] on its own thread (so a slow decode is never taken for a
//! crash), answers each request once, keeps the sessions (at most
//! [`CodecBackend::max_sessions`]), packs outputs into a reply up to the request's `max` and the
//! slot's size (an output that does not fit waits for the next read), and turns every failure
//! into a typed reply. **Files:** `demux.open {file}` names the job's read grant of its one
//! source file (`media:file`); the runtime opens only a read grant of that exact name that is
//! not a ring, through `fin-shm` (no link at any segment, a regular file with one link), and
//! hands the backend the open [`File`], never a path. Anything else is
//! `PLUGIN_PERMISSION_DENIED {perm: media:file, file}`.
//!
//! A backend checks the [`Cancel`] it is given during long work; `shutdown` sets it.

use std::collections::BTreeMap;
use std::fs::File;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use fin_core::CoreError;
use fin_jobs::helper::{Helper, HelperCtx};
use fin_jobs::worker::CancelToken;
use fin_jobs::{Attach, FileGrant, FileMode, HelperKind, JobError};
use fin_plugin_api::protocol::PluginError;
pub use fin_plugin_api::protocol::codec::{
    ALIVE_MS, CodecCaps, CodecKind, CodecOpen, CodecOutput, CodecStream, DemuxStream, FrameFormat,
    FrameInfo, PacketInfo, TimeBase,
};
use fin_plugin_api::protocol::codec::{
    ALIVE_SLOT, REPLY_SLOT, REPLY_SLOTS, REQUEST_SLOT, ReplyHeader, RequestHeader, bounded_error,
    decode_message, encode_header, encode_message, message_bytes, reply_ring_name,
    request_ring_name,
};
use fin_plugin_api::protocol::errors::codes::{
    PLUGIN_COMMAND_FAILED, PLUGIN_OUTPUT_INVALID, PLUGIN_PROTOCOL,
};
use fin_shm::{RingReader, RingSpec, RingWriter, SlotState};

use server::Server;

mod server;

/// The most outputs one reply carries, whatever the request's `max`.
pub const MAX_ITEMS_PER_REPLY: usize = 4096;
const POLL: Duration = Duration::from_millis(1);

/// A packet: its metadata and bytes (`info.bytes` is set from `data` when sent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub info: PacketInfo,
    pub data: Vec<u8>,
}

/// A frame in its session's [`FrameFormat`] (`info.bytes` is set from `data` when sent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub info: FrameInfo,
    pub data: Vec<u8>,
}

/// What a session's next output is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next<T> {
    Item(T),
    /// Nothing until more input (or a flush).
    Pending,
    /// Nothing more, ever (after a flush, or the end of a demuxed file).
    Eos,
}

/// Set by `shutdown`: long work stops and returns [`Cancel::error`].
#[derive(Clone)]
pub struct Cancel(CancelToken);

impl Cancel {
    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }

    /// `JOB_CANCELLED`.
    pub fn error(&self) -> PluginError {
        PluginError::new("JOB_CANCELLED", "the job was cancelled")
    }
}

/// A decode session: packets in, frames out.
pub trait Decoder: Send {
    fn send(&mut self, packet: Packet, cancel: &Cancel) -> Result<(), PluginError>;
    /// No more packets: [`Decoder::next`] then yields everything held, then [`Next::Eos`].
    fn flush(&mut self, cancel: &Cancel) -> Result<(), PluginError>;
    fn next(&mut self, cancel: &Cancel) -> Result<Next<Frame>, PluginError>;
}

/// An encode session: frames in, packets out.
pub trait Encoder: Send {
    fn send(&mut self, frame: Frame, cancel: &Cancel) -> Result<(), PluginError>;
    fn flush(&mut self, cancel: &Cancel) -> Result<(), PluginError>;
    fn next(&mut self, cancel: &Cancel) -> Result<Next<Packet>, PluginError>;
}

/// A demux session over the job's source file.
pub trait Demuxer: Send {
    /// The next packet, or [`Next::Eos`] at the end of the file.
    fn next(&mut self, cancel: &Cancel) -> Result<Next<Packet>, PluginError>;
}

/// An open demuxer and what it found.
pub struct Demuxed {
    pub demuxer: Box<dyn Demuxer>,
    /// The container (`mp4`, `webm`), as the manifest's `demux` names it.
    pub container: String,
    pub streams: Vec<DemuxStream>,
}

/// `PLUGIN_COMMAND_FAILED {reason: unsupported}`: what a backend does not do.
pub fn unsupported(what: &str) -> PluginError {
    PluginError::new(
        PLUGIN_COMMAND_FAILED,
        format!("this backend does not {what}"),
    )
    .with("reason", "unsupported")
}

/// A codec plugin's backend. Each method that the manifest's entry does not declare keeps its
/// default, which refuses with [`unsupported`].
pub trait CodecBackend: Send {
    /// Opens a decoder for `open.stream`; `extradata` is the stream's codec configuration.
    fn decoder(
        &mut self,
        open: &CodecOpen,
        extradata: &[u8],
        cancel: &Cancel,
    ) -> Result<(Box<dyn Decoder>, CodecCaps), PluginError> {
        let _ = (open, extradata, cancel);
        Err(unsupported("decode"))
    }

    fn encoder(
        &mut self,
        open: &CodecOpen,
        extradata: &[u8],
        cancel: &Cancel,
    ) -> Result<(Box<dyn Encoder>, CodecCaps), PluginError> {
        let _ = (open, extradata, cancel);
        Err(unsupported("encode"))
    }

    /// Opens a demuxer over the job's source file, opened read-only by the runtime.
    fn demuxer(&mut self, source: File, cancel: &Cancel) -> Result<Demuxed, PluginError> {
        let _ = (source, cancel);
        Err(unsupported("demux"))
    }

    /// The most sessions open at once; one more is `PLUGIN_COMMAND_FAILED {reason:
    /// sessionLimit}`.
    fn max_sessions(&self) -> usize {
        8
    }
}

/// Runs `backend` as the codec helper `id` over stdin and stdout, and exits.
pub fn run(id: &str, backend: impl CodecBackend + 'static) -> ! {
    fin_jobs::helper::run(CodecHelper::new(id, backend))
}

/// A [`CodecBackend`] as a `fin-jobs` helper (for [`fin_jobs::helper::run_on`]).
pub struct CodecHelper<B> {
    id: String,
    backend: B,
}

impl<B: CodecBackend> CodecHelper<B> {
    pub fn new(id: &str, backend: B) -> CodecHelper<B> {
        CodecHelper {
            id: id.to_owned(),
            backend,
        }
    }
}

fn job_error(e: CoreError) -> JobError {
    JobError::new(e.code, e.message).with_details(e.details)
}

fn protocol(msg: impl Into<String>) -> PluginError {
    PluginError::new(PLUGIN_PROTOCOL, msg).with("reason", "codec")
}

/// The grant called `name` of `attach`, or `PLUGIN_PROTOCOL`.
fn ring_grant<'a>(attach: &'a Attach, name: &str) -> Result<&'a FileGrant, JobError> {
    attach.files.iter().find(|f| f.name == name).ok_or_else(|| {
        JobError::new(
            PLUGIN_PROTOCOL,
            format!("the codec helper was not granted {name}"),
        )
    })
}

/// The reply ring's spec, from the size 5C created it at.
fn reply_spec(grant: &FileGrant) -> Result<RingSpec, JobError> {
    let bad = || JobError::new(PLUGIN_PROTOCOL, "the reply ring has no usable size");
    let size = grant.bytes.ok_or_else(bad)?;
    let one = RingSpec {
        slot_bytes: 1,
        slots: REPLY_SLOTS,
    };
    let offset = one.layout().map_err(|_| bad())?.data_offset;
    let spec = RingSpec {
        slot_bytes: size.checked_sub(offset).ok_or_else(bad)? / u64::from(REPLY_SLOTS),
        slots: REPLY_SLOTS,
    };
    (spec.file_bytes() == Some(size))
        .then_some(spec)
        .ok_or_else(bad)
}

/// Bumps the liveness slot until dropped.
struct Alive {
    stop: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Alive {
    fn start(ring: Arc<Mutex<RingWriter>>) -> Result<Alive, JobError> {
        // Publish the first liveness tick synchronously before serving requests, so a helper
        // that answers early calls and crashes before the heartbeat thread is scheduled has
        // already left `start_grace`.
        let mut n: u64 = 1;
        ring.lock()
            .map_err(|_| JobError::new(PLUGIN_PROTOCOL, "the reply ring's lock is poisoned"))?
            .write_slot(ALIVE_SLOT, &n.to_le_bytes())
            .map_err(job_error)?;
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let signal = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let (lock, cv) = &*signal;
            let mut stopped = match lock.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            while !*stopped {
                let (g, _) = match cv.wait_timeout(stopped, Duration::from_millis(ALIVE_MS)) {
                    Ok(r) => r,
                    Err(e) => e.into_inner(),
                };
                stopped = g;
                if *stopped {
                    return;
                }
                n += 1;
                if let Ok(mut w) = ring.lock()
                    && w.write_slot(ALIVE_SLOT, &n.to_le_bytes()).is_err()
                {
                    return;
                }
            }
        });
        Ok(Alive {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Alive {
    fn drop(&mut self) {
        let (lock, cv) = &*self.stop;
        let mut stopped = match lock.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        *stopped = true;
        cv.notify_all();
        drop(stopped);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl<B: CodecBackend> Helper for CodecHelper<B> {
    fn kind(&self) -> HelperKind {
        HelperKind::Codec
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn run(&mut self, attach: &Attach, ctx: &mut HelperCtx<'_>) -> Result<(), JobError> {
        let cancel = Cancel(ctx.cancel_token());
        let req_name = request_ring_name(&self.id);
        let reply_name = reply_ring_name(&self.id);
        let requests = ring_grant(attach, &req_name)?.clone();
        let reply = ring_grant(attach, &reply_name)?;
        let spec = reply_spec(reply)?;
        let writer = RingWriter::open_sized(&reply.path, spec, spec.file_bytes().unwrap_or(0))
            .map_err(job_error)?;
        let writer = Arc::new(Mutex::new(writer));
        let _alive = Alive::start(Arc::clone(&writer))?;
        let mut server = Server {
            backend: &mut self.backend,
            sessions: BTreeMap::new(),
            next: 1,
            sources: attach
                .files
                .iter()
                .filter(|f| f.mode == FileMode::Read && f.name != req_name && f.name != reply_name)
                .cloned()
                .collect(),
            budget: spec.slot_bytes,
            cancel: cancel.clone(),
        };
        let mut reader: Option<RingReader> = None;
        let mut last = None;
        let mut buf = Vec::new();
        while !cancel.is_cancelled() {
            let Some(r) = reader.as_mut() else {
                match RingReader::open_untrusted(&requests.path, spec.file_bytes().unwrap_or(0)) {
                    Ok(r) => reader = Some(r),
                    // 5C made the file; the worker has not written its header yet.
                    Err(e) if e.details["reason"] == "header" => std::thread::sleep(POLL),
                    Err(e) => return Err(job_error(e)),
                }
                continue;
            };
            if !matches!(
                r.read_slot(REQUEST_SLOT, &mut buf).map_err(job_error)?,
                SlotState::Ready { .. }
            ) {
                std::thread::sleep(POLL);
                continue;
            }
            let (header, payload) = decode_message::<RequestHeader>(&buf)
                .map_err(|e| JobError::new(PLUGIN_PROTOCOL, format!("a request: {e}")))?;
            if last == Some((header.epoch, header.id)) {
                std::thread::sleep(POLL);
                continue;
            }
            last = Some((header.epoch, header.id));
            let (result, error, parts) = match server.handle(header.request, payload) {
                Ok((out, parts)) => (Some(out), None, parts),
                Err(e) => (None, Some(bounded_error(e)), Vec::new()),
            };
            let reply = ReplyHeader {
                epoch: header.epoch,
                id: header.id,
                result,
                error,
            };
            write_reply(&writer, reply, &parts, spec.slot_bytes)?;
        }
        Ok(())
    }
}

/// Writes `reply`. One that does not fit (an error too large for a header, or outputs over the
/// header or the slot, which [`server`]'s budget prevents) goes as a bounded error instead, so
/// a reply never ends the helper.
fn write_reply(
    writer: &Mutex<RingWriter>,
    reply: ReplyHeader,
    parts: &[Vec<u8>],
    slot_bytes: u64,
) -> Result<(), JobError> {
    let internal = |m: String| JobError::new(PLUGIN_PROTOCOL, m);
    let payload: u64 = parts.iter().map(|p| p.len() as u64).sum();
    let fits = encode_header(&reply)
        .map_err(|e| e.to_string())
        .and_then(|json| {
            let len = message_bytes(&json, payload);
            if len > slot_bytes {
                Err(format!(
                    "a reply of {len} bytes is over the slot of {slot_bytes}"
                ))
            } else {
                Ok(json)
            }
        });
    let (json, parts) = match fits {
        Ok(json) => (json, parts),
        Err(why) => {
            let error = match reply.error {
                Some(e) => e,
                None => PluginError::new(PLUGIN_OUTPUT_INVALID, why).with("reason", "size"),
            };
            let bounded = ReplyHeader {
                result: None,
                error: Some(bounded_error(error)),
                ..reply
            };
            let json = encode_header(&bounded).map_err(|e| internal(e.to_string()))?;
            (json, &[][..])
        }
    };
    let len = message_bytes(&json, parts.iter().map(|p| p.len() as u64).sum());
    let slices: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    let mut w = writer
        .lock()
        .map_err(|_| internal("the reply ring's lock is poisoned".into()))?;
    w.write_slot_with(REPLY_SLOT, len, |out| encode_message(&json, &slices, out))
        .map_err(job_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alive_writes_first_tick_synchronously() {
        let dir = tempfile::tempdir().unwrap();
        let path = std::fs::canonicalize(dir.path())
            .unwrap()
            .join("reply.ring");
        let spec = RingSpec {
            slot_bytes: 64 * 1024,
            slots: REPLY_SLOTS,
        };
        let cap = spec.file_bytes().unwrap();
        std::fs::File::create(&path).unwrap().set_len(cap).unwrap();
        let writer = RingWriter::open_sized(&path, spec, cap).unwrap();
        let alive = Alive::start(Arc::new(Mutex::new(writer))).unwrap();
        // Drop immediately so the background thread stops before its first tick; the slot must
        // already hold the initial tick written synchronously in `Alive::start`.
        drop(alive);
        let mut reader = RingReader::open_untrusted(&path, cap).unwrap();
        let mut buf = Vec::new();
        let state = reader.read_slot(ALIVE_SLOT, &mut buf).unwrap();
        assert!(
            matches!(state, SlotState::Ready { len: 8, .. }),
            "expected ALIVE_SLOT written before Alive::start returns, got {state:?}"
        );
        assert!(u64::from_le_bytes(buf.try_into().unwrap()) >= 1);
    }
}
