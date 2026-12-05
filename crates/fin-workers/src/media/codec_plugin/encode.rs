//! An encode session: frames into the request ring, packets out of the helper's.

use fin_jobs::JobError;
use fin_plugin_api::protocol::codec::{
    CodecCaps, CodecFrames, CodecKind, CodecOutput, CodecPackets, CodecRequest, CodecStream,
};
use serde_json::{Map, Value};

use super::{CodecPlugin, Frame, Packet, helper_failed, split, unexpected};

/// An open encoder of the helper's; closed by [`PluginEncoder::close`] or its drop.
pub struct PluginEncoder {
    plugin: CodecPlugin,
    session: u32,
    caps: CodecCaps,
    closed: bool,
}

impl CodecPlugin {
    /// `codec.open {kind: encode, stream, config}`: `stream` is what to make, `config` the
    /// backend's settings (rate control, GOP).
    pub fn encoder(
        &self,
        stream: &CodecStream,
        extradata: &[u8],
        config: Map<String, Value>,
    ) -> Result<PluginEncoder, JobError> {
        let (session, caps) = self.open(CodecKind::Encode, stream, extradata, config)?;
        Ok(PluginEncoder {
            plugin: self.clone(),
            session,
            caps,
            closed: false,
        })
    }
}

impl PluginEncoder {
    pub fn caps(&self) -> &CodecCaps {
        &self.caps
    }

    /// `codec.frames`: sends `frames`, in as many requests as the slot needs.
    pub fn send(&mut self, frames: &[Frame]) -> Result<(), JobError> {
        let mut rest = frames;
        let sized = |f: &Frame| {
            let mut info = f.info;
            info.bytes = f.data.len() as u32;
            info
        };
        for n in self
            .plugin
            .batches(frames, |f| f.data.len() as u64, sized)?
        {
            let (batch, tail) = rest.split_at(n);
            rest = tail;
            let infos = batch
                .iter()
                .map(|f| {
                    let mut info = f.info;
                    info.bytes = f.data.len() as u32;
                    info
                })
                .collect();
            let parts: Vec<&[u8]> = batch.iter().map(|f| f.data.as_slice()).collect();
            let request = CodecRequest::Frames(CodecFrames {
                session: self.session,
                frames: infos,
                max: 0,
            });
            match self.plugin.call(request, &parts)?.0 {
                CodecOutput::Accepted { count } if count as usize == n => {}
                other => return Err(unexpected(&self.plugin, "codec.frames", &other)),
            }
        }
        Ok(())
    }

    /// `codec.packets {max}` (0: as many as one reply holds): the packets ready now, and
    /// whether the stream ended (only after [`PluginEncoder::flush`]).
    pub fn receive(&mut self, max: u32) -> Result<(Vec<Packet>, bool), JobError> {
        let request = CodecRequest::Packets(CodecPackets {
            session: self.session,
            packets: Vec::new(),
            max,
        });
        let (out, payload) = self.plugin.call(request, &[])?;
        packets_of(&self.plugin, "codec.packets", out, &payload, max)
    }

    /// `codec.flush`: the packets it holds come out of the next reads, then `eos`.
    pub fn flush(&mut self) -> Result<(), JobError> {
        self.plugin.finish(self.session, false)
    }

    /// `codec.close`.
    pub fn close(mut self) -> Result<(), JobError> {
        self.closed = true;
        self.plugin.finish(self.session, true)
    }
}

impl Drop for PluginEncoder {
    fn drop(&mut self) {
        if !self.closed {
            self.plugin.close_quietly(self.session);
        }
    }
}

/// A `packets` reply to `method` asking for at most `max` (0: any number).
pub(super) fn packets_of(
    plugin: &CodecPlugin,
    method: &str,
    out: CodecOutput,
    payload: &[u8],
    max: u32,
) -> Result<(Vec<Packet>, bool), JobError> {
    let CodecOutput::Packets { packets, eos } = out else {
        return Err(unexpected(plugin, method, &out));
    };
    if max > 0 && packets.len() > max as usize {
        return Err(helper_failed(
            &plugin.helper(),
            "PLUGIN_OUTPUT_INVALID",
            format!("{} packets where {max} were asked for", packets.len()),
        ));
    }
    let data = split(payload, packets.iter().map(|p| p.bytes));
    let packets = packets
        .into_iter()
        .zip(data)
        .map(|(info, data)| Packet { info, data })
        .collect();
    Ok((packets, eos))
}
