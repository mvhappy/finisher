//! The built-in encoders as profile subjects (media §13.5: the suite runs against every
//! built-in backend in CI): a `fin-codecs` encoder opened alone (`open_encoder` over a probe
//! result of that one backend, `EncodePurpose::TestFixture`, the requested GOP closed and
//! without B-frames), fed NV12 (what every built-in takes); its packets muxed into MP4 with the
//! session's own configuration record and decoded by a built-in decoder of the codec (dav1d for
//! AV1, the OS's for H.264 and HEVC), its key frames read from the bitstream's headers.

use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use fin_codecs::{
    DecoderBackend, EncoderBackend, EncoderConfig, EncoderSession, Fed, Gop, Output, ProbeResult,
    RateControl, RawFrame, StreamDesc, open_encoder,
};
use fin_container::{CodecConfig, Demuxer, Limits, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::{CoreError, Rational};
use fin_jobs::JobError;
use fin_jobs::worker::CancelToken;
use fin_media::backend::EncodePurpose;
use fin_media::{ColourTags, Rotation, Size, VideoCodec};
use fin_plugin_api::manifest::{CodecBackendCaps, CodecChroma};
use fin_plugin_test::profiles::codec::bitstream::{self, Keys};
use fin_plugin_test::profiles::codec::encode::{
    EncodeDeclared, EncodeSession, Encoder, decode_all,
};
use fin_plugin_test::profiles::codec::{
    CodecCaps, CodecStream, Fixture, Frame, Packet, PacketInfo,
};

use crate::builtin::Builtin;

/// The codecs the built-in encoders make, by the names the profile uses.
pub const CODECS: [(VideoCodec, &str); 3] = [
    (VideoCodec::Av1, "av1"),
    (VideoCodec::H264, "h264"),
    (VideoCodec::Hevc, "hevc"),
];

/// A bitrate T5 holds at for every built-in at the generated size (320×180 at 30 fps).
const BPS: u32 = 4_000_000;

fn job(e: CoreError) -> JobError {
    JobError::new(e.code, e.message).with_details(e.details)
}

/// A `fin-codecs` encoder of one codec as a subject.
pub struct BuiltinEncoder {
    backend: Arc<dyn EncoderBackend>,
    codec: VideoCodec,
    name: &'static str,
    decoders: Vec<Arc<dyn DecoderBackend>>,
    /// The last session's configuration record (what the muxer needs).
    config: Arc<Mutex<Option<CodecConfig>>>,
    /// The decoders the round trip used.
    pub decoded_by: Vec<&'static str>,
}

impl BuiltinEncoder {
    pub fn new(
        backend: Arc<dyn EncoderBackend>,
        (codec, name): (VideoCodec, &'static str),
        decoders: &[Arc<dyn DecoderBackend>],
    ) -> BuiltinEncoder {
        // The software decoders first: dav1d, the reference of AV1.
        let mut decoders = decoders.to_vec();
        decoders.sort_by_key(|d| d.hw());
        BuiltinEncoder {
            backend,
            codec,
            name,
            decoders,
            config: Arc::default(),
            decoded_by: Vec::new(),
        }
    }

    /// What it declares: 8-bit 4:2:0 of its codec.
    pub fn declared(&self) -> EncodeDeclared {
        EncodeDeclared {
            id: self.backend.entry().name.into(),
            encode: vec![CodecBackendCaps {
                codec: self.name.into(),
                profiles: Vec::new(),
                bit_depths: vec![8],
                chroma: vec![CodecChroma::Yuv420],
            }],
        }
    }

    fn config(&self, size: Size, gop: u32) -> EncoderConfig {
        EncoderConfig {
            codec: self.codec,
            profile: None,
            size,
            rate: Rational::from_int(30),
            gop: Gop {
                key_every_frames: gop,
                closed: true,
                intra_only: false,
                b_frames: false,
            },
            rc: RateControl::Vbr { bps: BPS },
            purpose: EncodePurpose::TestFixture,
            adapter: self.backend.adapter(),
            preset: Some(10),
            threads: 1,
            colour: ColourTags::BT709,
        }
    }

    fn session(&self, size: Size, gop: u32) -> Result<EncoderSession, CoreError> {
        let only = ProbeResult::new(Vec::new(), vec![self.backend.clone()]);
        open_encoder(&self.config(size, gop), &only)
    }

    /// Whether a session opens here (a platform encoder may list a codec the machine has no
    /// encoder of).
    pub fn opens(&self, size: Size) -> Result<(), JobError> {
        self.session(size, 4)
            .map(EncoderSession::close)
            .map_err(job)
    }
}

impl Encoder for BuiltinEncoder {
    fn open_session(
        &mut self,
        stream: &CodecStream,
        gop: u32,
        _cancel: &CancelToken,
    ) -> Result<Box<dyn EncodeSession + '_>, JobError> {
        let size = Size::new(stream.width, stream.height);
        let session = self.session(size, gop).map_err(job)?;
        *self.config.lock().unwrap() = None;
        Ok(Box::new(BuiltinEncodeSession {
            session: Some(session),
            size,
            config: Arc::clone(&self.config),
            ready: VecDeque::new(),
            ended: false,
        }))
    }

    fn decode(&mut self, fixture: &Fixture) -> Result<Vec<Frame>, JobError> {
        let config = self.config.lock().unwrap().clone().ok_or_else(|| {
            JobError::new("ENCODE_FAILED", "the session gave no configuration record")
        })?;
        let size = Size::new(fixture.stream.width, fixture.stream.height);
        let mp4 = mux(config, size, &fixture.packets).map_err(job)?;
        let d = Demuxer::open(Cursor::new(mp4), &Limits::default()).map_err(job)?;
        let track = Arc::clone(
            d.video_arc()
                .ok_or_else(|| JobError::new("MEDIA_CORRUPT", "no video track"))?,
        );
        let base = Fixture {
            name: fixture.name.split('/').next().unwrap_or_default().into(),
            ..fixture.clone()
        };
        for dec in &self.decoders {
            if !dec.decodes(&StreamDesc::of(&track)) {
                continue;
            }
            let mut reference = Builtin::new(dec.clone(), false);
            reference.add(&track, &base);
            if reference.opens(&track).is_err() {
                continue;
            }
            let name = dec.entry().name;
            if !self.decoded_by.contains(&name) {
                self.decoded_by.push(name);
            }
            return decode_all(&mut reference, fixture);
        }
        Err(JobError::new(
            "CODEC_UNAVAILABLE",
            format!("no built-in decoder of {} opens here", fixture.stream.codec),
        ))
    }

    /// Every built-in's codec is one the harness reads: a packet that does not read is a
    /// finding, never a skipped check.
    fn bitstream_keys(&self, fixture: &Fixture) -> Keys {
        let packets: Vec<&[u8]> = fixture.packets.iter().map(|p| p.data.as_slice()).collect();
        bitstream::keys(&fixture.stream.codec, &packets, true)
    }
}

/// The packets in decode order in an MP4 of `config` (a sample's time is its index: only the
/// track's configuration is read back; the profile sends the packets' own pts).
fn mux(config: CodecConfig, size: Size, packets: &[Packet]) -> Result<Vec<u8>, CoreError> {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default())?;
    let track = w.add_video(VideoTrackConfig {
        config,
        coded: size,
        timescale: 30,
        rotation: Rotation::R0,
        pixel_aspect: Rational::from_int(1),
        colour: ColourTags::BT709,
        hdr: None,
    })?;
    for (k, p) in packets.iter().enumerate() {
        w.write(track, &p.data, k as i64, k as i64, 1, p.info.keyframe)?;
    }
    Ok(w.finish()?.into_inner())
}

/// A tight `yuv420p` frame as NV12.
fn nv12(size: Size, data: &[u8]) -> RawFrame {
    let luma = (size.width * size.height) as usize;
    let (y, chroma) = data.split_at(luma);
    let (u, v) = chroma.split_at(chroma.len() / 2);
    let uv = u.iter().zip(v).flat_map(|(u, v)| [*u, *v]).collect();
    RawFrame::nv12(size, y.to_vec(), uv)
}

struct BuiltinEncodeSession {
    session: Option<EncoderSession>,
    size: Size,
    config: Arc<Mutex<Option<CodecConfig>>>,
    ready: VecDeque<Packet>,
    ended: bool,
}

fn restarted() -> JobError {
    JobError::new("ENCODE_FAILED", "a one-backend session restarted")
}

impl BuiltinEncodeSession {
    fn live(&mut self) -> Result<&mut EncoderSession, JobError> {
        self.session
            .as_mut()
            .ok_or_else(|| JobError::new("ENCODE_FAILED", "the session ended"))
    }

    /// Takes what the encoder has ready; `true` at its end.
    fn drain(&mut self) -> Result<bool, JobError> {
        loop {
            match self.live()?.receive().map_err(job)? {
                Output::Packet(p) => self.ready.push_back(Packet {
                    info: PacketInfo {
                        bytes: p.data.len() as u32,
                        pts: p.pts,
                        dts: Some(p.dts),
                        duration: 1,
                        keyframe: p.keyframe,
                        stream: 0,
                    },
                    data: p.data,
                }),
                Output::Pending => return Ok(false),
                Output::End => return Ok(true),
                Output::Restart => return Err(restarted()),
            }
        }
    }
}

impl EncodeSession for BuiltinEncodeSession {
    fn caps(&self) -> CodecCaps {
        // SVT-AV1's lookahead and a hardware encoder's queue may hold this many.
        CodecCaps {
            delay: 64,
            bit_exact: false,
        }
    }

    fn send(&mut self, frames: &[Frame]) -> Result<(), JobError> {
        for f in frames {
            let raw = nv12(self.size, &f.data);
            let fed = (self.live()?.send(raw, f.info.pts, f.info.keyframe)).map_err(job)?;
            if fed == Fed::Restart {
                return Err(restarted());
            }
            self.ended |= self.drain()?;
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<(Vec<Packet>, bool), JobError> {
        if !self.ended && self.session.is_some() {
            self.ended |= self.drain()?;
        }
        Ok((self.ready.drain(..).collect(), self.ended))
    }

    fn flush(&mut self) -> Result<(), JobError> {
        if self.live()?.finish().map_err(job)? == Fed::Restart {
            return Err(restarted());
        }
        while !self.drain()? {}
        let mut session = self.session.take().ok_or_else(restarted)?;
        let config = session.config().map_err(job);
        session.close();
        *self.config.lock().unwrap() = Some(config?);
        self.ended = true;
        Ok(())
    }
}

impl Drop for BuiltinEncodeSession {
    fn drop(&mut self) {
        if let Some(s) = self.session.take() {
            s.close();
        }
    }
}
