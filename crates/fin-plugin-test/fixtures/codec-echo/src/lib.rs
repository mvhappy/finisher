//! `@example/codec-echo` (plan 8H Task 28): a codec backend that echoes, for the media worker's
//! client tests and the codec profiles (Tasks 29–31).
//! - **decode**: each packet comes back as one frame of the same bytes, pts, duration and key
//!   flag, one packet late (`delay` 1), so a flush is needed for the last;
//! - **encode**: each frame comes back as one packet of the same bytes, `dts = pts`, a key frame
//!   every `gop` frames (`config.gop`, default 1) or where the frame asks for one;
//! - **demux**: the granted source file in [`CHUNK`]-byte packets on stream 0 (`echo`, a 1 ms
//!   time base), pts the chunk's index;
//! - at most [`MAX_SESSIONS`] sessions at once.
//!
//! Faults, from a session's `config`: `crashAfterPackets: n` panics at the packet after the
//! `n`th (the helper process dies mid-stream); `stallFrames: true` makes every frame read wait
//! for the cancel (a decoder that never answers).

use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::time::Duration;

use fin_plugin_sdk::PluginError;
use fin_plugin_sdk::codec::{
    Cancel, CodecBackend, CodecCaps, CodecOpen, Decoder, DemuxStream, Demuxed, Demuxer, Encoder,
    Frame, FrameInfo, Next, Packet, PacketInfo, TimeBase,
};

/// The helper id the echo backend runs as.
pub const HELPER_ID: &str = "codec-echo";
/// A demuxed packet's size, at most.
pub const CHUNK: usize = 4096;
/// Sessions open at once, at most.
pub const MAX_SESSIONS: usize = 2;

/// Runs the echo backend as the codec helper [`HELPER_ID`] and exits.
pub fn run() -> ! {
    fin_plugin_sdk::codec::run(HELPER_ID, Echo)
}

/// The echo backend.
#[derive(Debug, Default)]
pub struct Echo;

struct Faults {
    crash_after: Option<u64>,
    stall: bool,
}

impl Faults {
    fn of(open: &CodecOpen) -> Faults {
        Faults {
            crash_after: open
                .config
                .get("crashAfterPackets")
                .and_then(|v| v.as_u64()),
            stall: open.config.get("stallFrames").and_then(|v| v.as_bool()) == Some(true),
        }
    }
}

impl CodecBackend for Echo {
    fn decoder(
        &mut self,
        open: &CodecOpen,
        _extradata: &[u8],
        _cancel: &Cancel,
    ) -> Result<(Box<dyn Decoder>, CodecCaps), PluginError> {
        let d = EchoDecoder {
            faults: Faults::of(open),
            seen: 0,
            held: None,
            out: VecDeque::new(),
            flushed: false,
        };
        let caps = CodecCaps {
            delay: 1,
            bit_exact: true,
        };
        Ok((Box::new(d), caps))
    }

    fn encoder(
        &mut self,
        open: &CodecOpen,
        _extradata: &[u8],
        _cancel: &Cancel,
    ) -> Result<(Box<dyn Encoder>, CodecCaps), PluginError> {
        let gop = open
            .config
            .get("gop")
            .and_then(|v| v.as_u64())
            .unwrap_or(1)
            .max(1);
        let e = EchoEncoder {
            gop,
            count: 0,
            out: VecDeque::new(),
            flushed: false,
        };
        Ok((Box::new(e), CodecCaps::default()))
    }

    fn demuxer(&mut self, source: File, _cancel: &Cancel) -> Result<Demuxed, PluginError> {
        Ok(Demuxed {
            demuxer: Box::new(EchoDemuxer { source, index: 0 }),
            container: "echo".into(),
            streams: vec![DemuxStream {
                index: 0,
                codec: "echo".into(),
                time_base: TimeBase { num: 1, den: 1000 },
            }],
        })
    }

    fn max_sessions(&self) -> usize {
        MAX_SESSIONS
    }
}

struct EchoDecoder {
    faults: Faults,
    seen: u64,
    held: Option<Packet>,
    out: VecDeque<Frame>,
    flushed: bool,
}

fn frame_of(p: Packet) -> Frame {
    Frame {
        info: FrameInfo {
            bytes: p.info.bytes,
            pts: p.info.pts,
            duration: p.info.duration,
            keyframe: p.info.keyframe,
        },
        data: p.data,
    }
}

impl Decoder for EchoDecoder {
    fn send(&mut self, packet: Packet, _cancel: &Cancel) -> Result<(), PluginError> {
        if self.faults.crash_after.is_some_and(|n| self.seen >= n) {
            panic!(
                "codec-echo: crashing after {} packets, as configured",
                self.seen
            );
        }
        self.seen += 1;
        if let Some(p) = self.held.replace(packet) {
            self.out.push_back(frame_of(p));
        }
        Ok(())
    }

    fn flush(&mut self, _cancel: &Cancel) -> Result<(), PluginError> {
        if let Some(p) = self.held.take() {
            self.out.push_back(frame_of(p));
        }
        self.flushed = true;
        Ok(())
    }

    fn next(&mut self, cancel: &Cancel) -> Result<Next<Frame>, PluginError> {
        if self.faults.stall {
            while !cancel.is_cancelled() {
                std::thread::sleep(Duration::from_millis(10));
            }
            return Err(cancel.error());
        }
        Ok(match self.out.pop_front() {
            Some(f) => Next::Item(f),
            None if self.flushed => Next::Eos,
            None => Next::Pending,
        })
    }
}

struct EchoEncoder {
    gop: u64,
    count: u64,
    out: VecDeque<Packet>,
    flushed: bool,
}

impl Encoder for EchoEncoder {
    fn send(&mut self, frame: Frame, _cancel: &Cancel) -> Result<(), PluginError> {
        let keyframe = frame.info.keyframe || self.count.is_multiple_of(self.gop);
        self.count += 1;
        self.out.push_back(Packet {
            info: PacketInfo {
                bytes: frame.info.bytes,
                pts: frame.info.pts,
                dts: Some(frame.info.pts),
                duration: frame.info.duration,
                keyframe,
                stream: 0,
            },
            data: frame.data,
        });
        Ok(())
    }

    fn flush(&mut self, _cancel: &Cancel) -> Result<(), PluginError> {
        self.flushed = true;
        Ok(())
    }

    fn next(&mut self, _cancel: &Cancel) -> Result<Next<Packet>, PluginError> {
        Ok(match self.out.pop_front() {
            Some(p) => Next::Item(p),
            None if self.flushed => Next::Eos,
            None => Next::Pending,
        })
    }
}

struct EchoDemuxer {
    source: File,
    index: i64,
}

impl Demuxer for EchoDemuxer {
    fn next(&mut self, _cancel: &Cancel) -> Result<Next<Packet>, PluginError> {
        let mut data = Vec::with_capacity(CHUNK);
        (&mut self.source)
            .take(CHUNK as u64)
            .read_to_end(&mut data)?;
        if data.is_empty() {
            return Ok(Next::Eos);
        }
        let info = PacketInfo {
            bytes: data.len() as u32,
            pts: self.index,
            dts: Some(self.index),
            duration: 1,
            keyframe: true,
            stream: 0,
        };
        self.index += 1;
        Ok(Next::Item(Packet { info, data }))
    }
}
