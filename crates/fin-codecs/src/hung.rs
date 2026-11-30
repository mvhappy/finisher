//! Encoder sessions and `ENCODER_HUNG` (plan 6B-1 Decision 20, spec §17, arch §27.3).
//!
//! Each encoder is opened and driven on a thread of its own (a platform backend sets up its
//! per-thread state, COM on Windows, in its `open`). The session counts an encoder as hung
//! when:
//! - opening it, or one call into it (`send`, one `receive`, `finish`), runs past the deadline
//!   (`max(2 s, 4 frame durations × 30)`, [`EncoderConfig::hang_deadline`], times the QoS
//!   scale, `scale`); the clock covers the call only, so a long flush that keeps producing
//!   packets is not a hang;
//! - it holds [`HUNG_FRAMES`] frames without producing a packet (counted on its thread);
//! - after `finish`, nothing comes out for the deadline.
//!
//! Not for a test fixture that only software encoders can make ([`EncodePurpose::TestFixture`]
//! with no hardware candidate, #1016): the watchdog is there for encoders whose driver or
//! service can stop answering, and on a software encoder a call past the deadline only means
//! the host starved it (a cold start after a rebuild, a loaded test run). Such a session waits
//! on its encoder ([`UNWATCHED`]); the test runner reports one that never ends.
//!
//! Deviation from Decision 20's wording: before `finish`, "no packet for the deadline" is not
//! timed (a slow caller, a decoder, would trip it); the frame bound and the per-call deadline
//! stand in for it, and the end of the stream catches the rest.
//!
//! A hung encoder is abandoned: its thread is detached, never joined, and drops the encoder
//! itself whenever its call returns (it never blocks on the session: events are unbounded).
//! The session opens the next allowed candidate and answers [`Fed::Restart`] /
//! [`Output::Restart`]: the caller drops every packet received and sends again from its first
//! frame. A second hang in the session, or a hang with no candidate left, is
//! `ENCODER_HUNG {backend, adapter}`. A session opted in to a cancel
//! ([`EncoderSession::with_cancel`]: exports, proxies, mattes) ends its waits with
//! `JOB_CANCELLED` once the token is set, abandoning the encoder's thread the same way.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{
    Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError, TrySendError, channel,
    sync_channel,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_container::CodecConfig;
use fin_core::CoreError;
use fin_media::backend::{BackendEntry, EncodePurpose};
use serde_json::json;

use crate::config::EncoderConfig;
use crate::frame::{EncodedPacket, RawFrame};
use crate::registry::{Allowed, EncoderBackend};
use crate::traits::VideoEncoder;

pub(crate) mod cancel;
pub(crate) mod scale;
use cancel::{cancelled, is_set, wait};
use scale::scaled_hang_deadline as scaled;

/// What only the session's thread (`serve`) can make (the field is private to this module):
/// an encoder backend's `open` takes one, so no code, in this crate or outside it, opens an
/// encoder except through `open_encoder` and the policy (`scripts/check-encoder-call-sites.mjs`).
pub struct OpenToken(());

/// Frames an encoder may hold without producing a packet (lookahead included) before it
/// counts as hung.
pub const HUNG_FRAMES: u32 = 300;

/// The deadline of a session that is not watched (no clock reaches it): see the module notes.
pub(crate) const UNWATCHED: Duration = Duration::MAX;

/// `ENCODER_HUNG`'s deadline for a session over `candidates`: [`UNWATCHED`] for a test fixture
/// that only software encoders can make (#1016), else the config's.
fn session_deadline(
    cfg: &EncoderConfig,
    candidates: &VecDeque<Arc<dyn EncoderBackend>>,
) -> Duration {
    if cfg.purpose == EncodePurpose::TestFixture && candidates.iter().all(|c| !c.hw()) {
        UNWATCHED
    } else {
        cfg.hang_deadline()
    }
}

/// Hangs one session tolerates before failing.
const MAX_HANGS: u32 = 2;

/// Why a session moved to another encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    /// The encoder did not open.
    OpenFailed,
    /// `ENCODER_HUNG`'s deadline passed (opening it, or encoding).
    Hung,
}

/// One move from an encoder to the next (recorded as a warning in the job's result).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FallbackNote {
    pub from: &'static str,
    pub to: &'static str,
    pub reason: FallbackReason,
}

/// What `send` or `finish` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fed {
    Accepted,
    /// The encoder hung and another took its place: start again from the first frame.
    Restart,
}

/// What `receive` gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    Packet(EncodedPacket),
    /// Nothing yet (before `finish`).
    Pending,
    /// Every packet has come out (after `finish`); every later `receive` says so again.
    End,
    /// The encoder hung and another took its place: drop every packet received and start
    /// again from the first frame.
    Restart,
}

enum Cmd {
    Frame(Box<RawFrame>, i64, bool),
    Finish,
    Config(SyncSender<CodecConfig>),
}

enum Evt {
    /// Open, and whether on hardware when the encoder can tell.
    Opened(Option<bool>),
    Packet(EncodedPacket),
    Failed(CoreError),
    End,
}

/// Shared between the session and the encoder's thread.
#[derive(Default)]
struct Shared {
    /// When the encoder entered the call it is in, if it is in one.
    busy: Mutex<Option<Instant>>,
    /// Packets the encoder produced.
    produced: AtomicU32,
}

impl Shared {
    fn set(&self, v: Option<Instant>) {
        *self.busy.lock().unwrap_or_else(|p| p.into_inner()) = v;
    }

    /// Runs one encoder call under the busy clock.
    fn call<T>(&self, f: impl FnOnce() -> T) -> T {
        self.set(Some(Instant::now()));
        let r = f();
        self.set(None);
        r
    }

    fn busy_for(&self) -> Duration {
        let at = *self.busy.lock().unwrap_or_else(|p| p.into_inner());
        at.map_or(Duration::ZERO, |t| t.elapsed())
    }
}

/// The encoder's thread and its channels.
struct Runner {
    tx: SyncSender<Cmd>,
    rx: Receiver<Evt>,
    shared: Arc<Shared>,
}

/// The thread's loop: opens the encoder, then serves commands until the session drops its
/// sender. Every exit drops the encoder here, on this thread.
fn serve(
    backend: Arc<dyn EncoderBackend>,
    cfg: EncoderConfig,
    cmds: Receiver<Cmd>,
    events: Sender<Evt>,
    shared: Arc<Shared>,
) {
    let mut enc: Box<dyn VideoEncoder> = match shared.call(|| backend.open(&cfg, OpenToken(()))) {
        Ok(e) => e,
        Err(e) => {
            let _ = events.send(Evt::Failed(e));
            return;
        }
    };
    if events.send(Evt::Opened(enc.hardware())).is_err() {
        return;
    }
    for cmd in cmds {
        let (r, end) = match cmd {
            Cmd::Frame(f, pts, key) => (shared.call(|| enc.send(&f, pts, key)), false),
            Cmd::Finish => (shared.call(|| enc.finish()), true),
            Cmd::Config(reply) => {
                let _ = reply.send(shared.call(|| enc.config()));
                continue;
            }
        };
        if let Err(e) = r {
            let _ = events.send(Evt::Failed(e));
            return;
        }
        loop {
            match shared.call(|| enc.receive()) {
                Ok(Some(p)) => {
                    shared.produced.fetch_add(1, Ordering::SeqCst);
                    if events.send(Evt::Packet(p)).is_err() {
                        return;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = events.send(Evt::Failed(e));
                    return;
                }
            }
        }
        // The thread stays for `config` until the session drops its sender.
        if end && events.send(Evt::End).is_err() {
            return;
        }
    }
}

/// How starting a candidate went.
enum Start {
    /// Open, with what the encoder said of its hardware.
    Ready(Runner, Option<bool>),
    Failed(CoreError),
    /// Opening it passed the deadline; its thread is abandoned.
    Hung,
    /// The session's cancel came while it opened; its thread is abandoned.
    Cancelled,
}

impl Runner {
    fn start(
        backend: Arc<dyn EncoderBackend>,
        cfg: &EncoderConfig,
        deadline: Duration,
        cancel: Option<&AtomicBool>,
    ) -> Start {
        let (tx, cmds) = sync_channel::<Cmd>(2);
        let (events, rx) = channel::<Evt>();
        let shared = Arc::new(Shared::default());
        let (s, c) = (shared.clone(), cfg.clone());
        let spawned = std::thread::Builder::new()
            .name("fin-encoder".into())
            .spawn(move || serve(backend, c, cmds, events, s));
        if spawned.is_err() {
            return Start::Failed(CoreError::new(
                "ENCODE_FAILED",
                "could not start an encoder thread",
            ));
        }
        match wait(&rx, deadline, cancel) {
            Ok(Evt::Opened(hw)) => Start::Ready(Runner { tx, rx, shared }, hw),
            Ok(Evt::Failed(e)) => Start::Failed(e),
            Ok(_) | Err(Some(RecvTimeoutError::Disconnected)) => {
                Start::Failed(CoreError::new("ENCODE_FAILED", "the encoder did not open"))
            }
            Err(Some(RecvTimeoutError::Timeout)) => Start::Hung,
            Err(None) => Start::Cancelled,
        }
    }
}

/// An open encoder, its policy entry, and the allowed candidates left for fallback.
pub struct EncoderSession {
    cfg: EncoderConfig,
    deadline: Duration,
    entry: &'static BackendEntry,
    hw: bool,
    /// What the open encoder itself said of its hardware (`None`: nothing).
    reported: Option<bool>,
    runner: Runner,
    rest: VecDeque<Arc<dyn EncoderBackend>>,
    notes: Vec<FallbackNote>,
    hangs: u32,
    /// Frames accepted by the current encoder.
    frames: u32,
    /// Packets handed to the caller from the current encoder.
    packets: u32,
    finished: bool,
    ended: bool,
    /// The last packet, or `finish`.
    progress: Instant,
    /// `with_cancel`'s token: set, every wait ends with `JOB_CANCELLED`.
    cancel: Option<Arc<AtomicBool>>,
}

impl EncoderSession {
    /// Opens the first of `candidates` that opens: only `open_encoder` has an [`Allowed`],
    /// the candidates the policy let through.
    pub(crate) fn start(
        cfg: EncoderConfig,
        candidates: Allowed,
    ) -> Result<EncoderSession, CoreError> {
        let mut candidates = candidates.into_inner();
        let deadline = session_deadline(&cfg, &candidates);
        let mut notes = Vec::new();
        let mut hangs = 0;
        let (entry, (hw, reported), runner) = open_next(
            &cfg,
            deadline,
            &mut candidates,
            &mut notes,
            &mut hangs,
            (None, None),
        )?;
        Ok(EncoderSession {
            deadline,
            cfg,
            entry,
            hw,
            reported,
            runner,
            rest: candidates,
            notes,
            hangs,
            frames: 0,
            packets: 0,
            finished: false,
            ended: false,
            progress: Instant::now(),
            cancel: None,
        })
    }

    /// Opts in to a cancel (exports, 6E plan Task 11; proxies and mattes, #113): once `token`
    /// is set, a wait on the encoder (a full command queue, the end of the stream, `config`'s
    /// answer, opening a fallback) ends with `JOB_CANCELLED` within a few milliseconds. The
    /// encoder's thread is abandoned as a hung one is: detached, never joined, it drops the
    /// encoder when its call returns. A session without a token waits as before.
    pub fn with_cancel(mut self, token: Arc<AtomicBool>) -> Self {
        self.cancel = Some(token);
        self
    }

    /// Shortens `ENCODER_HUNG`'s deadline for the encoders opened from now on, and for the
    /// current one's calls (tests).
    #[cfg(feature = "testing")]
    pub fn with_hang_deadline(mut self, d: Duration) -> Self {
        self.deadline = d;
        self
    }

    /// The backend now encoding.
    pub fn entry(&self) -> &'static BackendEntry {
        self.entry
    }

    /// The encoder now in use runs on hardware: what the open encoder reported
    /// ([`VideoEncoder::hardware`]: VideoToolbox's `UsingHardwareAcceleratedVideoEncoder`), else
    /// its backend's [`EncoderBackend::hw`]. What a job records (`JobMedia.encoder.hw`).
    pub fn hw(&self) -> bool {
        self.hw
    }

    /// What the encoder now in use itself reported ([`VideoEncoder::hardware`]); `None` when it
    /// said nothing. Qualifying a hardware encoder needs `Some(true)` (6E Task 30).
    pub fn hw_reported(&self) -> Option<bool> {
        self.reported
    }

    /// Every move from one encoder to another, in order (empty when none was needed).
    pub fn fell_back(&self) -> &[FallbackNote] {
        &self.notes
    }

    /// Ends the session and waits (at most its deadline) until its thread has dropped the
    /// encoder, so a session limit counts it free again (the capability probe's next clip).
    /// Dropping the session ends it without waiting.
    pub fn close(self) {
        let Runner { tx, rx, .. } = self.runner;
        drop(tx);
        // `serve` drops the encoder before its event sender, so the channel disconnects after.
        let Some(until) = Instant::now().checked_add(scaled(self.deadline)) else {
            // Unwatched: until the thread has dropped it.
            while rx.recv().is_ok() {}
            return;
        };
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            if rx.recv_timeout(left).is_err() {
                return;
            }
        }
    }

    /// The configuration record for the container (`av1C`, `avcC`), from the encoder now in
    /// use. Ask after `End` (encoders that build it from their output have it then). An
    /// encoder that hangs here, its work done, is `ENCODER_HUNG` without a fallback.
    pub fn config(&mut self) -> Result<CodecConfig, CoreError> {
        let (reply, answer) = sync_channel(1);
        if self.push(Cmd::Config(reply))? == Fed::Restart {
            return Err(self.hung_error());
        }
        match wait(&answer, self.deadline, self.cancel.as_deref()) {
            Ok(c) => Ok(c),
            Err(None) => Err(cancelled()),
            Err(Some(_)) => Err(self.hung_error()),
        }
    }

    /// `JOB_CANCELLED` once the opted-in token is set.
    fn check_cancel(&self) -> Result<(), CoreError> {
        if is_set(self.cancel.as_deref()) {
            return Err(cancelled());
        }
        Ok(())
    }

    /// Hands a frame to the encoder. Drain `receive` between sends (one packet comes out per
    /// frame).
    pub fn send(&mut self, frame: RawFrame, pts: i64, force_key: bool) -> Result<Fed, CoreError> {
        let produced = self.runner.shared.produced.load(Ordering::SeqCst);
        if self.frames.saturating_sub(produced) >= HUNG_FRAMES {
            return self.hang().map(|()| Fed::Restart);
        }
        let fed = self.push(Cmd::Frame(Box::new(frame), pts, force_key))?;
        if fed == Fed::Accepted {
            self.frames += 1;
        }
        Ok(fed)
    }

    /// Ends the stream: `receive` then waits for the remaining packets and gives `End`.
    pub fn finish(&mut self) -> Result<Fed, CoreError> {
        let fed = self.push(Cmd::Finish)?;
        if fed == Fed::Accepted {
            self.finished = true;
            self.progress = Instant::now();
        }
        Ok(fed)
    }

    /// The next packet: `Pending` while the encoder works (before `finish`); after `finish`
    /// it waits for one, or `End`.
    pub fn receive(&mut self) -> Result<Output, CoreError> {
        if self.ended {
            return Ok(Output::End);
        }
        loop {
            let got = if self.finished {
                match self.runner.rx.recv_timeout(Duration::from_millis(5)) {
                    Ok(e) => Some(e),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return Err(self.failure()),
                }
            } else {
                match self.runner.rx.try_recv() {
                    Ok(e) => Some(e),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return Err(self.failure()),
                }
            };
            match got {
                Some(Evt::Packet(p)) => {
                    self.packets += 1;
                    self.progress = Instant::now();
                    return Ok(Output::Packet(p));
                }
                Some(Evt::Failed(e)) => return Err(e),
                Some(Evt::End) if self.packets < self.frames => {
                    return Err(CoreError::new(
                        "ENCODE_FAILED",
                        "the encoder ended with frames still missing",
                    )
                    .with_details(json!({
                        "backend": self.entry.name, "frames": self.frames, "packets": self.packets,
                    })));
                }
                Some(Evt::End) => {
                    self.ended = true;
                    return Ok(Output::End);
                }
                Some(Evt::Opened(_)) => {}
                None => {
                    self.check_cancel()?;
                    let deadline = scaled(self.deadline);
                    let stalled = self.finished && self.progress.elapsed() > deadline;
                    if stalled || self.runner.shared.busy_for() > deadline {
                        return self.hang().map(|()| Output::Restart);
                    }
                    if !self.finished {
                        return Ok(Output::Pending);
                    }
                }
            }
        }
    }

    /// Queues a command; an encoder stuck in a call past the deadline is a hang (`Restart`).
    fn push(&mut self, cmd: Cmd) -> Result<Fed, CoreError> {
        let mut cmd = cmd;
        loop {
            match self.runner.tx.try_send(cmd) {
                Ok(()) => return Ok(Fed::Accepted),
                Err(TrySendError::Full(c)) => {
                    self.check_cancel()?;
                    if self.runner.shared.busy_for() > scaled(self.deadline) {
                        return self.hang().map(|()| Fed::Restart);
                    }
                    cmd = c;
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(TrySendError::Disconnected(_)) => return Err(self.failure()),
            }
        }
    }

    /// The thread is gone: the error it sent, else a generic failure.
    fn failure(&mut self) -> CoreError {
        while let Ok(e) = self.runner.rx.try_recv() {
            if let Evt::Failed(e) = e {
                return e;
            }
        }
        CoreError::new("ENCODE_FAILED", "the encoder stopped unexpectedly")
            .with_details(json!({ "backend": self.entry.name }))
    }

    fn hung_error(&self) -> CoreError {
        hung(self.entry.name, self.hw, &self.cfg)
    }

    /// Abandons the current encoder and opens the next candidate (`Ok`), or fails with
    /// `ENCODER_HUNG` on the second hang or when none is left.
    fn hang(&mut self) -> Result<(), CoreError> {
        self.hangs += 1;
        let err = self.hung_error();
        if self.hangs >= MAX_HANGS || self.rest.is_empty() {
            return Err(err);
        }
        let from = self.entry.name;
        let (entry, (hw, reported), runner) = open_next(
            &self.cfg,
            self.deadline,
            &mut self.rest,
            &mut self.notes,
            &mut self.hangs,
            (Some(from), self.cancel.as_deref()),
        )
        .map_err(|e| match e.code.as_str() {
            "ENCODER_HUNG" | "JOB_CANCELLED" => e,
            _ => err,
        })?;
        // Replacing the runner drops the hung one's channels; its thread is never joined.
        self.runner = runner;
        self.entry = entry;
        (self.hw, self.reported) = (hw, reported);
        self.frames = 0;
        self.packets = 0;
        self.finished = false;
        self.ended = false;
        self.progress = Instant::now();
        Ok(())
    }
}

/// `ENCODER_HUNG` for `backend`; `adapter` names the GPU only for a hardware encoder.
fn hung(backend: &str, hw: bool, cfg: &EncoderConfig) -> CoreError {
    let adapter = cfg.adapter.filter(|_| hw).map(|a| json!(a.id));
    CoreError::new(
        "ENCODER_HUNG",
        format!("the {backend} encoder stopped producing output"),
    )
    .with_details(json!({ "backend": backend, "adapter": adapter }))
    .with_fix("the job can be retried; a GPU driver update may help")
}

/// What [`open_next`] opened: its entry, its hardware (as reported, else the backend's
/// preference) and its own report, and its runner.
type OpenedNext = (&'static BackendEntry, (bool, Option<bool>), Runner);

/// Opens the first of `candidates` that opens in time, noting each move (`after` is the
/// encoder replaced after a hang). An open that passes the deadline counts as a hang; one
/// the session's `cancel` interrupts is `JOB_CANCELLED`.
fn open_next(
    cfg: &EncoderConfig,
    deadline: Duration,
    candidates: &mut VecDeque<Arc<dyn EncoderBackend>>,
    notes: &mut Vec<FallbackNote>,
    hangs: &mut u32,
    (after, cancel): (Option<&'static str>, Option<&AtomicBool>),
) -> Result<OpenedNext, CoreError> {
    let mut passed: Vec<(&'static str, FallbackReason)> = after
        .map(|a| (a, FallbackReason::Hung))
        .into_iter()
        .collect();
    let mut last = None;
    while let Some(c) = candidates.pop_front() {
        let name = c.entry().name;
        match Runner::start(c.clone(), cfg, deadline, cancel) {
            Start::Ready(runner, hw) => {
                for (from, reason) in passed {
                    notes.push(FallbackNote {
                        from,
                        to: name,
                        reason,
                    });
                }
                return Ok((c.entry(), (hw.unwrap_or(c.hw()), hw), runner));
            }
            Start::Failed(e) => {
                passed.push((name, FallbackReason::OpenFailed));
                last = Some(e);
            }
            Start::Cancelled => return Err(cancelled()),
            Start::Hung => {
                *hangs += 1;
                let e = hung(name, c.hw(), cfg);
                if *hangs >= MAX_HANGS {
                    return Err(e);
                }
                passed.push((name, FallbackReason::Hung));
                last = Some(e);
            }
        }
    }
    Err(last.unwrap_or_else(|| {
        crate::registry::unavailable(&crate::registry::codec_name(cfg.codec), "encode")
    }))
}
