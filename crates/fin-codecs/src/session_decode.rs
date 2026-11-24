//! Hardware decoder sessions and `DECODER_HUNG` (6B-2 plan Decisions 3a and 9).
//!
//! A [`DecoderSession`] is the `Send` [`VideoDecoder`] of a stateless hardware decoder
//! (`d3d11va`; `vaapi` with #18), which is not `Send` (Decision 3a): its decoder is built from a
//! `Send` factory on the session's own thread and never leaves it. Each call (`send`,
//! `receive`, `finish`, `flush`, and opening) runs there under the deadline
//! `max(2 s, 120 frame durations)` ([`DeadlineRule::DECODE`]); a call past it, a removed
//! device (`GPU_UNAVAILABLE {reason: deviceRemoved}`) or a GPU that never finished the
//! backend's own shorter wait (`GPU_UNAVAILABLE {reason: stalled}`, [`is_gpu_hang`]) is a
//! **hang**:
//!
//! - the thread is abandoned (detached, never joined; it drops its decoder whenever its call
//!   returns), the next candidate opens on a fresh thread, the packets since the last sync
//!   sample are replayed into it (at most 600 packets or 64 MiB) and the frames already handed
//!   out are dropped, so the caller sees every frame once;
//! - past the replay buffer's caps the session answers a typed `Restart`
//!   ([`VideoDecoder::take_restart`]: the caller sends again from that sync sample);
//! - a second hang, or one with no candidate left, is `DECODER_HUNG {backend, adapter}`.
//!
//! Every hang is written to the caps' [`DecoderHangs`]: a worker retires after the job
//! (Decision 9), and later sessions of that worker skip the decoder that hung
//! ([`crate::ProbeResult::decoder_candidates`]). A cancel ([`VideoDecoder::set_cancel`]) ends
//! a wait within milliseconds (`JOB_CANCELLED`). Dropping a session never waits on its thread.
//! Only `d3d11va` opens inside a session ([`opens_in_session`]); every other decoder opens as
//! in 6B-1.

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fin_container::VideoTrack;
use fin_core::CoreError;
use fin_media::SampleTable;
use serde_json::json;

use crate::av1::DecodeThreads;
use crate::config::{AdapterBinding, DecoderConfig};
use crate::frame::DecodedFrame;
use crate::hung::cancel::cancelled;
use crate::registry::DecoderBackend;
use crate::traits::{BackendId, VideoDecoder};

mod replay;
mod runner;

use replay::Replay;
use runner::{Cmd, Lost, Reply, Runner, Start};

/// Hangs one session tolerates before failing.
const MAX_HANGS: u32 = 2;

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
        DecoderFactory {
            backend,
            hw,
            open: Box::new(open),
        }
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
    pub const DECODE: DeadlineRule = DeadlineRule {
        floor: Duration::from_secs(2),
        frames: 120,
    };

    pub fn of(&self, table: &SampleTable) -> Duration {
        let frames = table.frames();
        let (Some(first), false) = (frames.first(), frames.is_empty()) else {
            return self.floor;
        };
        let span = (table.end_ticks() - first.pts).max(0) as f64;
        let mean = span / frames.len() as f64 / f64::from(table.timescale().max(1));
        self.floor
            .max(Duration::from_secs_f64(mean * f64::from(self.frames)))
    }
}

/// The only decoders that open inside a [`DecoderSession`] (Decision 9; #18 adds `vaapi`).
pub fn opens_in_session(backend: &str) -> bool {
    backend == "d3d11va"
}

/// The decoders that hung in the sessions of one set of caps (a worker's: every
/// [`crate::ProbeResult`] derived from one shares it). Not process-global, so each worker, and
/// each test, has its own.
#[derive(Debug, Clone, Default)]
pub struct DecoderHangs(Arc<Mutex<Vec<&'static str>>>);

impl DecoderHangs {
    fn record(&self, backend: &'static str) {
        let mut v = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if !v.contains(&backend) {
            v.push(backend);
        }
    }

    /// A decoder hung: the worker retires after its job (Decision 9).
    pub fn any(&self) -> bool {
        !self.0.lock().unwrap_or_else(|p| p.into_inner()).is_empty()
    }

    /// `backend` hung here.
    pub fn hung(&self, backend: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains(&backend)
    }
}

/// `GPU_UNAVAILABLE {reason: deviceRemoved}`: a hardware decoder's device was removed or reset
/// (`DXGI_ERROR_DEVICE_REMOVED`/`_RESET`); a session treats it as a hang.
pub fn device_removed(backend: &str) -> CoreError {
    CoreError::new(
        "GPU_UNAVAILABLE",
        "the decoder's GPU device was removed or reset",
    )
    .with_details(json!({ "reason": "deviceRemoved", "backend": backend }))
}

/// `e` is [`device_removed`]'s.
pub fn is_device_removed(e: &CoreError) -> bool {
    gpu_reason(e) == Some("deviceRemoved")
}

/// `GPU_UNAVAILABLE {reason: stalled, stalledMs}`: a hardware decoder's GPU did not finish its
/// work (a picture's start, a download) within the backend's own deadline, which is shorter
/// than the session's ([`crate::d3d11va::download_deadline`]); a session treats it as a hang,
/// as it does a removed device, while its thread is still its own.
pub fn stalled(backend: &str, waited: Duration) -> CoreError {
    CoreError::new("GPU_UNAVAILABLE", "the GPU did not finish decoding in time").with_details(
        json!({ "reason": "stalled", "backend": backend, "stalledMs": waited.as_millis() as u64 }),
    )
}

/// `e` says the decoder's GPU is gone or wedged ([`device_removed`], [`stalled`]): what a
/// session handles as a hang.
pub fn is_gpu_hang(e: &CoreError) -> bool {
    matches!(gpu_reason(e), Some("deviceRemoved" | "stalled"))
}

fn gpu_reason(e: &CoreError) -> Option<&str> {
    match e.code == "GPU_UNAVAILABLE" {
        true => e.details.get("reason").and_then(|r| r.as_str()),
        false => None,
    }
}

/// What a session's thread opens its decoders with (an owned [`DecoderConfig`]).
pub(crate) struct OwnedConfig {
    track: Arc<VideoTrack>,
    threads: DecodeThreads,
    max_pixels: u32,
    adapter: Option<AdapterBinding>,
}

impl OwnedConfig {
    fn view(&self) -> DecoderConfig<'_> {
        DecoderConfig {
            track: &self.track,
            shared: Some(&self.track),
            threads: self.threads,
            max_pixels: self.max_pixels,
            adapter: self.adapter,
        }
    }
}

/// The call a hang interrupted, which the next decoder finishes after the replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Send,
    Receive,
    Finish,
    Flush,
}

/// A hardware decoder on a thread of its own, with fallbacks (Decision 9). `Send`: it talks to
/// its thread over channels; the decoder never leaves that thread.
pub struct DecoderSession {
    cfg: Arc<OwnedConfig>,
    deadline: Duration,
    runner: Runner,
    rest: VecDeque<DecoderFactory>,
    hangs: u32,
    /// The caps' record of hung decoders.
    record: DecoderHangs,
    replay: Replay,
    /// Frames a replay produced, not yet handed out.
    pending: VecDeque<DecodedFrame>,
    restart: Option<i64>,
    cancel: Option<Arc<AtomicBool>>,
    /// The session failed for good (`DECODER_HUNG`, `JOB_CANCELLED`): every call says so.
    dead: Option<CoreError>,
}

impl DecoderSession {
    /// Builds the decoder on the session's own thread; it never leaves it. `candidates[0]` is
    /// the hardware decoder; the rest are fallbacks in registry order, each opened on a fresh
    /// thread when the one before it fails to open or hangs.
    pub(crate) fn spawn(
        candidates: Vec<DecoderFactory>,
        cfg: &DecoderConfig,
        rule: DeadlineRule,
        record: &DecoderHangs,
    ) -> Result<DecoderSession, CoreError> {
        debug_assert!(
            cfg.shared.is_none_or(|s| std::ptr::eq(&**s, cfg.track)),
            "DecoderConfig::shared is not the Arc of its track"
        );
        let owned = Arc::new(OwnedConfig {
            // The caller's shared track, else a copy of its own (#602).
            track: cfg
                .shared
                .map_or_else(|| Arc::new(cfg.track.clone()), Arc::clone),
            threads: cfg.threads,
            max_pixels: cfg.max_pixels,
            adapter: cfg.adapter,
        });
        let deadline = rule.of(&cfg.track.table);
        let mut rest: VecDeque<_> = candidates.into();
        let mut hangs = 0;
        let runner = open_next(&owned, deadline, &mut rest, (&mut hangs, record), None)?;
        Ok(DecoderSession {
            cfg: owned,
            deadline,
            runner,
            rest,
            hangs,
            record: record.clone(),
            replay: Replay::default(),
            pending: VecDeque::new(),
            restart: None,
            cancel: None,
            dead: None,
        })
    }

    /// [`Self::spawn`] for tests (feature `testing`).
    #[cfg(feature = "testing")]
    pub fn spawn_for_test(
        candidates: Vec<DecoderFactory>,
        cfg: &DecoderConfig,
        rule: DeadlineRule,
        record: &DecoderHangs,
    ) -> Result<DecoderSession, CoreError> {
        Self::spawn(candidates, cfg, rule, record)
    }

    fn alive(&self) -> Result<(), CoreError> {
        self.dead.clone().map_or(Ok(()), Err)
    }

    fn fail(&mut self, e: CoreError) -> CoreError {
        self.dead = Some(e.clone());
        e
    }

    /// One call into the current decoder. A hang, a removed device or a stall moves to the next
    /// candidate and resumes ([`Self::hang`]), answering `Ok(None)`: the caller's call is done
    /// (or, after a `Restart`, to be made again).
    fn call(&mut self, cmd: Cmd, phase: Phase) -> Result<Option<Reply>, CoreError> {
        self.alive()?;
        match self.runner.call(cmd, self.deadline, self.cancel.as_deref()) {
            Ok(Reply::Failed(e)) if is_gpu_hang(&e) => self.hang(phase).map(|()| None),
            Ok(Reply::Failed(e)) => Err(e),
            Ok(r) => Ok(Some(r)),
            Err(Lost::Hung) => self.hang(phase).map(|()| None),
            Err(Lost::Cancelled) => Err(self.fail(cancelled())),
            Err(Lost::Gone) => Err(CoreError::new("DECODE_FAILED", "the decoder stopped")
                .with_details(json!({ "backend": self.runner.backend.0 }))),
        }
    }

    /// Abandons the current decoder (its thread is never joined) and opens the next candidate,
    /// then replays the packets since the last sync sample into it, dropping the frames already
    /// handed out, and finishes what `phase` was. Past the replay buffer's caps it answers
    /// `Restart` instead. A second hang, or none left, is `DECODER_HUNG`.
    fn hang(&mut self, phase: Phase) -> Result<(), CoreError> {
        self.hangs += 1;
        self.record.record(self.runner.backend.0);
        let err = hung(
            self.runner.backend.0,
            self.runner.hw,
            self.runner.luid,
            &self.cfg,
        );
        if self.hangs >= MAX_HANGS || self.rest.is_empty() {
            return Err(self.fail(err));
        }
        let cancel = self.cancel.clone();
        let record = self.record.clone();
        let next = open_next(
            &self.cfg,
            self.deadline,
            &mut self.rest,
            (&mut self.hangs, &record),
            cancel.as_deref(),
        )
        .map_err(|e| match e.code.as_str() {
            "DECODER_HUNG" | "JOB_CANCELLED" => e,
            _ => err,
        });
        self.runner = match next {
            Ok(r) => r,
            Err(e) => return Err(self.fail(e)),
        };
        if phase == Phase::Flush {
            return self.call(Cmd::Flush, Phase::Flush).map(drop);
        }
        let packets = match self.replay.packets() {
            Ok(p) => p,
            Err(from) => {
                self.replay.reset();
                self.pending.clear();
                self.restart = Some(from);
                return Ok(());
            }
        };
        for (data, pts) in packets {
            if self.call(Cmd::Send(data, pts), Phase::Send)?.is_none() {
                // A hang in the replay was the session's second: `call` already failed it.
                return self.alive();
            }
            self.drain_replayed()?;
        }
        if phase == Phase::Finish {
            self.call(Cmd::Finish, Phase::Finish)?;
        }
        Ok(())
    }

    /// The frames the new decoder has after a replayed packet, less those handed out before.
    fn drain_replayed(&mut self) -> Result<(), CoreError> {
        while let Some(Reply::Frame(Some(f))) = self.call(Cmd::Receive, Phase::Receive)? {
            if !self.replay.handed(f.pts) {
                self.pending.push_back(f);
            }
        }
        self.alive()
    }

    fn send_inner(&mut self, data: &[u8], pts: i64, sync: Option<bool>) -> Result<(), CoreError> {
        self.alive()?;
        let data: Arc<[u8]> = data.into();
        self.replay.push(data.clone(), pts, sync);
        self.call(Cmd::Send(data, pts), Phase::Send).map(drop)
    }
}

impl VideoDecoder for DecoderSession {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        self.send_inner(data, pts, None)
    }

    fn send_sync(&mut self, data: &[u8], pts: i64, sync: bool) -> Result<(), CoreError> {
        self.send_inner(data, pts, Some(sync))
    }

    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        loop {
            if let Some(f) = self.pending.pop_front() {
                self.replay.hand(f.pts);
                return Ok(Some(f));
            }
            match self.call(Cmd::Receive, Phase::Receive)? {
                Some(Reply::Frame(Some(f))) if self.replay.handed(f.pts) => {}
                Some(Reply::Frame(Some(f))) => {
                    self.replay.hand(f.pts);
                    return Ok(Some(f));
                }
                Some(_) => return Ok(None),
                // Moved to another decoder: what it has now (or, after a `Restart`, nothing).
                None if self.restart.is_some() => return Ok(None),
                None => {}
            }
        }
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        self.call(Cmd::Finish, Phase::Finish).map(drop)
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        self.replay.reset();
        self.pending.clear();
        self.restart = None;
        self.call(Cmd::Flush, Phase::Flush).map(drop)
    }

    fn backend(&self) -> BackendId {
        self.runner.backend
    }

    fn device_luid(&self) -> Option<u64> {
        self.runner.luid
    }

    fn take_restart(&mut self) -> Option<i64> {
        self.restart.take()
    }

    fn set_cancel(&mut self, token: Arc<AtomicBool>) {
        self.cancel = Some(token);
    }
}

/// The PCI ids of the adapter with `luid` (Windows: DXGI's enumeration; elsewhere unknown).
fn adapter_of(luid: u64) -> Option<fin_media::jobs::AdapterId> {
    #[cfg(windows)]
    return crate::mf::adapter(Some(luid)).map(|b| b.id);
    #[cfg(not(windows))]
    {
        let _ = luid;
        None
    }
}

/// `DECODER_HUNG` for `backend`; `adapter` names the GPU only for a hardware decoder: the one
/// its device is on (`luid`, the decoder's [`LocalDecoder::device_luid`]) when known, which
/// may not be the config's (another GPU with the DXVA profile, 6B-2 Decision 10), else the
/// config's.
fn hung(backend: &str, hw: bool, luid: Option<u64>, cfg: &OwnedConfig) -> CoreError {
    let on_device = luid.and_then(|l| match cfg.adapter {
        Some(a) if a.luid == Some(l) => Some(a.id),
        _ => adapter_of(l),
    });
    let adapter = on_device
        .or(cfg.adapter.map(|a| a.id))
        .filter(|_| hw)
        .map(|id| json!(id));
    CoreError::new(
        "DECODER_HUNG",
        format!("the {backend} decoder stopped answering"),
    )
    .with_details(json!({ "backend": backend, "adapter": adapter }))
    .with_fix("the job can be retried; a GPU driver update may help")
}

/// Opens the first of `candidates` that opens in time; an open past the deadline counts as a
/// hang (the second fails with `DECODER_HUNG`), a cancel is `JOB_CANCELLED`.
fn open_next(
    cfg: &Arc<OwnedConfig>,
    deadline: Duration,
    candidates: &mut VecDeque<DecoderFactory>,
    (hangs, record): (&mut u32, &DecoderHangs),
    cancel: Option<&AtomicBool>,
) -> Result<Runner, CoreError> {
    let mut last = None;
    while let Some(f) = candidates.pop_front() {
        let (name, hw) = (f.backend, f.hw);
        match Runner::start(f, cfg, deadline, cancel) {
            Start::Ready(r) => return Ok(r),
            Start::Failed(e) => last = Some(e),
            Start::Lost(Lost::Cancelled) => return Err(cancelled()),
            Start::Lost(_) => {
                record.record(name);
                *hangs += 1;
                let e = hung(name, hw, None, cfg);
                if *hangs >= MAX_HANGS {
                    return Err(e);
                }
                last = Some(e);
            }
        }
    }
    Err(last.unwrap_or_else(|| CoreError::new("CODEC_UNAVAILABLE", "no decoder candidate")))
}
