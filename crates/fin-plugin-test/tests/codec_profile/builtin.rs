//! The built-in decoders as profile subjects (media §13.5: the suite runs against every
//! built-in backend in CI): each `fin-codecs` decoder this machine has, on the fixtures it
//! decodes. AV1 is generated (frame-id pictures through SVT-AV1, a key frame every 4 frames;
//! its T3 reference is dav1d's decode); VP9 has no encoder in Finisher, so its fixtures are the
//! committed libvpx conformance vectors (`fin-codecs/tests/data/vp9/`), identified and
//! T3-checked by libvpx's own per-frame MD5. H.264, the platform decoders' codec, is generated
//! with the OS's encoder where there is one (none on Linux); there is no reference to check it
//! at T3 against.

use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::{DecodedFrame, DecoderBackend, DecoderConfig, StreamDesc, VideoDecoder};
use fin_container::{Demuxer, Limits, VideoTrack};
use fin_core::CoreError;
use fin_jobs::JobError;
use fin_jobs::worker::CancelToken;
use fin_media::{PixelFormat, Size, VideoCodec};
use fin_plugin_api::manifest::{CodecBackendCaps, CodecChroma, SeekCost};
use fin_plugin_test::profiles::codec::fixtures::{FRAMES, GOP, HEIGHT, WIDTH, blake3_hex};
use fin_plugin_test::profiles::codec::{
    CodecCaps, CodecStream, Declared, Fixture, Frame, FrameFormat, FrameInfo, Ids, Packet,
    PacketInfo, Reference, Session, Subject, TimeBase,
};
use md5::{Digest, Md5};

/// The vectors used: 8-bit 4:2:0 (profile 0), one shown frame per packet.
const VECTORS: &[&str] = &["vp90-2-02-size-66x66.webm", "vp90-2-03-deltaq.webm"];

/// A fixture and the track its decoder opens with.
pub struct Source {
    pub fixture: Fixture,
    pub track: Arc<VideoTrack>,
}

fn job(e: CoreError) -> JobError {
    JobError::new(e.code, e.message).with_details(e.details)
}

fn demux(name: String, bytes: Vec<u8>) -> (Arc<VideoTrack>, Vec<Packet>, String) {
    let mut d = Demuxer::open(Cursor::new(bytes), &Limits::default()).expect("demux");
    let track = Arc::clone(d.video_arc().expect("a video track"));
    let mut packets = Vec::new();
    for i in 0..track.sample_count() {
        let mut data = Vec::new();
        d.read_sample(track.track, i as u32, &mut data)
            .expect("sample");
        let info = track.sample(i).expect("sample info");
        packets.push(Packet {
            info: PacketInfo {
                bytes: data.len() as u32,
                pts: i as i64,
                dts: Some(i as i64),
                duration: 1,
                keyframe: info.keyframe,
                stream: 0,
            },
            data,
        });
    }
    (track, packets, name)
}

fn stream(codec: &str, size: Size) -> CodecStream {
    CodecStream {
        codec: codec.into(),
        profile: None,
        bit_depth: 8,
        chroma: CodecChroma::Yuv420,
        width: size.width,
        height: size.height,
        time_base: TimeBase { num: 1, den: 30 },
        format: FrameFormat::Yuv420p,
        extradata: 0,
    }
}

/// libvpx's test MD5 of a frame: its planes' rows in order, which is a tight frame's bytes.
fn md5_hex(data: &[u8]) -> String {
    Md5::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A generated clip of `codec`: the frame-id pictures, a key frame every [`GOP`].
fn clip(codec: VideoCodec) -> Result<Vec<u8>, CoreError> {
    pattern_clip(&ClipSpec {
        codec,
        frames: FRAMES,
        keyint: GOP,
        size: Size::new(WIDTH, HEIGHT),
        ..ClipSpec::default()
    })
}

/// The generated H.264 fixture, made with the OS's encoder (`CODEC_UNAVAILABLE` where there
/// is none).
pub fn h264() -> Result<Source, CoreError> {
    let (track, packets, name) = demux(format!("h264-{WIDTH}x{HEIGHT}"), clip(VideoCodec::H264)?);
    let fixture = Fixture {
        name,
        stream: stream("h264", track.coded),
        extradata: Vec::new(),
        packets,
        ids: Ids::Pattern,
        reference: None,
    };
    Ok(Source { fixture, track })
}

/// The generated AV1 fixture, its T3 reference dav1d's decode.
pub fn av1() -> Source {
    let mp4 = clip(VideoCodec::Av1).expect("SVT-AV1 encodes the fixture");
    let (track, packets, name) = demux(format!("av1-{WIDTH}x{HEIGHT}"), mp4);
    let mut fixture = Fixture {
        name,
        stream: stream("av1", track.coded),
        extradata: Vec::new(),
        packets,
        ids: Ids::Pattern,
        reference: None,
    };
    let dav1d: Arc<dyn DecoderBackend> = Arc::new(fin_codecs::av1::Dav1dBackend);
    let mut reference = Builtin::new(dav1d, true);
    reference.add(&track, &fixture);
    let mut s = reference
        .open(&fixture, &CancelToken::new())
        .expect("dav1d opens");
    s.send(&fixture.packets).expect("dav1d decodes");
    s.flush().expect("flush");
    let mut frames = Vec::new();
    loop {
        let (got, eos) = s.receive().expect("frames");
        frames.extend(got);
        if eos {
            break;
        }
    }
    drop(s);
    frames.sort_by_key(|f| f.info.pts);
    fixture.reference = Some(Reference {
        digest: blake3_hex,
        frames: frames.iter().map(|f| blake3_hex(&f.data)).collect(),
    });
    Source { fixture, track }
}

/// The VP9 conformance vectors.
pub fn vp9() -> Vec<Source> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fin-codecs/tests/data/vp9");
    VECTORS
        .iter()
        .map(|name| {
            let bytes = std::fs::read(dir.join(name)).expect("vector");
            let sums: Vec<String> = std::fs::read_to_string(dir.join(format!("{name}.md5")))
                .expect("md5")
                .lines()
                .filter_map(|l| l.split_whitespace().next().map(String::from))
                .collect();
            let (track, packets, name) = demux((*name).to_owned(), bytes);
            assert_eq!(sums.len(), packets.len(), "{name}: one frame per packet");
            let fixture = Fixture {
                name,
                stream: stream("vp9", track.coded),
                extradata: Vec::new(),
                packets,
                ids: Ids::Reference,
                reference: Some(Reference {
                    digest: md5_hex,
                    frames: sums,
                }),
            };
            Source { fixture, track }
        })
        .collect()
}

/// A `fin-codecs` decoder as a subject.
pub struct Builtin {
    pub backend: Arc<dyn DecoderBackend>,
    bit_exact: bool,
    tracks: HashMap<String, Arc<VideoTrack>>,
}

impl Builtin {
    pub fn new(backend: Arc<dyn DecoderBackend>, bit_exact: bool) -> Builtin {
        Builtin {
            backend,
            bit_exact,
            tracks: HashMap::new(),
        }
    }

    /// Whether the backend opens a decoder of `track` here (a platform decoder may list a
    /// codec the machine has no decoder of).
    pub fn opens(&self, track: &Arc<VideoTrack>) -> Result<(), JobError> {
        self.backend
            .open(&DecoderConfig::shared(track))
            .map(drop)
            .map_err(job)
    }

    /// Takes `fixture` (and its variants) when the backend decodes its track.
    pub fn add(&mut self, track: &Arc<VideoTrack>, fixture: &Fixture) -> bool {
        let decodes = self.backend.decodes(&StreamDesc::of(track));
        if decodes {
            self.tracks.insert(fixture.name.clone(), Arc::clone(track));
        }
        decodes
    }

    /// What the backend declares over the fixtures it took: their streams, bit-exact (decoding
    /// is normative), seeking from the key frame before.
    pub fn declared(&self, fixtures: &[Fixture]) -> Declared {
        let mut decode: Vec<CodecBackendCaps> = Vec::new();
        for f in fixtures
            .iter()
            .filter(|f| self.tracks.contains_key(&f.name))
        {
            if !decode.iter().any(|c| c.codec == f.stream.codec) {
                decode.push(CodecBackendCaps {
                    codec: f.stream.codec.clone(),
                    profiles: Vec::new(),
                    bit_depths: vec![8],
                    chroma: vec![CodecChroma::Yuv420],
                });
            }
        }
        Declared {
            id: self.backend.entry().name.into(),
            decode,
            bit_exact: self.bit_exact,
            seek_cost: Some(SeekCost::Keyframe),
        }
    }
}

impl Subject for Builtin {
    fn open(
        &mut self,
        fixture: &Fixture,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Session + '_>, JobError> {
        let base = fixture.name.split('/').next().unwrap_or_default();
        let track = self
            .tracks
            .get(base)
            .ok_or_else(|| JobError::new("CODEC_UNAVAILABLE", "not a fixture of this decoder"))?;
        let dec = self
            .backend
            .open(&DecoderConfig::shared(track))
            .map_err(job)?;
        Ok(Box::new(BuiltinSession {
            dec,
            cancel: cancel.clone(),
            caps: CodecCaps {
                // Its frame threads may hold this many.
                delay: 64,
                bit_exact: self.bit_exact,
            },
            ready: VecDeque::new(),
            finished: false,
        }))
    }
}

struct BuiltinSession {
    dec: Box<dyn VideoDecoder>,
    cancel: CancelToken,
    caps: CodecCaps,
    ready: VecDeque<Frame>,
    finished: bool,
}

impl BuiltinSession {
    fn check(&self) -> Result<(), JobError> {
        if self.cancel.is_cancelled() {
            return Err(JobError::cancelled());
        }
        Ok(())
    }

    /// Takes what the decoder has ready; `true` once it has nothing more after the end.
    fn drain(&mut self) -> Result<bool, JobError> {
        loop {
            match self.dec.receive().map_err(job)? {
                Some(f) => self.ready.push_back(tight(&f)?),
                None => return Ok(self.finished),
            }
        }
    }
}

/// `f` as tight 8-bit 4:2:0 planes (`yuv420p`).
fn tight(f: &DecodedFrame) -> Result<Frame, JobError> {
    let mut data = Vec::new();
    match f.format {
        PixelFormat::I420 => {
            for p in &f.planes {
                for y in 0..p.height {
                    data.extend_from_slice(p.row(y, 1));
                }
            }
        }
        PixelFormat::Nv12 => {
            let [y, uv, _] = &f.planes;
            for r in 0..y.height {
                data.extend_from_slice(y.row(r, 1));
            }
            let (mut u, mut v) = (Vec::<u8>::new(), Vec::<u8>::new());
            for r in 0..uv.height {
                let row = &uv.data[r as usize * uv.stride..][..uv.width as usize * 2];
                u.extend(row.iter().step_by(2));
                v.extend(row.iter().skip(1).step_by(2));
            }
            data.extend(u);
            data.extend(v);
        }
        other => {
            return Err(JobError::new(
                "DECODE_FAILED",
                format!("a {other:?} frame where 8-bit 4:2:0 was asked for"),
            ));
        }
    }
    Ok(Frame {
        info: FrameInfo {
            bytes: data.len() as u32,
            pts: f.pts,
            duration: 1,
            keyframe: false,
        },
        data,
    })
}

impl Session for BuiltinSession {
    fn caps(&self) -> CodecCaps {
        self.caps.clone()
    }

    fn send(&mut self, packets: &[Packet]) -> Result<(), JobError> {
        for p in packets {
            self.check()?;
            self.dec
                .send_sync(&p.data, p.info.pts, p.info.keyframe)
                .map_err(job)?;
            self.drain()?;
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<(Vec<Frame>, bool), JobError> {
        self.check()?;
        let ended = self.drain()?;
        Ok((self.ready.drain(..).collect(), ended))
    }

    fn flush(&mut self) -> Result<(), JobError> {
        self.check()?;
        self.dec.finish().map_err(job)?;
        self.finished = true;
        Ok(())
    }
}
