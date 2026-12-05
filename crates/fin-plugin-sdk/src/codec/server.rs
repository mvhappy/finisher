//! The sessions of a codec helper and the requests that reach them ([`super`]'s runtime).
//!
//! **A backend error ends its session.** An error from a session's backend (its `send`, `next`
//! or `flush`) may come after part of a batch went in or part of a reply came out; neither can
//! be undone or reported item by item, so the session is terminal from then on: every later
//! call on it answers the same error (`PLUGIN_COMMAND_FAILED`-class, as the backend gave it),
//! until `codec.close`. The helper and its other sessions go on; a new session may be opened.

use std::collections::BTreeMap;
use std::fs::File;

use fin_jobs::FileGrant;
use fin_plugin_api::protocol::PluginError;
use fin_plugin_api::protocol::codec::{
    CodecFrames, CodecPackets, CodecRequest, HEADER_BASE_BYTES, MAX_HEADER_BYTES, ReplyHeader,
    encode_header, item_header_bytes, message_bytes, payload_matches,
};
use fin_plugin_api::protocol::errors::codes::{
    PLUGIN_COMMAND_FAILED, PLUGIN_OUTPUT_INVALID, PLUGIN_PERMISSION_DENIED,
};

use super::{
    Cancel, CodecBackend, CodecKind, CodecOutput, Decoder, Demuxer, Encoder, Frame,
    MAX_ITEMS_PER_REPLY, Next, Packet, protocol,
};
use crate::files::error_from_shm;

pub(super) enum Session {
    Decode {
        codec: Box<dyn Decoder>,
        held: Option<Frame>,
    },
    Encode {
        codec: Box<dyn Encoder>,
        held: Option<Packet>,
    },
    Demux {
        demuxer: Box<dyn Demuxer>,
        held: Option<Packet>,
    },
}

/// An open session, and the backend error that ended it.
pub(super) struct Open {
    session: Session,
    ended: Option<PluginError>,
}

/// `r`, ending the session when it is a backend's error.
fn ending<T>(ended: &mut Option<PluginError>, r: Result<T, PluginError>) -> Result<T, PluginError> {
    if let Err(e) = &r {
        *ended = Some(e.clone());
    }
    r
}

pub(super) struct Server<'a, B> {
    pub(super) backend: &'a mut B,
    pub(super) sessions: BTreeMap<u32, Open>,
    pub(super) next: u32,
    pub(super) sources: Vec<FileGrant>,
    pub(super) budget: u64,
    pub(super) cancel: Cancel,
}

type Handled = (CodecOutput, Vec<Vec<u8>>);

/// Splits `payload` into `sizes`' parts.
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

impl<B: CodecBackend> Server<'_, B> {
    pub(super) fn handle(
        &mut self,
        request: CodecRequest,
        payload: &[u8],
    ) -> Result<Handled, PluginError> {
        if !payload_matches(request.payload_bytes(), payload) {
            return Err(protocol(format!(
                "{} carries {} payload bytes, not {}",
                request.method(),
                payload.len(),
                request.payload_bytes()
            )));
        }
        let cancel = self.cancel.clone();
        match request {
            CodecRequest::Open(open) => {
                self.room()?;
                let session = match open.kind {
                    CodecKind::Decode => {
                        let (codec, caps) = self.backend.decoder(&open, payload, &cancel)?;
                        (Session::Decode { codec, held: None }, caps)
                    }
                    CodecKind::Encode => {
                        let (codec, caps) = self.backend.encoder(&open, payload, &cancel)?;
                        (Session::Encode { codec, held: None }, caps)
                    }
                };
                let id = self.insert(session.0);
                let out = CodecOutput::Opened {
                    session: id,
                    caps: session.1,
                };
                self.kept(id, out)
            }
            CodecRequest::DemuxOpen(open) => {
                self.room()?;
                let file = self.source(&open.file)?;
                let d = self.backend.demuxer(file, &cancel)?;
                let id = self.insert(Session::Demux {
                    demuxer: d.demuxer,
                    held: None,
                });
                let out = CodecOutput::DemuxOpened {
                    session: id,
                    container: d.container,
                    streams: d.streams,
                };
                self.kept(id, out)
            }
            CodecRequest::Packets(p) => self.packets(p, payload),
            CodecRequest::Frames(f) => self.frames(f, payload),
            CodecRequest::DemuxRead(r) => {
                let budget = self.budget;
                let Open { session, ended } = self.session(r.session)?;
                match session {
                    Session::Demux { demuxer, held } => {
                        let drained = drain(held, r.max, budget, |c| demuxer.next(c), &cancel);
                        let (packets, eos) = ending(ended, drained)?;
                        Ok(packets_out(packets, eos))
                    }
                    _ => Err(protocol("demux.read of a codec session")),
                }
            }
            CodecRequest::Flush(s) => {
                let Open { session, ended } = self.session(s.session)?;
                let flushed = match session {
                    Session::Decode { codec, .. } => codec.flush(&cancel),
                    Session::Encode { codec, .. } => codec.flush(&cancel),
                    Session::Demux { .. } => Ok(()),
                };
                ending(ended, flushed)?;
                Ok((CodecOutput::Done {}, Vec::new()))
            }
            CodecRequest::Close(s) => {
                self.sessions
                    .remove(&s.session)
                    .ok_or_else(|| unknown(s.session))?;
                Ok((CodecOutput::Done {}, Vec::new()))
            }
        }
    }

    fn packets(&mut self, p: CodecPackets, payload: &[u8]) -> Result<Handled, PluginError> {
        let (cancel, budget) = (self.cancel.clone(), self.budget);
        let Open { session, ended } = self.session(p.session)?;
        match session {
            Session::Decode { codec, .. } => {
                let count = p.packets.len() as u32;
                let data = split(payload, p.packets.iter().map(|i| i.bytes));
                let sent = p
                    .packets
                    .into_iter()
                    .zip(data)
                    .try_for_each(|(info, data)| codec.send(Packet { info, data }, &cancel));
                ending(ended, sent)?;
                Ok((CodecOutput::Accepted { count }, Vec::new()))
            }
            Session::Encode { codec, held } => {
                let drained = drain(held, p.max, budget, |c| codec.next(c), &cancel);
                let (packets, eos) = ending(ended, drained)?;
                Ok(packets_out(packets, eos))
            }
            Session::Demux { .. } => Err(protocol("codec.packets of a demux session")),
        }
    }

    fn frames(&mut self, f: CodecFrames, payload: &[u8]) -> Result<Handled, PluginError> {
        let (cancel, budget) = (self.cancel.clone(), self.budget);
        let Open { session, ended } = self.session(f.session)?;
        match session {
            Session::Encode { codec, .. } => {
                let count = f.frames.len() as u32;
                let data = split(payload, f.frames.iter().map(|i| i.bytes));
                let sent = f
                    .frames
                    .into_iter()
                    .zip(data)
                    .try_for_each(|(info, data)| codec.send(Frame { info, data }, &cancel));
                ending(ended, sent)?;
                Ok((CodecOutput::Accepted { count }, Vec::new()))
            }
            Session::Decode { codec, held } => {
                let drained = drain(held, f.max, budget, |c| codec.next(c), &cancel);
                let (frames, eos) = ending(ended, drained)?;
                let (infos, data) = frames.into_iter().map(|f| (f.info, f.data)).unzip();
                Ok((CodecOutput::Frames { frames: infos, eos }, data))
            }
            Session::Demux { .. } => Err(protocol("codec.frames of a demux session")),
        }
    }

    /// The reply of a new session `id`, which is kept only when that reply fits a header and
    /// the slot: one that does not cannot reach the client, which could never close it.
    fn kept(&mut self, id: u32, out: CodecOutput) -> Result<Handled, PluginError> {
        let reply = ReplyHeader {
            epoch: u64::MAX,
            id: u64::MAX,
            result: Some(out),
            error: None,
        };
        let fits = encode_header(&reply).is_ok_and(|json| message_bytes(&json, 0) <= self.budget);
        if !fits {
            self.sessions.remove(&id);
            return Err(PluginError::new(
                PLUGIN_OUTPUT_INVALID,
                "the new session's reply is over a header or the ring's slot",
            )
            .with("reason", "size"));
        }
        let out = reply.result.unwrap_or(CodecOutput::Done {});
        Ok((out, Vec::new()))
    }

    fn room(&self) -> Result<(), PluginError> {
        if self.sessions.len() >= self.backend.max_sessions() {
            return Err(PluginError::new(
                PLUGIN_COMMAND_FAILED,
                format!("{} sessions are open already", self.sessions.len()),
            )
            .with("reason", "sessionLimit"));
        }
        Ok(())
    }

    fn insert(&mut self, session: Session) -> u32 {
        let id = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        self.sessions.insert(
            id,
            Open {
                session,
                ended: None,
            },
        );
        id
    }

    /// Open session `id`, or the error that ended it.
    fn session(&mut self, id: u32) -> Result<&mut Open, PluginError> {
        let open = self.sessions.get_mut(&id).ok_or_else(|| unknown(id))?;
        match &open.ended {
            Some(e) => Err(e.clone()),
            None => Ok(open),
        }
    }

    /// The job's read grant `name` of its source file, opened through `fin-shm`. The job grants
    /// a codec helper one source file (`media:file`) besides its rings; with any other read
    /// grant beside it, which one the job meant is unknown, so none is opened.
    fn source(&self, name: &str) -> Result<File, PluginError> {
        let only = match self.sources.as_slice() {
            [g] => Some(g),
            _ => None,
        };
        let Some(g) = only.filter(|g| g.name == name) else {
            return Err(PluginError::new(
                PLUGIN_PERMISSION_DENIED,
                format!(
                    "{name:?} is not the job's one granted source file ({} granted)",
                    self.sources.len()
                ),
            )
            .with("perm", "media:file")
            .with("file", name));
        };
        fin_shm::checked_open(&g.path, g.bytes.unwrap_or(u64::MAX))
            .map_err(|e| error_from_shm(e, name, true))
    }
}

fn unknown(id: u32) -> PluginError {
    protocol(format!("no session {id} is open")).with("session", id)
}

fn packets_out(packets: Vec<Packet>, eos: bool) -> Handled {
    let (infos, data) = packets.into_iter().map(|p| (p.info, p.data)).unzip();
    (
        CodecOutput::Packets {
            packets: infos,
            eos,
        },
        data,
    )
}

/// What can travel in a reply: its bytes, its metadata's `bytes` field and its metadata's size.
trait Output {
    fn size(&self) -> u64;
    fn stamp(&mut self);
    fn meta_bytes(&self) -> u64;
}

impl Output for Frame {
    fn size(&self) -> u64 {
        self.data.len() as u64
    }
    fn stamp(&mut self) {
        self.info.bytes = self.data.len() as u32;
    }
    fn meta_bytes(&self) -> u64 {
        item_header_bytes(&self.info)
    }
}

impl Output for Packet {
    fn size(&self) -> u64 {
        self.data.len() as u64
    }
    fn stamp(&mut self) {
        self.info.bytes = self.data.len() as u32;
    }
    fn meta_bytes(&self) -> u64 {
        item_header_bytes(&self.info)
    }
}

/// Outputs for one reply: at most `max` (0: as many as fit), what fits in a `slot` and what
/// fits in a header ([`MAX_HEADER_BYTES`]); one that does not fit is held for the next read. The
/// second value is end of stream. On an error, the outputs taken so far are lost with it: the
/// caller ends the session ([`ending`]).
fn drain<T: Output>(
    held: &mut Option<T>,
    max: u32,
    slot: u64,
    mut next: impl FnMut(&Cancel) -> Result<Next<T>, PluginError>,
    cancel: &Cancel,
) -> Result<(Vec<T>, bool), PluginError> {
    let max = if max == 0 {
        MAX_ITEMS_PER_REPLY
    } else {
        (max as usize).min(MAX_ITEMS_PER_REPLY)
    };
    let mut out = Vec::new();
    let (mut used, mut header) = (HEADER_BASE_BYTES + 4, HEADER_BASE_BYTES);
    while out.len() < max {
        if cancel.is_cancelled() {
            return Err(cancel.error());
        }
        let item = match held.take() {
            Some(item) => item,
            None => match next(cancel)? {
                Next::Item(item) => item,
                Next::Pending => break,
                Next::Eos => return Ok((out, true)),
            },
        };
        let mut item = item;
        item.stamp();
        let meta = item.meta_bytes();
        let need = item.size() + meta;
        if item.size() > u64::from(u32::MAX) || need + HEADER_BASE_BYTES + 4 > slot {
            return Err(PluginError::new(
                PLUGIN_OUTPUT_INVALID,
                format!("an output of {} bytes is over the ring's slot", item.size()),
            )
            .with("reason", "size"));
        }
        if used + need > slot || header + meta > u64::from(MAX_HEADER_BYTES) {
            *held = Some(item);
            break;
        }
        used += need;
        header += meta;
        out.push(item);
    }
    Ok((out, false))
}
