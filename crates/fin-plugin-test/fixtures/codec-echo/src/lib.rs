//! `@example/codec-echo` (plan 8H Task 28): a codec backend that echoes, for the media worker's
//! client tests and the codec profiles (Tasks 29–31).
//! - **decode**: each packet comes back as one frame of the same bytes, pts, duration and key
//!   flag, one packet late (`delay` 1), so a flush is needed for the last; a packet that is not
//!   one frame of the stream's size (a truncated one) is refused with a typed error;
//! - **encode**: each frame comes back as one packet of the same bytes, `dts = pts`, a key frame
//!   every `gop` frames (`config.gop`, default 1) or where the frame asks for one;
//! - **demux**: the granted source file in [`CHUNK`]-byte packets on stream 0 (`echo`, a 1 ms
//!   time base), pts the chunk's index;
//! - at most [`MAX_SESSIONS`] sessions at once.
//!
//! Faults, from a decode session's `config`: `crashAfterPackets: n` panics at the packet after
//! the `n`th (the helper process dies mid-stream); `stallFrames: true` makes every frame read
//! write `codec-echo: stalled` to stderr and wait for the cancel (a decoder that never
//! answers); `failSendAt: n` fails the send of packet `n` (counted from 0); `failNextAfter: n`
//! fails the frame read after `n` frames came out; `hugeError: true` fails every send with an
//! error far over a header; `deepError: true` with an error whose details nest 200 deep. A
//! source file that starts with [`DEN0`], [`DUP`], [`STRAY`] or [`HUGE`] demuxes with a `x/0`
//! time base, stream 0 listed twice, packets of stream 7, or a container name over a header.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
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
/// A source that starts so demuxes with a time base of `1/0`.
pub const DEN0: &[u8] = b"ECHO:den0";
/// A source that starts so lists stream 0 twice.
pub const DUP: &[u8] = b"ECHO:dup";
/// A source that starts so demuxes into packets of stream 7, which it does not list.
pub const STRAY: &[u8] = b"ECHO:stray";
/// A source that starts so names a container of 300 KiB (a `demux.open` reply over a header).
pub const HUGE: &[u8] = b"ECHO:huge";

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
    fail_send_at: Option<u64>,
    fail_next_after: Option<u64>,
    huge_error: bool,
    deep_error: bool,
}

impl Faults {
    fn of(open: &CodecOpen) -> Faults {
        let n = |k: &str| open.config.get(k).and_then(|v| v.as_u64());
        let on = |k: &str| open.config.get(k).and_then(|v| v.as_bool()) == Some(true);
        Faults {
            crash_after: n("crashAfterPackets"),
            stall: on("stallFrames"),
            fail_send_at: n("failSendAt"),
            fail_next_after: n("failNextAfter"),
            huge_error: on("hugeError"),
            deep_error: on("deepError"),
        }
    }
}

fn failed(msg: String) -> PluginError {
    PluginError::new("PLUGIN_COMMAND_FAILED", msg)
}

impl CodecBackend for Echo {
    fn decoder(
        &mut self,
        open: &CodecOpen,
        _extradata: &[u8],
        _cancel: &Cancel,
    ) -> Result<(Box<dyn Decoder>, CodecCaps), PluginError> {
        let s = &open.stream;
        let d = EchoDecoder {
            faults: Faults::of(open),
            frame_bytes: s.format.frame_bytes(s.width, s.height),
            seen: 0,
            out_count: 0,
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

    fn demuxer(&mut self, mut source: File, _cancel: &Cancel) -> Result<Demuxed, PluginError> {
        let mut head = Vec::new();
        (&mut source).take(16).read_to_end(&mut head)?;
        source.seek(SeekFrom::Start(0))?;
        let stream = |den| DemuxStream {
            index: 0,
            codec: "echo".into(),
            time_base: TimeBase { num: 1, den },
        };
        let streams = if head.starts_with(DEN0) {
            vec![stream(0)]
        } else if head.starts_with(DUP) {
            vec![stream(1000), stream(1000)]
        } else {
            vec![stream(1000)]
        };
        let packet_stream = if head.starts_with(STRAY) { 7 } else { 0 };
        let container = if head.starts_with(HUGE) {
            "e".repeat(300 << 10)
        } else {
            "echo".into()
        };
        Ok(Demuxed {
            demuxer: Box::new(EchoDemuxer {
                source,
                index: 0,
                stream: packet_stream,
            }),
            container,
            streams,
        })
    }

    fn max_sessions(&self) -> usize {
        MAX_SESSIONS
    }
}

struct EchoDecoder {
    faults: Faults,
    /// A frame's size, when the stream's has one.
    frame_bytes: Option<u64>,
    seen: u64,
    out_count: u64,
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
        if self.faults.deep_error {
            let mut deep = fin_plugin_sdk::serde_json::Value::Null;
            for _ in 0..200 {
                deep = fin_plugin_sdk::serde_json::Value::Array(vec![deep]);
            }
            return Err(failed("codec-echo: a deep error".into()).with("deep", deep));
        }
        if self.faults.huge_error {
            return Err(failed("x".repeat(400_000)).with("blob", "y".repeat(400_000)));
        }
        if self.faults.fail_send_at == Some(self.seen) {
            return Err(failed(format!("codec-echo: packet {} refused", self.seen)));
        }
        if let Some(want) = self.frame_bytes
            && packet.data.len() as u64 != want
        {
            return Err(failed(format!(
                "codec-echo: a packet of {} bytes is not a frame of {want}",
                packet.data.len()
            )));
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
            let _ = writeln!(std::io::stderr(), "codec-echo: stalled");
            while !cancel.is_cancelled() {
                std::thread::sleep(Duration::from_millis(10));
            }
            return Err(cancel.error());
        }
        if self.faults.fail_next_after == Some(self.out_count) {
            return Err(failed(format!("codec-echo: frame {} lost", self.out_count)));
        }
        Ok(match self.out.pop_front() {
            Some(f) => {
                self.out_count += 1;
                Next::Item(f)
            }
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
    stream: u32,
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
            stream: self.stream,
        };
        self.index += 1;
        Ok(Next::Item(Packet { info, data }))
    }
}
