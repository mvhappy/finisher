//! [`StatelessDecoder`]: a [`CodecMachine`] over a [`StatelessBackend`], as a
//! [`LocalDecoder`] (not `Send`, Decision 3a).
//!
//! - `send` runs the framing checks and limits ([`check_unit`]) before the machine sees the
//!   packet, then the machine under `catch_unwind`: a panic (a parser's `unwrap` on hostile
//!   input) is `MEDIA_CORRUPT {reason: bitstream}`, and the machine is **poisoned**: dropped
//!   with its references, an open picture ended, and rebuilt from its factory at the next
//!   packet a fresh machine can start from ([`CodecMachine::is_keyframe`]); packets before it
//!   are `DECODE_FAILED {reason: afterCorrupt}`. Frames already shown stay in the queue. An
//!   error after `begin_picture` is handled the same way (the picture ended, its target freed),
//!   and is returned as it was.
//! - frames come out in the order the machine shows them, with the pts of the packet that
//!   showed them; at most [`OUTPUT_DEPTH`] stay surfaces, older ones are downloaded early.
//! - `flush` drops every frame and reference and starts a fresh machine (a seek).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use fin_core::CoreError;
use serde_json::json;

use super::guard::{Limits, check_unit};
use super::output::OutputQueue;
use super::surfaces::SurfacePool;
use super::{
    CodecMachine, OUTPUT_DEPTH, PictureDesc, StatelessBackend, SurfaceFormat, SurfaceId, Unit,
};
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
    /// Surfaces of `format` holding pictures up to `size`, with `extra` beyond the slots and
    /// the queue. The pool is kept while the format stays and the size is no larger than the
    /// pool's (Decision 8, revision 5: a smaller frame decodes into the existing surfaces); an
    /// increase or another format drains the queue and reallocates. It fails `CODEC_UNAVAILABLE
    /// {reason: refScaling}` when that needs a new pool while the machine still holds
    /// references, `MEDIA_LIMIT {limit: surfaces}` past Decision 8's bound, and `DECODE_FAILED
    /// {reason: size}` past the config's pixel limit.
    pub fn alloc(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
        extra: usize,
    ) -> Result<(), CoreError> {
        let pixels = u64::from(size.0) * u64::from(size.1);
        if size.0 == 0 || size.1 == 0 || pixels > u64::from(self.limits.max_pixels) {
            return Err(
                CoreError::new("DECODE_FAILED", "the picture is larger than allowed").with_details(
                    json!({
                        "reason": "size", "width": size.0, "height": size.1,
                        "maxPixels": self.limits.max_pixels,
                    }),
                ),
            );
        }
        if self.pool.matches(format, size, extra) {
            return Ok(());
        }
        while self
            .out
            .download_one(self.backend, self.pool, self.deadline)?
        {}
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
            if !self
                .out
                .download_one(self.backend, self.pool, self.deadline)?
            {
                let n = self.pool.len();
                return Err(
                    CoreError::new("MEDIA_LIMIT", "every decoder surface is in use")
                        .with_details(json!({ "limit": "surfaces", "count": n, "max": n })),
                );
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
            self.out
                .download_one(self.backend, self.pool, self.deadline)?;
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
    /// A machine returned with a picture begun and not ended (a machine bug): `flush` ends it.
    open: bool,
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
            open: false,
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

    /// The machine panicked or failed mid-picture and waits for a keyframe.
    pub fn poisoned(&self) -> bool {
        self.machine.is_none()
    }
}

impl<M: CodecMachine, B: StatelessBackend> StatelessDecoder<M, B> {
    /// Drops a machine that panicked or failed mid-picture: its references and its unended
    /// target go (the queued frames stay), an open picture is ended.
    fn poison(&mut self, open: bool) {
        self.end_open(open);
        self.machine = None;
        self.pool.reset(self.out.held());
    }

    /// Ends a picture left begun, so every `begin_picture` gets its `end_picture`.
    fn end_open(&mut self, open: bool) {
        if open || self.open {
            let _ = self.backend.end_picture();
        }
        self.open = false;
    }

    /// `MEDIA_CORRUPT {reason: bitstream}` for a caught panic.
    fn corrupt(&self) -> CoreError {
        let mut e = super::guard::corrupt("panic");
        e.details["backend"] = json!(self.backend.backend().0);
        e
    }
}

impl<M: CodecMachine, B: StatelessBackend> LocalDecoder for StatelessDecoder<M, B> {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        let mut machine = match self.machine.take() {
            Some(m) => m,
            None => {
                // Poisoned: only a packet a fresh machine starts from rebuilds it.
                let mut m = (self.make)();
                check_unit(m.codec(), data, &self.limits)?;
                let key = catch_unwind(AssertUnwindSafe(|| m.is_keyframe(data))).unwrap_or(false);
                if !key {
                    return Err(CoreError::new(
                        "DECODE_FAILED",
                        "the decoder waits for a keyframe after a corrupt packet",
                    )
                    .with_details(json!({
                        "reason": "afterCorrupt", "backend": self.backend.backend().0,
                    })));
                }
                m
            }
        };
        if let Err(e) = check_unit(machine.codec(), data, &self.limits) {
            self.machine = Some(machine);
            return Err(e);
        }
        self.end_open(false);
        let mut cx = Cx {
            backend: &mut self.backend,
            pool: &mut self.pool,
            out: &mut self.out,
            limits: &self.limits,
            deadline: self.deadline,
            open: false,
        };
        let r = catch_unwind(AssertUnwindSafe(|| machine.decode(data, pts, &mut cx)));
        let open = cx.open;
        match r {
            Ok(Ok(())) => {
                self.open = open;
                self.machine = Some(machine);
                Ok(())
            }
            // An error before any picture began (a missing reference, `refScaling`): the
            // machine's state is whole.
            Ok(Err(e)) if !open => {
                self.machine = Some(machine);
                Err(e)
            }
            // An error mid-picture: the picture is ended, its target freed and the machine
            // rebuilt at the next keyframe, as after a panic.
            Ok(Err(e)) => {
                drop(machine);
                self.poison(true);
                Err(e)
            }
            Err(_) => {
                drop(machine);
                self.poison(open);
                Err(self.corrupt())
            }
        }
    }

    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        self.out
            .next(&mut self.backend, &mut self.pool, self.deadline)
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        // Every frame shown is already queued: `receive` drains them.
        Ok(())
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        self.end_open(false);
        self.out.clear();
        self.pool.reset(std::iter::empty());
        self.machine = Some((self.make)());
        Ok(())
    }

    fn backend(&self) -> BackendId {
        self.backend.backend()
    }

    fn device_luid(&self) -> Option<u64> {
        self.backend.device_luid()
    }
}
