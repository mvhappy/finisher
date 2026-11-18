//! Hardware decoder sessions and `DECODER_HUNG` (6B-2 plan Decisions 3a and 9; stub).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fin_container::VideoTrack;
use fin_core::CoreError;
use fin_media::SampleTable;
use serde_json::json;

use crate::av1::DecodeThreads;
use crate::config::{AdapterBinding, DecoderConfig};
use crate::frame::DecodedFrame;
use crate::registry::DecoderBackend;
use crate::traits::{BackendId, VideoDecoder};

/// The [`VideoDecoder`] methods without the `Send` bound: what a session's thread drives.
pub trait LocalDecoder {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError>;
    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError>;
    fn finish(&mut self) -> Result<(), CoreError>;
    fn flush(&mut self) -> Result<(), CoreError>;
    fn backend(&self) -> BackendId;
    fn device_luid(&self) -> Option<u64> {
        None
    }
}

impl LocalDecoder for Box<dyn VideoDecoder> {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        (**self).send(data, pts)
    }
    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        (**self).receive()
    }
    fn finish(&mut self) -> Result<(), CoreError> {
        (**self).finish()
    }
    fn flush(&mut self) -> Result<(), CoreError> {
        (**self).flush()
    }
    fn backend(&self) -> BackendId {
        (**self).backend()
    }
    fn device_luid(&self) -> Option<u64> {
        (**self).device_luid()
    }
}

/// Opens one candidate on the session's thread.
pub type OpenLocal =
    Box<dyn FnOnce(&DecoderConfig) -> Result<Box<dyn LocalDecoder>, CoreError> + Send>;

/// A candidate of a session: its backend's name and class (for `DECODER_HUNG` when it hangs
/// while opening) and how to open it.
pub struct DecoderFactory {
    pub backend: &'static str,
    pub hw: bool,
    pub open: OpenLocal,
}

impl DecoderFactory {
    pub fn new(
        backend: &'static str,
        hw: bool,
        open: impl FnOnce(&DecoderConfig) -> Result<Box<dyn LocalDecoder>, CoreError> + Send + 'static,
    ) -> DecoderFactory {
        DecoderFactory { backend, hw, open: Box::new(open) }
    }

    /// `b`'s [`DecoderBackend::open_local`].
    pub fn of(b: Arc<dyn DecoderBackend>) -> DecoderFactory {
        let (backend, hw) = (b.entry().name, b.hw());
        DecoderFactory::new(backend, hw, move |cfg| b.open_local(cfg))
    }
}

/// A session's deadline per call: `max(floor, frames × the track's mean frame duration)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeadlineRule {
    pub floor: Duration,
    pub frames: u32,
}

impl DeadlineRule {
    /// Decision 9: `max(2 s, 120 frame durations)`.
    pub const DECODE: DeadlineRule = DeadlineRule { floor: Duration::from_secs(2), frames: 120 };

    pub fn of(&self, table: &SampleTable) -> Duration {
        let frames = table.frames();
        let (Some(first), false) = (frames.first(), frames.is_empty()) else {
            return self.floor;
        };
        let span = (table.end_ticks() - first.pts).max(0) as f64;
        let mean = span / frames.len() as f64 / f64::from(table.timescale().max(1));
        self.floor.max(Duration::from_secs_f64(mean * f64::from(self.frames)))
    }
}

/// The only decoders that open inside a [`DecoderSession`] (Decision 9; #18 adds `vaapi`).
pub fn opens_in_session(backend: &str) -> bool {
    backend == "d3d11va"
}

static HUNG: AtomicBool = AtomicBool::new(false);

/// A decoder hung in this process: a warm worker retires after its job (Decision 9).
pub fn decoder_hung() -> bool {
    HUNG.load(Ordering::SeqCst)
}

/// `GPU_UNAVAILABLE {reason: deviceRemoved}`: a hardware decoder's device was removed or reset
/// (`DXGI_ERROR_DEVICE_REMOVED`/`_RESET`); a session treats it as a hang.
pub fn device_removed(backend: &str) -> CoreError {
    CoreError::new("GPU_UNAVAILABLE", "the decoder's GPU device was removed or reset")
        .with_details(json!({ "reason": "deviceRemoved", "backend": backend }))
}

/// `e` is [`device_removed`]'s.
pub fn is_device_removed(e: &CoreError) -> bool {
    e.code == "GPU_UNAVAILABLE" && e.details.get("reason").and_then(|r| r.as_str()) == Some("deviceRemoved")
}

/// What a session's thread opens its decoders with (an owned [`DecoderConfig`]).
struct OwnedConfig {
    track: VideoTrack,
    threads: DecodeThreads,
    max_pixels: u32,
    adapter: Option<AdapterBinding>,
}

/// A hardware decoder on a thread of its own, with fallbacks (stub).
pub struct DecoderSession {
    _cfg: Arc<OwnedConfig>,
}

impl DecoderSession {
    pub(crate) fn spawn(
        _candidates: Vec<DecoderFactory>,
        cfg: &DecoderConfig,
        _rule: DeadlineRule,
    ) -> Result<DecoderSession, CoreError> {
        let _ = OwnedConfig {
            track: cfg.track.clone(),
            threads: cfg.threads,
            max_pixels: cfg.max_pixels,
            adapter: cfg.adapter,
        };
        Err(CoreError::new("DECODE_FAILED", "not built"))
    }

    /// [`Self::spawn`] for tests.
    #[cfg(feature = "testing")]
    pub fn spawn_for_test(
        candidates: Vec<DecoderFactory>,
        cfg: &DecoderConfig,
        rule: DeadlineRule,
    ) -> Result<DecoderSession, CoreError> {
        Self::spawn(candidates, cfg, rule)
    }
}

impl VideoDecoder for DecoderSession {
    fn send(&mut self, _data: &[u8], _pts: i64) -> Result<(), CoreError> {
        Err(CoreError::new("DECODE_FAILED", "not built"))
    }
    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        Ok(None)
    }
    fn finish(&mut self) -> Result<(), CoreError> {
        Ok(())
    }
    fn flush(&mut self) -> Result<(), CoreError> {
        Ok(())
    }
    fn backend(&self) -> BackendId {
        BackendId("d3d11va")
    }
}
