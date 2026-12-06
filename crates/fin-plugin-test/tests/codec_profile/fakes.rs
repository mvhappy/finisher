//! Fixture backends for the profile's own tests: an in-process decoder of the harness's `raw`
//! codec (each packet is the picture itself) with one fault at a time, and a codec helper
//! that writes past its reply slot.

use std::collections::VecDeque;
use std::io::{Seek, SeekFrom, Write};
use std::time::Duration;

use fin_jobs::helper::{Helper, HelperCtx};
use fin_jobs::worker::CancelToken;
use fin_jobs::{Attach, FileMode, HelperKind, JobError};
use fin_plugin_api::manifest::{CodecBackendCaps, CodecChroma, SeekCost};
use fin_plugin_api::protocol::codec::{ALIVE_MS, ALIVE_SLOT, REPLY_SLOT, REPLY_SLOTS};
use fin_plugin_test::profiles::codec::fixtures::{
    self, blake3_hex, frame_id, picture, raw_fixture,
};
use fin_plugin_test::profiles::codec::{
    CodecCaps, Declared, Fixture, Frame, FrameInfo, Packet, Reference, Session, Subject,
};
use fin_shm::{RingSpec, RingWriter};

/// One fault of the raw decoder (all off: a conforming backend).
#[derive(Debug, Clone, Copy, Default)]
pub struct Faults {
    /// Frames 2 and 3 come out with each other's pictures.
    pub swap: bool,
    /// One luma sample outside the frame-id code is off by one (the id still reads).
    pub perturb: bool,
    /// Each frame is the picture of the packets seen since the session opened (a decoder that
    /// needs the whole stream before any frame is right).
    pub from_start: bool,
    /// `codec.open` is refused although the stream is declared.
    pub refuse_open: bool,
    /// The session reports this `bitExact` instead of the declared one.
    pub report_bit_exact: Option<bool>,
    /// Packets held before the first frame; the session reports a delay of `reported_delay`.
    pub hold: usize,
    pub reported_delay: u32,
    /// Panics on a packet shorter than a frame.
    pub panic_on_short: bool,
    /// Panics on a picture that carries no frame id.
    pub panic_on_noise: bool,
    /// Once cancelled, a read takes this long and ignores the cancel.
    pub slow_cancel: Option<Duration>,
}

/// The raw decoder.
pub struct Raw {
    pub faults: Faults,
    pub declared_bit_exact: bool,
}

/// The `raw` stream at the generated size.
pub fn raw_stream() -> fin_plugin_test::profiles::codec::CodecStream {
    fixtures::stream("raw", None)
}

/// The raw fixture, with its T3 reference (each picture's BLAKE3).
pub fn raw_set() -> Vec<Fixture> {
    let mut f = raw_fixture(&raw_stream());
    f.reference = Some(Reference {
        digest: blake3_hex,
        frames: f.packets.iter().map(|p| blake3_hex(&p.data)).collect(),
    });
    vec![f]
}

/// What the raw decoder declares.
pub fn declared(bit_exact: bool, seek: SeekCost) -> Declared {
    Declared {
        id: "raw".into(),
        decode: vec![CodecBackendCaps {
            codec: "raw".into(),
            profiles: Vec::new(),
            bit_depths: vec![8],
            chroma: vec![CodecChroma::Yuv420],
        }],
        bit_exact,
        seek_cost: Some(seek),
    }
}

impl Subject for Raw {
    fn open(
        &mut self,
        fixture: &Fixture,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Session + '_>, JobError> {
        if self.faults.refuse_open {
            return Err(JobError::new(
                "PLUGIN_COMMAND_FAILED",
                "this backend does not decode raw",
            ));
        }
        let s = &fixture.stream;
        Ok(Box::new(RawSession {
            faults: self.faults,
            bit_exact: self
                .faults
                .report_bit_exact
                .unwrap_or(self.declared_bit_exact),
            cancel: cancel.clone(),
            frame_bytes: (s.width * s.height * 3 / 2) as usize,
            stream: s.clone(),
            held: VecDeque::new(),
            out: VecDeque::new(),
            seen: 0,
            flushed: false,
        }))
    }
}

struct RawSession {
    faults: Faults,
    bit_exact: bool,
    cancel: CancelToken,
    frame_bytes: usize,
    stream: fin_plugin_test::profiles::codec::CodecStream,
    held: VecDeque<Packet>,
    out: VecDeque<Frame>,
    seen: u32,
    flushed: bool,
}

impl RawSession {
    fn check_cancel(&self) -> Result<(), JobError> {
        if self.cancel.is_cancelled() {
            if let Some(d) = self.faults.slow_cancel {
                // wall-clock: the fault is a backend that takes this long to notice.
                std::thread::sleep(d);
                return Ok(());
            }
            return Err(JobError::cancelled());
        }
        Ok(())
    }

    fn decode(&mut self, p: Packet) -> Frame {
        let (w, h) = (self.stream.width, self.stream.height);
        let mut data = match p.info.pts {
            _ if self.faults.from_start => picture(self.seen - 1, w, h),
            2 if self.faults.swap => picture(3, w, h),
            3 if self.faults.swap => picture(2, w, h),
            _ => p.data,
        };
        if self.faults.perturb {
            let last = self.stream.width as usize * self.stream.height as usize - 1;
            data[last] ^= 1;
        }
        Frame {
            info: FrameInfo {
                bytes: data.len() as u32,
                pts: p.info.pts,
                duration: p.info.duration,
                keyframe: p.info.keyframe,
            },
            data,
        }
    }

    fn release(&mut self, keep: usize) {
        while self.held.len() > keep {
            let p = self.held.pop_front().expect("held");
            let f = self.decode(p);
            self.out.push_back(f);
        }
    }
}

impl Session for RawSession {
    fn caps(&self) -> CodecCaps {
        CodecCaps {
            delay: self.faults.reported_delay,
            bit_exact: self.bit_exact,
        }
    }

    fn send(&mut self, packets: &[Packet]) -> Result<(), JobError> {
        self.check_cancel()?;
        for p in packets {
            if p.data.len() != self.frame_bytes {
                assert!(!self.faults.panic_on_short, "raw: a short packet");
                return Err(JobError::new(
                    "DECODE_FAILED",
                    format!("a packet of {} bytes is not a frame", p.data.len()),
                ));
            }
            if self.faults.panic_on_noise {
                assert!(frame_id(&p.data, &self.stream).is_some(), "raw: noise");
            }
            self.seen += 1;
            self.held.push_back(p.clone());
        }
        self.release(self.faults.hold);
        Ok(())
    }

    fn receive(&mut self) -> Result<(Vec<Frame>, bool), JobError> {
        self.check_cancel()?;
        let frames: Vec<Frame> = self.out.drain(..).collect();
        Ok((frames, self.flushed && self.held.is_empty()))
    }

    fn flush(&mut self) -> Result<(), JobError> {
        self.check_cancel()?;
        self.release(0);
        self.flushed = true;
        Ok(())
    }
}

/// A codec helper that writes past its reply slot: before any reply, its reply slot says it
/// holds more bytes than a slot has. It keeps its liveness counter going, so the client sees
/// the breach, not a crash.
pub struct PastSlot;

impl Helper for PastSlot {
    fn kind(&self) -> HelperKind {
        HelperKind::Codec
    }

    fn id(&self) -> &str {
        "past-slot"
    }

    fn run(&mut self, attach: &Attach, ctx: &mut HelperCtx<'_>) -> Result<(), JobError> {
        let fail = |e: String| JobError::new("INTERNAL", e);
        let grant = attach
            .files
            .iter()
            .find(|f| f.mode == FileMode::ReadWrite)
            .ok_or_else(|| fail("no reply ring".into()))?;
        let bytes = grant.bytes.ok_or_else(|| fail("no size".into()))?;
        let one = RingSpec {
            slot_bytes: 1,
            slots: REPLY_SLOTS,
        };
        let offset = one
            .layout()
            .map_err(|_| fail("no ring layout".into()))?
            .data_offset;
        let spec = RingSpec {
            slot_bytes: (bytes - offset) / u64::from(REPLY_SLOTS),
            slots: REPLY_SLOTS,
        };
        let layout = spec.layout().map_err(|_| fail("no ring layout".into()))?;
        let mut ring =
            RingWriter::open_sized(&grant.path, spec, bytes).map_err(|e| fail(e.message))?;
        // The slot table entry of the reply slot: a finished `seq`, a `len` past the slot.
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&grant.path)
            .map_err(|e| fail(e.to_string()))?;
        let mut entry = 2u64.to_le_bytes().to_vec();
        entry.extend_from_slice(&(spec.slot_bytes + 4096).to_le_bytes());
        file.seek(SeekFrom::Start(layout.seq_offset(REPLY_SLOT)))
            .and_then(|_| file.write_all(&entry))
            .map_err(|e| fail(e.to_string()))?;
        let cancel = ctx.cancel_token();
        let mut n = 0u64;
        while !cancel.is_cancelled() {
            n += 1;
            ring.write_slot(ALIVE_SLOT, &n.to_le_bytes())
                .map_err(|e| fail(e.message))?;
            // wall-clock: the liveness counter's cadence.
            std::thread::sleep(Duration::from_millis(ALIVE_MS));
        }
        Ok(())
    }
}
