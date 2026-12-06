//! A fixture encoder for the profile's own tests: `rawd`, the harness's toy inter codec. A key
//! packet is `[1]` and the picture; a delta packet `[0]` and the picture XOR the previous one
//! coded, so it decodes only after what came before it. One fault at a time.

use std::collections::VecDeque;

use fin_jobs::JobError;
use fin_jobs::worker::CancelToken;
use fin_plugin_api::manifest::{CodecBackendCaps, CodecChroma};
use fin_plugin_test::profiles::codec::bitstream::Keys;
use fin_plugin_test::profiles::codec::encode::{EncodeDeclared, EncodeSession, Encoder};
use fin_plugin_test::profiles::codec::{
    CodecCaps, CodecStream, Fixture, Frame, FrameInfo, Packet, PacketInfo,
};

/// One fault of the `rawd` encoder (all off: a conforming one).
#[derive(Debug, Clone, Copy, Default)]
pub struct Faults {
    /// The frame of this pts is never coded.
    pub drop: Option<i64>,
    /// The frame of this pts is coded twice.
    pub repeat: Option<i64>,
    /// Key frames every this many frames, whatever was asked.
    pub gop: Option<u32>,
    /// The key flag says every this many frames, whatever the bitstream codes.
    pub flag_gop: Option<u32>,
    /// Every chroma sample decoded is off by this much (luma, and so the ids, exact).
    pub chroma_offset: u8,
    /// Every frame is held until the flush; the session reports a delay of `reported_delay`.
    pub hold: bool,
    pub reported_delay: u32,
    /// The flush ends the stream without the frames held.
    pub lose_held: bool,
    /// The stream says it ended (`eos`) from the first read on, before the flush.
    pub early_end: bool,
}

pub struct Rawd {
    pub faults: Faults,
}

/// What `rawd` declares.
pub fn declared() -> EncodeDeclared {
    EncodeDeclared {
        id: "rawd".into(),
        encode: vec![CodecBackendCaps {
            codec: "rawd".into(),
            profiles: Vec::new(),
            bit_depths: vec![8],
            chroma: vec![CodecChroma::Yuv420],
        }],
    }
}

impl Encoder for Rawd {
    fn open_session(
        &mut self,
        stream: &CodecStream,
        gop: u32,
        _cancel: &CancelToken,
    ) -> Result<Box<dyn EncodeSession + '_>, JobError> {
        let gop = self.faults.gop.unwrap_or(gop).max(1);
        Ok(Box::new(RawdSession {
            faults: self.faults,
            gop,
            flag_gop: self.faults.flag_gop.unwrap_or(gop),
            luma: (stream.width * stream.height) as usize,
            count: 0,
            previous: None,
            held: VecDeque::new(),
            out: VecDeque::new(),
            ended: false,
        }))
    }

    fn decode(&mut self, fixture: &Fixture) -> Result<Vec<Frame>, JobError> {
        let mut previous: Option<Vec<u8>> = None;
        let mut frames = Vec::new();
        for p in &fixture.packets {
            let (kind, body) = p
                .data
                .split_first()
                .ok_or_else(|| JobError::new("DECODE_FAILED", "an empty packet"))?;
            let picture = match (kind, &previous) {
                (1, _) => body.to_vec(),
                (0, Some(prev)) => prev.iter().zip(body).map(|(a, b)| a ^ b).collect(),
                _ => {
                    return Err(JobError::new(
                        "DECODE_FAILED",
                        "a delta packet with no picture before it",
                    ));
                }
            };
            previous = Some(picture.clone());
            frames.push(Frame {
                info: FrameInfo {
                    bytes: picture.len() as u32,
                    pts: p.info.pts,
                    duration: 1,
                    keyframe: *kind == 1,
                },
                data: picture,
            });
        }
        Ok(frames)
    }

    fn bitstream_keys(&self, fixture: &Fixture) -> Keys {
        Keys::Checked(
            fixture
                .packets
                .iter()
                .map(|p| p.data.first() == Some(&1))
                .collect(),
        )
    }
}

struct RawdSession {
    faults: Faults,
    gop: u32,
    flag_gop: u32,
    luma: usize,
    count: u32,
    previous: Option<Vec<u8>>,
    held: VecDeque<Packet>,
    out: VecDeque<Packet>,
    ended: bool,
}

impl RawdSession {
    fn code(&mut self, f: &Frame) -> Packet {
        let mut picture = f.data.clone();
        for c in &mut picture[self.luma..] {
            *c = c.saturating_add(self.faults.chroma_offset);
        }
        let key = self.count.is_multiple_of(self.gop);
        let flag = self.count.is_multiple_of(self.flag_gop);
        self.count += 1;
        let body: Vec<u8> = match (&self.previous, key) {
            (Some(prev), false) => prev.iter().zip(&picture).map(|(a, b)| a ^ b).collect(),
            _ => picture.clone(),
        };
        self.previous = Some(picture);
        let mut data = vec![u8::from(key)];
        data.extend(body);
        Packet {
            info: PacketInfo {
                bytes: data.len() as u32,
                pts: f.info.pts,
                dts: Some(f.info.pts),
                duration: 1,
                keyframe: flag,
                stream: 0,
            },
            data,
        }
    }
}

impl EncodeSession for RawdSession {
    fn caps(&self) -> CodecCaps {
        CodecCaps {
            delay: self.faults.reported_delay,
            bit_exact: false,
        }
    }

    fn send(&mut self, frames: &[Frame]) -> Result<(), JobError> {
        for f in frames {
            if self.faults.drop == Some(f.info.pts) {
                continue;
            }
            let times = if self.faults.repeat == Some(f.info.pts) {
                2
            } else {
                1
            };
            for _ in 0..times {
                let p = self.code(f);
                if self.faults.hold {
                    self.held.push_back(p);
                } else {
                    self.out.push_back(p);
                }
            }
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<(Vec<Packet>, bool), JobError> {
        Ok((
            self.out.drain(..).collect(),
            self.ended || self.faults.early_end,
        ))
    }

    fn flush(&mut self) -> Result<(), JobError> {
        if !self.faults.lose_held {
            self.out.extend(self.held.drain(..));
        }
        self.ended = true;
        Ok(())
    }
}
