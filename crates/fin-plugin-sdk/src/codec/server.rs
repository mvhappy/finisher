//! The sessions of a codec helper and the requests that reach them ([`super`]'s runtime).

use std::collections::BTreeMap;
use std::fs::File;

use fin_jobs::FileGrant;
use fin_plugin_api::protocol::PluginError;
use fin_plugin_api::protocol::codec::{CodecFrames, CodecPackets, CodecRequest, payload_matches};
use fin_plugin_api::protocol::errors::codes::{
    PLUGIN_COMMAND_FAILED, PLUGIN_OUTPUT_INVALID, PLUGIN_PERMISSION_DENIED,
};

use super::{
    Cancel, CodecBackend, CodecKind, CodecOutput, Decoder, Demuxer, Encoder, Frame,
    MAX_ITEMS_PER_REPLY, Next, Packet, protocol,
};
use crate::files::error_from_shm;

/// The header room kept per output in a reply (its metadata's JSON).
const ITEM_HEADER_BYTES: u64 = 200;
/// The header room kept per reply besides the outputs.
const REPLY_HEADER_BYTES: u64 = 512;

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

pub(super) struct Server<'a, B> {
    pub(super) backend: &'a mut B,
    pub(super) sessions: BTreeMap<u32, Session>,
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
                Ok((
                    CodecOutput::Opened {
                        session: id,
                        caps: session.1,
                    },
                    Vec::new(),
                ))
            }
            CodecRequest::DemuxOpen(open) => {
                self.room()?;
                let file = self.source(&open.file)?;
                let d = self.backend.demuxer(file, &cancel)?;
                let id = self.insert(Session::Demux {
                    demuxer: d.demuxer,
                    held: None,
                });
                Ok((
                    CodecOutput::DemuxOpened {
                        session: id,
                        container: d.container,
                        streams: d.streams,
                    },
                    Vec::new(),
                ))
            }
            CodecRequest::Packets(p) => self.packets(p, payload),
            CodecRequest::Frames(f) => self.frames(f, payload),
            CodecRequest::DemuxRead(r) => {
                let budget = self.budget;
                match self.session(r.session)? {
                    Session::Demux { demuxer, held } => {
                        let (packets, eos) =
                            drain(held, r.max, budget, |c| demuxer.next(c), &cancel)?;
                        Ok(packets_out(packets, eos))
                    }
                    _ => Err(protocol("demux.read of a codec session")),
                }
            }
            CodecRequest::Flush(s) => {
                match self.session(s.session)? {
                    Session::Decode { codec, .. } => codec.flush(&cancel)?,
                    Session::Encode { codec, .. } => codec.flush(&cancel)?,
                    Session::Demux { .. } => {}
                }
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
        match self.session(p.session)? {
            Session::Decode { codec, .. } => {
                let count = p.packets.len() as u32;
                let data = split(payload, p.packets.iter().map(|i| i.bytes));
                for (info, data) in p.packets.into_iter().zip(data) {
                    codec.send(Packet { info, data }, &cancel)?;
                }
                Ok((CodecOutput::Accepted { count }, Vec::new()))
            }
            Session::Encode { codec, held } => {
                let (packets, eos) = drain(held, p.max, budget, |c| codec.next(c), &cancel)?;
                Ok(packets_out(packets, eos))
            }
            Session::Demux { .. } => Err(protocol("codec.packets of a demux session")),
        }
    }

    fn frames(&mut self, f: CodecFrames, payload: &[u8]) -> Result<Handled, PluginError> {
        let (cancel, budget) = (self.cancel.clone(), self.budget);
        match self.session(f.session)? {
            Session::Encode { codec, .. } => {
                let count = f.frames.len() as u32;
                let data = split(payload, f.frames.iter().map(|i| i.bytes));
                for (info, data) in f.frames.into_iter().zip(data) {
                    codec.send(Frame { info, data }, &cancel)?;
                }
                Ok((CodecOutput::Accepted { count }, Vec::new()))
            }
            Session::Decode { codec, held } => {
                let (frames, eos) = drain(held, f.max, budget, |c| codec.next(c), &cancel)?;
                let (infos, data) = frames.into_iter().map(|f| (f.info, f.data)).unzip();
                Ok((CodecOutput::Frames { frames: infos, eos }, data))
            }
            Session::Demux { .. } => Err(protocol("codec.frames of a demux session")),
        }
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

    fn insert(&mut self, s: Session) -> u32 {
        let id = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        self.sessions.insert(id, s);
        id
    }

    fn session(&mut self, id: u32) -> Result<&mut Session, PluginError> {
        self.sessions.get_mut(&id).ok_or_else(|| unknown(id))
    }

    /// The job's read grant `name` of its source file, opened through `fin-shm`.
    fn source(&self, name: &str) -> Result<File, PluginError> {
        let Some(g) = self.sources.iter().find(|g| g.name == name) else {
            return Err(PluginError::new(
                PLUGIN_PERMISSION_DENIED,
                format!("{name:?} is not the job's granted source file"),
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

/// What can travel in a reply: its bytes and its metadata's `bytes` field.
trait Output {
    fn size(&self) -> u64;
    fn stamp(&mut self);
}

impl Output for Frame {
    fn size(&self) -> u64 {
        self.data.len() as u64
    }
    fn stamp(&mut self) {
        self.info.bytes = self.data.len() as u32;
    }
}

impl Output for Packet {
    fn size(&self) -> u64 {
        self.data.len() as u64
    }
    fn stamp(&mut self) {
        self.info.bytes = self.data.len() as u32;
    }
}

/// Outputs for one reply: at most `max` (0: as many as fit) and what fits in a `slot`; one
/// that does not fit is held for the next read. The second value is end of stream.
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
    let mut used = REPLY_HEADER_BYTES + 4;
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
        let need = item.size() + ITEM_HEADER_BYTES;
        if item.size() > u64::from(u32::MAX) || need + REPLY_HEADER_BYTES + 4 > slot {
            return Err(PluginError::new(
                PLUGIN_OUTPUT_INVALID,
                format!("an output of {} bytes is over the ring's slot", item.size()),
            )
            .with("reason", "size"));
        }
        if used + need > slot {
            *held = Some(item);
            break;
        }
        used += need;
        let mut item = item;
        item.stamp();
        out.push(item);
    }
    Ok((out, false))
}
