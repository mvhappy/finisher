//! A codec helper's encoders as the encoder profile's subject ([`super::super::encode`]): an
//! encode session over the worker's own client, `config.gop` the requested key frame interval;
//! the round trip through the backend's own decoder of the codec, in the same helper.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use fin_jobs::JobError;
use fin_jobs::worker::CancelToken;
use serde_json::{Map, Value};

use super::super::bitstream::{self, Keys};
use super::super::encode::{EncodeSession, Encoder, decode_all};
use super::super::{CodecCaps, CodecStream, Fixture, Frame, Packet, Subject};
use super::{PluginSubject, client, mark};
use crate::Finding;

impl Encoder for PluginSubject {
    fn open_session(
        &mut self,
        stream: &CodecStream,
        gop: u32,
        cancel: &CancelToken,
    ) -> Result<Box<dyn EncodeSession + '_>, JobError> {
        let opts = self.client_opts();
        let live = self.live()?;
        let broken = Arc::clone(&live.broken);
        let link = client::CodecPlugin::connect(&live.root, &live.id, opts, cancel.clone())?;
        let mut config = Map::new();
        config.insert("gop".into(), Value::from(gop));
        let enc = link.encoder(stream, &[], config);
        live.audit.note();
        let enc = enc.map_err(|e| mark(&broken, e))?;
        Ok(Box::new(PluginEncodeSession { enc, broken }))
    }

    fn decode(&mut self, fixture: &Fixture) -> Result<Vec<Frame>, JobError> {
        if !self
            .decoder
            .as_ref()
            .is_some_and(|d| d.covers(&fixture.stream))
        {
            return Err(JobError::new(
                "CODEC_UNAVAILABLE",
                format!(
                    "the backend declares no decoder of {}",
                    fixture.stream.codec
                ),
            ));
        }
        decode_all(self, fixture)
    }

    /// The headers of a codec the harness reads, where the payload reads as it: a plugin may
    /// put a payload of its own under a codec's name (the echo backend's pictures), which reads
    /// as nothing; a stream that reads only in part is malformed.
    fn bitstream_keys(&self, fixture: &Fixture) -> Keys {
        let packets: Vec<&[u8]> = fixture.packets.iter().map(|p| p.data.as_slice()).collect();
        bitstream::keys(&fixture.stream.codec, &packets, false)
    }

    fn audit(&mut self) -> Vec<Finding> {
        Subject::audit(self)
    }
}

struct PluginEncodeSession {
    enc: client::encode::PluginEncoder,
    broken: Arc<AtomicBool>,
}

impl EncodeSession for PluginEncodeSession {
    fn caps(&self) -> CodecCaps {
        self.enc.caps().clone()
    }

    fn send(&mut self, frames: &[Frame]) -> Result<(), JobError> {
        let frames: Vec<client::Frame> = frames
            .iter()
            .map(|f| client::Frame {
                info: f.info,
                data: f.data.clone(),
            })
            .collect();
        self.enc.send(&frames).map_err(|e| mark(&self.broken, e))
    }

    fn receive(&mut self) -> Result<(Vec<Packet>, bool), JobError> {
        let (packets, eos) = self.enc.receive(0).map_err(|e| mark(&self.broken, e))?;
        let packets = packets
            .into_iter()
            .map(|p| Packet {
                info: p.info,
                data: p.data,
            })
            .collect();
        Ok((packets, eos))
    }

    fn flush(&mut self) -> Result<(), JobError> {
        self.enc.flush().map_err(|e| mark(&self.broken, e))
    }
}
