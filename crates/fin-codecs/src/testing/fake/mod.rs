//! Fake decoders and encoders (plan 6B-1 Task 3): correct, hanging, stalling, failing and
//! corrupt, under the names and classes of `fin_media::backend::BACKENDS` (the encoders in
//! `encoder.rs`).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fin_core::CoreError;
use fin_media::backend::BackendEntry;
use fin_media::{ColourTags, PixelFormat, Size, VideoCodec};
use serde_json::json;

use crate::config::{DecoderConfig, StreamDesc};
use crate::frame::{DecodedFrame, Plane};
use crate::registry::{DecoderBackend, entry};
use crate::traits::{BackendId, VideoDecoder};

mod encoder;
pub mod gate;
pub use encoder::{EncodeBehaviour, FakeEncoderBackend, H264Script, Late, LatePhase};

/// Blocks the calling thread for good (a stalled hardware session).
fn block_forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeBehaviour {
    Correct,
    /// `open` fails.
    FailOpen,
    /// Every packet is `DECODE_FAILED`.
    Corrupt,
    /// `send` blocks for good (a wedged hardware decoder).
    Hang,
    /// The first session's `send` blocks for good, as [`DecodeBehaviour::Hang`]; every later
    /// `open` fails, as [`DecodeBehaviour::FailOpen`] (the next candidate decodes), so only one
    /// session ever waits on it.
    HangOnce,
    /// `send` of packet `n` (0-based, per session) and later blocks for good.
    HangAfter(u32),
    /// `send` of packet `n` (0-based, per session) fails `GPU_UNAVAILABLE {reason:
    /// deviceRemoved}` (6B-2 Decision 9).
    RemovedAfter(u32),
    /// `send` of packet `n` (0-based, per session) fails `GPU_UNAVAILABLE {reason: stalled}`
    /// (the backend's own wait on the GPU ran out, 6B-2 Task 12).
    StalledAfter(u32),
}

/// A decoder backend named after a `BACKENDS` entry.
pub struct FakeDecoderBackend {
    pub name: &'static str,
    pub hw: bool,
    pub codecs: Vec<VideoCodec>,
    /// The deepest bit depth it decodes.
    pub max_depth: u8,
    pub behaviour: DecodeBehaviour,
    /// Sessions opened.
    pub opened: AtomicU32,
    /// Every `send`: the thread's name and the packet's pts, over all sessions.
    pub sent: Arc<Mutex<Vec<(String, i64)>>>,
    /// Writes [`HANG_NOTICE`] to stderr as a session's `send` starts to hang: a test driving
    /// the fake in another process waits for it instead of for a guessed time.
    pub announce_hangs: bool,
}

/// The line a fake decoder [`FakeDecoderBackend::announcing_hangs`] writes to stderr when a
/// `send` starts to block.
pub const HANG_NOTICE: &str = "fin-codecs fake decoder: send hangs";

impl FakeDecoderBackend {
    pub fn new(name: &'static str, hw: bool, codecs: &[VideoCodec]) -> FakeDecoderBackend {
        FakeDecoderBackend {
            name,
            hw,
            codecs: codecs.to_vec(),
            max_depth: 10,
            behaviour: DecodeBehaviour::Correct,
            opened: AtomicU32::new(0),
            sent: Arc::default(),
            announce_hangs: false,
        }
    }

    pub fn announcing_hangs(mut self) -> Self {
        self.announce_hangs = true;
        self
    }

    pub fn behaving(mut self, b: DecodeBehaviour) -> Self {
        self.behaviour = b;
        self
    }

    pub fn max_depth(mut self, d: u8) -> Self {
        self.max_depth = d;
        self
    }

    pub fn arc(self) -> Arc<FakeDecoderBackend> {
        Arc::new(self)
    }
}

impl DecoderBackend for FakeDecoderBackend {
    fn entry(&self) -> &'static BackendEntry {
        entry(self.name)
    }

    fn hw(&self) -> bool {
        self.hw
    }

    fn decodes(&self, s: &StreamDesc) -> bool {
        self.codecs.contains(&s.codec) && s.bit_depth <= self.max_depth
    }

    fn open(&self, _cfg: &DecoderConfig) -> Result<Box<dyn VideoDecoder>, CoreError> {
        let spent =
            self.behaviour == DecodeBehaviour::HangOnce && self.opened.load(Ordering::SeqCst) > 0;
        if self.behaviour == DecodeBehaviour::FailOpen || spent {
            return Err(
                CoreError::new("DECODE_FAILED", "the fake decoder did not open")
                    .with_details(json!({ "backend": self.name })),
            );
        }
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeDecoder {
            name: self.name,
            hw: self.hw,
            behaviour: self.behaviour,
            packets: 0,
            sent: self.sent.clone(),
            queue: VecDeque::new(),
            announce_hangs: self.announce_hangs,
        }))
    }
}

struct FakeDecoder {
    name: &'static str,
    hw: bool,
    behaviour: DecodeBehaviour,
    /// Packets sent to this session.
    packets: u32,
    sent: Arc<Mutex<Vec<(String, i64)>>>,
    queue: VecDeque<i64>,
    announce_hangs: bool,
}

impl FakeDecoder {
    fn hang(&self) -> ! {
        if self.announce_hangs {
            eprintln!("{HANG_NOTICE}");
        }
        block_forever()
    }
}

impl VideoDecoder for FakeDecoder {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        let n = self.packets;
        self.packets += 1;
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        self.sent
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((thread, pts));
        match self.behaviour {
            DecodeBehaviour::Hang | DecodeBehaviour::HangOnce => self.hang(),
            DecodeBehaviour::HangAfter(k) if n >= k => self.hang(),
            DecodeBehaviour::RemovedAfter(k) if n >= k => {
                return Err(crate::session_decode::device_removed(self.name));
            }
            DecodeBehaviour::StalledAfter(k) if n >= k => {
                let waited = Duration::from_millis(1000);
                return Err(crate::session_decode::stalled(self.name, waited));
            }
            DecodeBehaviour::Corrupt => {
                return Err(CoreError::new("DECODE_FAILED", "corrupt sample")
                    .with_details(json!({ "backend": self.name })));
            }
            _ => {}
        }
        // A packet starting with `H` is a hidden frame: decoded, never shown.
        if data.first() != Some(&b'H') {
            self.queue.push_back(pts);
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        Ok(self.queue.pop_front().map(|pts| {
            let plane = |w: u32, h: u32| Plane {
                data: vec![128; (w * h) as usize],
                stride: w as usize,
                width: w,
                height: h,
            };
            DecodedFrame {
                pts,
                format: PixelFormat::I420,
                size: Size::new(16, 16),
                planes: [plane(16, 16), plane(8, 8), plane(8, 8)],
                colour: ColourTags::BT709,
                hw: self.hw,
                tone_mapped: None,
            }
        }))
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        Ok(())
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        self.queue.clear();
        Ok(())
    }

    fn backend(&self) -> BackendId {
        BackendId(self.name)
    }
}
