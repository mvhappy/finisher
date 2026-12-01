//! An export's video on two threads (6E plan Task 11, Decision 13; spec §9.1 item 2, §14
//! "memory flat").
//!
//! - **The render thread** (the caller's: it owns the GPU and the sources, `Warm`) renders
//!   frame `n` ([`FrameSource::render`]: `RenderFrames`, Task 10) and hands it to the encode
//!   thread through a channel of [`QUEUE`] frames. It checks cancel between frames, and while
//!   it waits for room in the channel, so a cancel ends the job within 2 s (`JOB_CANCELLED`)
//!   whatever the encoder's pace; it sends progress (`done / total` frames in the file, at most
//!   every [`PROGRESS_EVERY`], never going back, and once at `done = total`), and keeps the
//!   first and the last frame sent for verification (Task 12).
//! - **The encode thread** drives the encoder session and the muxer
//!   ([`render_encode::encode`]). When the session moves to another encoder after a hang, it
//!   bumps the pass and asks the render thread to start over from frame 0 (frames are not
//!   kept); frames of the old pass still queued are dropped.
//! - **Either side's failure ends both**: a render failure or cancel sets the session's cancel
//!   token (`EncoderSession::with_cancel`: even a wait on an encoder stuck in a call ends at
//!   once, its thread left behind as a hung one is) and drops the channel, and the encode
//!   thread stops; an encode failure drops the channel's other end, and the render thread
//!   stops at its next send. Both threads are joined before [`run`] returns, with the side
//!   that failed first giving the error, and on any error `out/<name>.mp4` is removed.
//!
//! **Timings** (Task 16): with [`VideoCtl::stats`] given, the encode thread records its `encode`
//! rows in a book of its own, added to the caller's once both threads are joined (whatever the
//! outcome: a failed job's stages count too).
//!
//! Memory: at most `QUEUE` frames wait in the channel, one is being rendered and one handed to
//! the session (which queues two more of its own, `fin_codecs::hung`), whatever the length.

use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use fin_codecs::{EncoderConfig, EncoderSession, RawFrame};
use fin_compositor::Nv12Frame;
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, Progress, ProgressUnit};
use serde_json::json;

use super::diag::RenderBook;
use super::proxy_audio::Throttle;
use super::render_encode::{self, ExportEncoded, ExportMux, Feed};
use super::render_video::RenderFrames;
use super::{Warm, job_error};

/// Frames the channel between the threads holds.
pub const QUEUE: usize = 4;

/// Progress is sent at most this often.
pub const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// How long the render thread sleeps while the channel is full, between cancel checks.
const POLL: Duration = Duration::from_millis(2);

/// The frames of a range, rendered in order (`RenderFrames` through [`Rendered`]; tests give
/// synthetic ones).
pub trait FrameSource {
    /// `N`.
    fn frames(&self) -> u64;
    /// Frame `n`, in the template's frame.
    fn render(&mut self, n: u64) -> Result<Nv12Frame, JobError>;
    /// The next frame asked for is frame 0 again (an encoder restart).
    fn restart(&mut self);
}

/// The export's frames over the worker's warm state.
pub struct Rendered<'r, 'a> {
    pub frames: &'r mut RenderFrames<'a>,
    pub warm: &'r mut Warm,
}

impl FrameSource for Rendered<'_, '_> {
    fn frames(&self) -> u64 {
        self.frames.frames
    }

    fn render(&mut self, n: u64) -> Result<Nv12Frame, JobError> {
        self.frames.render(n, self.warm)
    }

    fn restart(&mut self) {
        self.frames.restart();
    }
}

/// Cancel and progress.
pub trait VideoCtl {
    fn cancelled(&mut self) -> bool;
    /// `done` of `total` frames are in the file.
    fn progress(&mut self, done: u64, total: u64);
    /// Where the encode thread's timings go (diagnostics on), else `None`.
    fn stats(&mut self) -> Option<&mut RenderBook> {
        None
    }
}

/// A job's cancel and progress (`{phase: video, done, total}` in frames), and the book its
/// encode timings go to (diagnostics on).
pub struct JobCtl<'c, 'a>(pub &'c mut JobCtx<'a>, pub Option<&'c mut RenderBook>);

impl VideoCtl for JobCtl<'_, '_> {
    fn cancelled(&mut self) -> bool {
        self.0.cancelled().is_some()
    }

    fn progress(&mut self, done: u64, total: u64) {
        self.0.progress(
            Progress::new(done as f64, ProgressUnit::Frames)
                .of(total as f64)
                .phase("video"),
        );
    }

    fn stats(&mut self) -> Option<&mut RenderBook> {
        self.1.as_deref_mut()
    }
}

/// The encoded video and what verification needs.
#[derive(Debug)]
pub struct VideoOut {
    pub encoded: ExportEncoded,
    /// Frame 0 and frame `N − 1` as sent to the encoder (of the pass that made the file).
    pub first: Nv12Frame,
    pub last: Nv12Frame,
    /// The most frames rendered and not yet handed to the encoder at once; the tests read it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub max_in_flight: usize,
}

/// A frame on its way: the pass it belongs to, its index, the picture.
struct Queued {
    pass: u64,
    n: u64,
    frame: Nv12Frame,
}

/// What both threads count.
#[derive(Default)]
struct Shared {
    /// Frames of the current pass in the file.
    muxed: AtomicU64,
    in_flight: AtomicUsize,
    max_in_flight: AtomicUsize,
}

impl Shared {
    fn rendered(&self) {
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(now, Ordering::SeqCst);
    }

    fn handed(&self) {
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The encode thread's side of the channel.
struct ChannelFeed<'s> {
    rx: Receiver<Queued>,
    /// Restarts: the new pass.
    back: Sender<u64>,
    pass: u64,
    shared: &'s Shared,
    /// The encode timings (diagnostics on).
    book: Option<RenderBook>,
}

impl Feed for ChannelFeed<'_> {
    fn next(&mut self, i: u64) -> Option<RawFrame> {
        loop {
            let q = self.rx.recv().ok()?;
            self.shared.handed();
            if q.pass != self.pass {
                continue; // the pass before a restart
            }
            debug_assert_eq!(q.n, i, "frames arrive in order");
            let f = q.frame;
            return Some(RawFrame::nv12(f.size, f.y, f.uv));
        }
    }

    fn restart(&mut self) {
        self.pass += 1;
        self.shared.muxed.store(0, Ordering::SeqCst);
        // The render thread is gone when this fails; the next `next` sees it.
        let _ = self.back.send(self.pass);
    }

    fn muxed(&mut self, done: u64) {
        self.shared.muxed.store(done, Ordering::SeqCst);
    }

    fn encoded(&mut self, backend: &'static str, micros: u64) {
        if let Some(b) = self.book.as_mut() {
            b.record(
                fin_core::events::payloads::RenderPhase::Encode,
                backend,
                micros,
            );
        }
    }
}

/// How the render side ended.
enum Rendering {
    /// Every frame sent and the encode thread done.
    Done(Nv12Frame, Nv12Frame),
    /// The encode thread stopped first: its result is the job's.
    EncoderStopped,
}

/// The render thread's loop (module docs).
struct RenderSide<'c, 's> {
    tx: SyncSender<Queued>,
    back: Receiver<u64>,
    ctl: &'c mut dyn VideoCtl,
    shared: &'s Shared,
    throttle: Throttle,
    /// The most frames reported in the file (progress never goes back).
    shown: u64,
    total: u64,
}

/// What the render side saw while waiting.
enum Seen {
    Nothing,
    Restart(u64),
    EncoderStopped,
}

impl RenderSide<'_, '_> {
    fn check(&mut self) -> Result<(), JobError> {
        if self.ctl.cancelled() {
            return Err(JobError::cancelled());
        }
        if self.throttle.due(Instant::now()) {
            let done = self.shared.muxed.load(Ordering::SeqCst);
            self.shown = self.shown.max(done);
            self.ctl.progress(self.shown, self.total);
        }
        Ok(())
    }

    fn back(&mut self) -> Seen {
        let mut seen = Seen::Nothing;
        loop {
            match self.back.try_recv() {
                Ok(pass) => seen = Seen::Restart(pass),
                Err(mpsc::TryRecvError::Empty) => return seen,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return match seen {
                        Seen::Nothing => Seen::EncoderStopped,
                        s => s,
                    };
                }
            }
        }
    }

    /// Sends `q`, waiting for room while checking cancel and the encode thread.
    fn send(&mut self, mut q: Queued) -> Result<Seen, JobError> {
        loop {
            match self.tx.try_send(q) {
                Ok(()) => return Ok(Seen::Nothing),
                Err(TrySendError::Full(back)) => q = back,
                Err(TrySendError::Disconnected(_)) => {
                    self.shared.handed();
                    return Ok(Seen::EncoderStopped);
                }
            }
            match self.back() {
                Seen::Nothing => {}
                s => {
                    self.shared.handed();
                    return Ok(s);
                }
            }
            if let Err(e) = self.check() {
                self.shared.handed();
                return Err(e);
            }
            std::thread::sleep(POLL);
        }
    }

    fn run(&mut self, src: &mut dyn FrameSource) -> Result<Rendering, JobError> {
        let n_frames = self.total;
        let (mut pass, mut n) = (0u64, 0u64);
        let (mut first, mut last) = (None, None);
        loop {
            let seen = if n < n_frames {
                self.check()?;
                match self.back() {
                    Seen::Nothing => {
                        let frame = src.render(n)?;
                        if n == 0 {
                            first = Some(frame.clone());
                        }
                        if n + 1 == n_frames {
                            last = Some(frame.clone());
                        }
                        self.shared.rendered();
                        let seen = self.send(Queued { pass, n, frame })?;
                        if matches!(seen, Seen::Nothing) {
                            n += 1;
                        }
                        seen
                    }
                    s => s,
                }
            } else {
                // Every frame sent: wait for the encoder to finish, or to restart.
                self.check()?;
                match self.back.recv_timeout(Duration::from_millis(20)) {
                    Ok(p) => Seen::Restart(p),
                    Err(RecvTimeoutError::Timeout) => Seen::Nothing,
                    Err(RecvTimeoutError::Disconnected) => {
                        // A cancel set before the encoder finished wins over its file, however
                        // soon after it the encode thread ended.
                        if self.ctl.cancelled() {
                            return Err(JobError::cancelled());
                        }
                        return match (first.take(), last.take()) {
                            (Some(f), Some(l)) => Ok(Rendering::Done(f, l)),
                            _ => Ok(Rendering::EncoderStopped),
                        };
                    }
                }
            };
            match seen {
                Seen::Nothing => {}
                Seen::Restart(p) => {
                    pass = p;
                    n = 0;
                    first = None;
                    last = None;
                    src.restart();
                }
                Seen::EncoderStopped => return Ok(Rendering::EncoderStopped),
            }
        }
    }
}

/// Renders `src`'s frames and encodes them with `session` (opened by `render_encode::open`
/// for `cfg`) into `mux` (module docs).
pub fn run(
    src: &mut dyn FrameSource,
    session: EncoderSession,
    cfg: &EncoderConfig,
    mux: &ExportMux<'_>,
    ctl: &mut dyn VideoCtl,
) -> Result<VideoOut, JobError> {
    let total = src.frames();
    let shared = Shared::default();
    let (tx, rx) = mpsc::sync_channel::<Queued>(QUEUE);
    let (back_tx, back_rx) = mpsc::channel::<u64>();
    // Set when the render side fails or is cancelled: the session's waits end at once, even on
    // an encoder stuck in a call (whose thread is then left behind, as a hung one is).
    let cancel = Arc::new(AtomicBool::new(false));
    let session = session.with_cancel(cancel.clone());
    let book = ctl.stats().map(|b| b.sibling());
    let (rendered, encoded, book) = std::thread::scope(|s| {
        let shared = &shared;
        let encoder = s.spawn(move || {
            let mut session = session;
            let mut feed = ChannelFeed {
                rx,
                back: back_tx,
                pass: 0,
                shared,
                book,
            };
            let encoded = render_encode::encode(&mut session, cfg, mux, total, &mut feed);
            (encoded, feed.book)
        });
        let mut side = RenderSide {
            tx,
            back: back_rx,
            ctl: &mut *ctl,
            shared,
            throttle: Throttle::new(PROGRESS_EVERY),
            shown: 0,
            total,
        };
        let rendered = side.run(src);
        if rendered.is_err() {
            cancel.store(true, Ordering::SeqCst);
        }
        // Dropping the channel stops the encode thread at its next frame.
        drop(side);
        let (encoded, book) = encoder.join().unwrap_or_else(|_| {
            let panicked = fin_core::CoreError::new("INTERNAL", "the encode thread panicked");
            (Err(panicked), None)
        });
        (rendered, encoded, book)
    });
    if let (Some(book), Some(stats)) = (book, ctl.stats()) {
        stats.merge(book);
    }
    let out = outcome(rendered, encoded, &shared, total, ctl);
    // Whatever failed (a cancel after the last frame was queued, which the encode thread would
    // have finished, or a panic in it included), nothing is left in `out/`.
    if out.is_err() {
        let _ = std::fs::remove_file(&mux.path);
    }
    out
}

/// The job's answer: a render failure or cancel is the job's error (the encode thread only
/// saw the channel close or the cancel); otherwise the encode thread's.
fn outcome(
    rendered: Result<Rendering, JobError>,
    encoded: Result<ExportEncoded, fin_core::CoreError>,
    shared: &Shared,
    total: u64,
    ctl: &mut dyn VideoCtl,
) -> Result<VideoOut, JobError> {
    match (rendered?, encoded) {
        (Rendering::Done(first, last), Ok(encoded)) => {
            ctl.progress(total, total);
            Ok(VideoOut {
                encoded,
                first,
                last,
                max_in_flight: shared.max_in_flight.load(Ordering::SeqCst),
            })
        }
        (_, Err(e)) => Err(job_error(e)),
        (Rendering::EncoderStopped, Ok(_)) => Err(JobError::new(
            "INTERNAL",
            "the encoder ended before every frame was rendered",
        )
        .with_details(json!({ "frames": total }))),
    }
}
