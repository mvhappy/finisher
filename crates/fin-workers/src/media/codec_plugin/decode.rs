//! A decode session: packets into the request ring, frames out of the helper's.

use fin_jobs::JobError;
use fin_plugin_api::protocol::codec::{
    CodecCaps, CodecFrames, CodecKind, CodecOpen, CodecOutput, CodecPackets, CodecRequest,
    CodecSession, CodecStream,
};
use serde_json::{Map, Value};

use super::{CodecPlugin, Ended, Frame, Packet, helper_failed, split, unexpected};

/// An open decoder of the helper's; closed by [`PluginDecoder::close`] or its drop.
pub struct PluginDecoder {
    plugin: CodecPlugin,
    session: u32,
    caps: CodecCaps,
    /// Every frame's size in bytes (the stream's format at its size).
    frame_bytes: u64,
    ended: Ended,
    closed: bool,
}

impl CodecPlugin {
    /// `codec.open {kind: decode, stream, config}` with the stream's `extradata`.
    pub fn decoder(
        &self,
        stream: &CodecStream,
        extradata: &[u8],
        config: Map<String, Value>,
    ) -> Result<PluginDecoder, JobError> {
        let frame_bytes = stream
            .format
            .frame_bytes(stream.width, stream.height)
            .ok_or_else(|| {
                JobError::new(
                    "JOB_INPUT_INVALID",
                    format!(
                        "a {:?} frame cannot be {}×{}",
                        stream.format, stream.width, stream.height
                    ),
                )
            })?;
        let (session, caps) = self.open(CodecKind::Decode, stream, extradata, config)?;
        Ok(PluginDecoder {
            plugin: self.clone(),
            session,
            caps,
            frame_bytes,
            ended: Ended::default(),
            closed: false,
        })
    }

    /// `codec.open`: the session and its caps.
    pub(super) fn open(
        &self,
        kind: CodecKind,
        stream: &CodecStream,
        extradata: &[u8],
        config: Map<String, Value>,
    ) -> Result<(u32, CodecCaps), JobError> {
        let mut stream = stream.clone();
        stream.extradata = extradata.len() as u32;
        let open = CodecOpen {
            kind,
            stream,
            config,
        };
        match self.call(CodecRequest::Open(open), &[extradata])?.0 {
            CodecOutput::Opened { session, caps } => Ok((session, caps)),
            other => Err(unexpected(self, "codec.open", &other)),
        }
    }

    /// `codec.flush` or `codec.close` of `session`.
    pub(super) fn finish(&self, session: u32, close: bool) -> Result<(), JobError> {
        let s = CodecSession { session };
        let (request, method) = if close {
            (CodecRequest::Close(s), "codec.close")
        } else {
            (CodecRequest::Flush(s), "codec.flush")
        };
        match self.call(request, &[])?.0 {
            CodecOutput::Done {} => Ok(()),
            other => Err(unexpected(self, method, &other)),
        }
    }
}

impl PluginDecoder {
    pub fn caps(&self) -> &CodecCaps {
        &self.caps
    }

    /// `codec.packets`: sends `packets`, in as many requests as the slot needs.
    pub fn send(&mut self, packets: &[Packet]) -> Result<(), JobError> {
        self.ended.check(&self.plugin)?;
        let sized = |p: &Packet| {
            let mut info = p.info;
            info.bytes = p.data.len() as u32;
            info
        };
        let batches = self
            .plugin
            .batches(packets, |p| p.data.len() as u64, sized)?;
        let sent = self.send_batches(packets, batches);
        self.ended.keep(sent)
    }

    fn send_batches(&mut self, packets: &[Packet], batches: Vec<usize>) -> Result<(), JobError> {
        let mut rest = packets;
        for n in batches {
            let (batch, tail) = rest.split_at(n);
            rest = tail;
            let infos = batch
                .iter()
                .map(|p| {
                    let mut info = p.info;
                    info.bytes = p.data.len() as u32;
                    info
                })
                .collect();
            let parts: Vec<&[u8]> = batch.iter().map(|p| p.data.as_slice()).collect();
            let request = CodecRequest::Packets(CodecPackets {
                session: self.session,
                packets: infos,
                max: 0,
            });
            match self.plugin.call(request, &parts)?.0 {
                CodecOutput::Accepted { count } if count as usize == n => {}
                other => return Err(unexpected(&self.plugin, "codec.packets", &other)),
            }
        }
        Ok(())
    }

    /// `codec.frames {max}` (0: as many as one reply holds): the frames ready now, and whether
    /// the stream ended (only after [`PluginDecoder::flush`]).
    pub fn receive(&mut self, max: u32) -> Result<(Vec<Frame>, bool), JobError> {
        self.ended.check(&self.plugin)?;
        let got = self.receive_once(max);
        self.ended.keep(got)
    }

    fn receive_once(&mut self, max: u32) -> Result<(Vec<Frame>, bool), JobError> {
        let request = CodecRequest::Frames(CodecFrames {
            session: self.session,
            frames: Vec::new(),
            max,
        });
        let (out, payload) = self.plugin.call(request, &[])?;
        let CodecOutput::Frames { frames, eos } = out else {
            return Err(unexpected(&self.plugin, "codec.frames", &out));
        };
        if (max > 0 && frames.len() > max as usize)
            || frames
                .iter()
                .any(|f| u64::from(f.bytes) != self.frame_bytes)
        {
            let e = helper_failed(
                &self.plugin.helper(),
                "PLUGIN_OUTPUT_INVALID",
                format!(
                    "frames that are not {} frames of {} bytes",
                    max, self.frame_bytes
                ),
            );
            return Err(e);
        }
        let data = split(&payload, frames.iter().map(|f| f.bytes));
        let frames = frames
            .into_iter()
            .zip(data)
            .map(|(info, data)| Frame { info, data })
            .collect();
        Ok((frames, eos))
    }

    /// `codec.flush`: the frames it holds come out of the next reads, then `eos`.
    pub fn flush(&mut self) -> Result<(), JobError> {
        self.ended.check(&self.plugin)?;
        let flushed = self.plugin.finish(self.session, false);
        self.ended.keep(flushed)
    }

    /// `codec.close`.
    pub fn close(mut self) -> Result<(), JobError> {
        self.closed = true;
        self.plugin.finish(self.session, true)
    }
}

impl Drop for PluginDecoder {
    fn drop(&mut self) {
        if !self.closed {
            self.plugin.close_quietly(self.session);
        }
    }
}
