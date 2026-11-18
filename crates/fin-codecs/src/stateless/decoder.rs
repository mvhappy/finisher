//! [`StatelessDecoder`]: a [`CodecMachine`] over a [`StatelessBackend`], as a
//! [`LocalDecoder`] (not `Send`, Decision 3a).
//!
//! - `send` runs the framing checks and limits ([`check_unit`]) before the machine sees the
//!   packet, then the machine under `catch_unwind`: a panic (a parser's `unwrap` on hostile
//!   input) is `MEDIA_CORRUPT {reason: bitstream}`, and the machine is **poisoned**: dropped
//!   with its references, an open picture ended, and rebuilt from its factory at the next
//!   packet a fresh machine can start from ([`CodecMachine::is_keyframe`]); packets before it
//!   are `DECODE_FAILED {reason: afterCorrupt}`. Frames already shown stay in the queue.
//! - frames come out in the order the machine shows them, with the pts of the packet that
//!   showed them; at most [`OUTPUT_DEPTH`] stay surfaces, older ones are downloaded early.
//! - `flush` drops every frame and reference and starts a fresh machine (a seek).

use std::time::Duration;

use fin_core::CoreError;
use serde_json::json;

use super::guard::{Limits, check_unit};
use super::output::OutputQueue;
use super::surfaces::SurfacePool;
use super::{CodecMachine, OUTPUT_DEPTH, PictureDesc, StatelessBackend, SurfaceFormat, SurfaceId, Unit};
use crate::frame::DecodedFrame;
use crate::session_decode::LocalDecoder;
use crate::traits::BackendId;

/// What a machine drives while it decodes one packet.
pub struct Cx<'a> {
    backend: &'a mut dyn StatelessBackend,
    pool: &'a mut SurfacePool,
    out: &'a mut OutputQueue,
    limits: &'a Limits,
    deadline: Duration,
    /// A picture is begun and not ended.
    open: bool,
}

impl Cx<'_> {
    /// Surfaces of `format` at `size` with `extra` beyond the slots and the queue (AV1 grain
    /// outputs). A change drains the queue first; it fails `CODEC_UNAVAILABLE {reason:
    /// refScaling}` while the machine still holds references (VP9 reference scaling is the
    /// machine's, with a backend that can), `MEDIA_LIMIT {limit: surfaces}` past Decision 8's
    /// bound, and `DECODE_FAILED {reason: size}` past the config's pixel limit.
    pub fn alloc(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
        extra: usize,
    ) -> Result<(), CoreError> {
        if self.pool.matches(format, size, extra) {
            return Ok(());
        }
        let pixels = u64::from(size.0) * u64::from(size.1);
        if size.0 == 0 || size.1 == 0 || pixels > u64::from(self.limits.max_pixels) {
            return Err(CoreError::new("DECODE_FAILED", "the picture is larger than allowed")
                .with_details(json!({
                    "reason": "size", "width": size.0, "height": size.1,
                    "maxPixels": self.limits.max_pixels,
                })));
        }
        while self.out.download_one(self.backend, self.pool, self.deadline)? {}
        if self.pool.in_use() > 0 {
            return Err(CoreError::new(
                "CODEC_UNAVAILABLE",
                "the stream changes size while frames still reference the old size",
            )
            .with_details(json!({ "reason": "refScaling", "backend": self.backend.backend().0 })));
        }
        self.pool.alloc(self.backend, format, size, extra)
    }

    /// The surfaces' format and size now (`None` before the first `alloc`).
    pub fn surfaces(&self) -> Option<(SurfaceFormat, (u32, u32))> {
        self.pool.format().map(|f| (f, self.pool.size()))
    }

    /// A free surface to decode into, held once by the caller.
    pub fn target(&mut self) -> Result<SurfaceId, CoreError> {
        loop {
            if let Some(s) = self.pool.acquire() {
                return Ok(s);
            }
            if !self.out.download_one(self.backend, self.pool, self.deadline)? {
                let n = self.pool.len();
                return Err(CoreError::new("MEDIA_LIMIT", "every decoder surface is in use")
                    .with_details(json!({ "limit": "surfaces", "count": n, "max": n })));
            }
        }
    }

    pub fn retain(&mut self, s: SurfaceId) {
        self.pool.retain(s);
    }

    pub fn release(&mut self, s: SurfaceId) {
        self.pool.release(s);
    }

    pub fn begin(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError> {
        self.backend.begin_picture(pic)?;
        self.open = true;
        Ok(())
    }

    pub fn submit(&mut self, unit: &Unit<'_>) -> Result<(), CoreError> {
        self.backend.submit(unit)
    }

    pub fn end(&mut self) -> Result<(), CoreError> {
        self.open = false;
        self.backend.end_picture()
    }

    /// Shows `s` with `pts` (the queue holds it until its download).
    pub fn output(&mut self, s: SurfaceId, pts: i64) -> Result<(), CoreError> {
        self.out.push(self.pool, s, pts);
        while self.out.pending() > OUTPUT_DEPTH {
            self.out.download_one(self.backend, self.pool, self.deadline)?;
        }
        Ok(())
    }
}

/// A stateless decoder: `M` parses and decides, `B` decodes.
pub struct StatelessDecoder<M: CodecMachine, B: StatelessBackend> {
    make: Box<dyn FnMut() -> M>,
    machine: Option<M>,
    backend: B,
    pool: SurfacePool,
    out: OutputQueue,
    limits: Limits,
    deadline: Duration,
    finished: bool,
}

impl<M: CodecMachine, B: StatelessBackend> StatelessDecoder<M, B> {
    /// `make` builds a fresh machine (at the start, after a flush, after a poisoning).
    pub fn new(
        mut make: impl FnMut() -> M + 'static,
        backend: B,
        limits: Limits,
        deadline: Duration,
    ) -> Self {
        let machine = Some(make());
        StatelessDecoder {
            make: Box::new(make),
            machine,
            backend,
            pool: SurfacePool::default(),
            out: OutputQueue::default(),
            limits,
            deadline,
            finished: false,
        }
    }

    /// The backend (tests read a recording backend's calls).
    pub fn backend_ref(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Surfaces held by the machine or the queue.
    pub fn surfaces_in_use(&self) -> usize {
        self.pool.in_use()
    }

    /// The machine panicked and waits for a keyframe.
    pub fn poisoned(&self) -> bool {
        self.machine.is_none()
    }

    fn cx(&mut self) -> Cx<'_> {
        Cx {
            backend: &mut self.backend,
            pool: &mut self.pool,
            out: &mut self.out,
            limits: &self.limits,
            deadline: self.deadline,
            open: false,
        }
    }
}

impl<M: CodecMachine, B: StatelessBackend> LocalDecoder for StatelessDecoder<M, B> {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        self.finished = false;
        let codec = match &self.machine {
            Some(m) => m.codec(),
            None => (self.make)().codec(),
        };
        check_unit(codec, data, &self.limits)?;
        let mut machine = self.machine.take().unwrap_or_else(|| (self.make)());
        let r = machine.decode(data, pts, &mut self.cx());
        self.machine = Some(machine);
        r
    }

    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        self.out.next(&mut self.backend, &mut self.pool, self.deadline)
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        self.finished = true;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        self.out.clear();
        self.pool.reset(std::iter::empty());
        self.machine = Some((self.make)());
        self.finished = false;
        Ok(())
    }

    fn backend(&self) -> BackendId {
        self.backend.backend()
    }
}
