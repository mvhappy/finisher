//! The VideoToolbox gate (#228): whether VideoToolbox can make a session in this process, asked
//! before it is offered as a decoder or an encoder. In a VM its check opens an H.264 encoder on
//! a thread of its own, bounded by a fixed deadline (`vm_gate_check_deadline`, never scaled), so
//! a wedged VM codec service answers no instead of stalling the capability probe or a job.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use fin_core::{CoreError, Rational};
use fin_media::backend::EncodePurpose;
use fin_media::{ColourTags, Size, VideoCodec};
use serde_json::json;

use super::{encode, sys};
use crate::config::{EncoderConfig, Gop, RateControl};
use crate::hung::scale::vm_gate_check_deadline;

/// Whether VideoToolbox can make a session in this process (#228): asked before it is offered
/// as a decoder ([`VideoToolboxBackend`](super::VideoToolboxBackend)'s `decodes`) or an encoder
/// ([`VideoToolboxEncoderBackend`](super::VideoToolboxEncoderBackend)'s `encodes`), so a worker
/// where none can be made has no VideoToolbox at all (an H.264 proxy is `CODEC_UNAVAILABLE`, AV1
/// goes to dav1d, and `media.capabilities` lists it nowhere) instead of a backend whose sessions
/// fail (`ENCODE_FAILED`). The OS's own queries (`VTIsHardwareDecodeSupported`) open no session:
/// a confined media worker in a macOS VM, whose `worker` profile grants neither of the VM's
/// paravirtual clients (`AppleParavirtDeviceUserClient`,
/// `AppleVideoToolboxParavirtualizationUserClient`), still gets their answers, but no session.
///
/// Only in a VM (`kern.hv_vmm_present`; not a supported host, D31) is a session opened to
/// find out: an H.264 encoder as a proxy's is ([`check_config`]: made, configured, its primer
/// encoded; hardware preferred, not required), dropped at once. The check runs on a detached
/// thread and is waited for no longer than a fixed 8 s (`vm_gate_check_deadline`: neither the
/// QoS scale nor `FIN_TEST_HANG_SCALE` stretches it); past it the thread is abandoned, as a hung
/// encoder's is, the answer is no, and one line on stderr says so (as does any failed check).
/// A session made is yes; a definite failure (`probe::open_failure::definite`: no encoder
/// here, a refused configuration), a hang, or any other failure twice is no. On a real
/// Mac it opens none: every Mac this runs on makes that session, and a check under the
/// machine's load could fail for no lasting reason (#1018), so the answer is yes and a job's
/// own open meets any failure and says so. Either answer is kept for the process, and the first
/// ask is serialised: concurrent first askers wait for its answer instead of each checking.
pub fn videotoolbox_available() -> bool {
    VT_GATE.ask(|| Some(!in_vm() || vt_gate(bounded_check)))
}

/// [`videotoolbox_available`]'s kept answer: unknown until the first ask.
pub(super) static VT_GATE: Kept = Kept::new();

const UNKNOWN: u8 = 0;
const YES: u8 = 1;
const NO: u8 = 2;

/// A gate's answer, kept for the process once definite, and its first ask serialised: shared by
/// the VideoToolbox gate and the AV1 decoder gate (`av1_decode_available`).
pub(super) struct Kept {
    answer: AtomicU8,
    /// Held by an ask while it checks.
    first: Mutex<()>,
    /// Asks that found `first` held and waited for it (unit tests' sync point).
    #[cfg(test)]
    waited: std::sync::atomic::AtomicUsize,
}

impl Kept {
    pub(super) const fn new() -> Self {
        Self {
            answer: AtomicU8::new(UNKNOWN),
            first: Mutex::new(()),
            #[cfg(test)]
            waited: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// The kept answer, or `check`'s (kept when it is `Some`; `None` answers no this time
    /// only). Concurrent askers wait for the one checking, then take its kept answer, or check
    /// again in turn where it kept none.
    pub(super) fn ask(&self, check: impl FnOnce() -> Option<bool>) -> bool {
        if let Some(yes) = self.kept() {
            return yes;
        }
        let _first = self.lock_first();
        if let Some(yes) = self.kept() {
            return yes;
        }
        let answer = check();
        if let Some(yes) = answer {
            self.answer
                .store(if yes { YES } else { NO }, Ordering::Release);
        }
        answer.unwrap_or(false)
    }

    /// Takes `first` (a panicked checker's poison is ignored: it kept no answer). Unit tests count
    /// the asks that find it held before they wait.
    fn lock_first(&self) -> std::sync::MutexGuard<'_, ()> {
        #[cfg(test)]
        match self.first.try_lock() {
            Ok(guard) => return guard,
            Err(std::sync::TryLockError::Poisoned(p)) => return p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                self.waited.fetch_add(1, Ordering::SeqCst);
            }
        }
        self.first.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The kept answer, `None` until a definite one.
    pub(super) fn kept(&self) -> Option<bool> {
        match self.answer.load(Ordering::Acquire) {
            YES => Some(true),
            NO => Some(false),
            _ => None,
        }
    }

    /// Forgets the kept answer, so the next ask checks again.
    #[cfg(feature = "testing")]
    pub(super) fn forget(&self) {
        self.answer.store(UNKNOWN, Ordering::SeqCst);
    }

    /// Keeps `yes` as though a check had answered it.
    #[cfg(feature = "testing")]
    pub(super) fn keep(&self, yes: bool) {
        self.answer
            .store(if yes { YES } else { NO }, Ordering::SeqCst);
    }
}

/// The VM's session check: a session made (yes); a definite failure, a hang, or any failure
/// twice (no).
fn vt_gate(mut check: impl FnMut() -> Result<(), CoreError>) -> bool {
    for _ in 0..2 {
        match check() {
            Ok(()) => return true,
            Err(e) if e.code == "ENCODER_HUNG" || crate::probe::open_failure::definite(&e) => {
                return false;
            }
            Err(_) => {}
        }
    }
    false
}

/// The gate's encoder: a 64 × 64 H.264 proxy (its own hang deadline is 4 s before scaling; the
/// gate's check is waited for [`vm_check_deadline`] instead).
pub(super) fn check_config() -> EncoderConfig {
    EncoderConfig {
        codec: VideoCodec::H264,
        profile: None,
        size: Size::new(64, 64),
        rate: Rational::from_int(30),
        gop: Gop {
            key_every_frames: 30,
            closed: true,
            intra_only: false,
            b_frames: false,
        },
        rc: RateControl::Crf(38),
        purpose: EncodePurpose::Proxy,
        adapter: None,
        preset: None,
        threads: 1,
        colour: ColourTags::BT709,
    }
}

/// One session check on a detached thread, waited for up to [`vm_check_deadline`]: past it,
/// `ENCODER_HUNG` (the thread runs on and drops its session whenever its open returns). A
/// failed check is one line on stderr. The check is counted (`testing`) here, before its
/// thread starts, so a count read after the ask returns does not depend on when that thread
/// runs.
fn bounded_check() -> Result<(), CoreError> {
    #[cfg(feature = "testing")]
    hooks::CHECKS.fetch_add(1, Ordering::SeqCst);
    let cfg = check_config();
    let deadline = vm_check_deadline();
    let start = Instant::now();
    match bounded("videotoolbox-gate", deadline, move || {
        vt_session_check(&cfg)
    }) {
        Ok(Err(e)) => {
            let ms = start.elapsed().as_millis();
            // The OSStatus, when the open gave one: whether the failure was definite or transient.
            let status = e
                .details
                .get("status")
                .map_or_else(String::new, |s| format!(" (status {s})"));
            eprintln!(
                "fin-codecs: videotoolbox-gate: the VM session check failed after {ms} ms: {}: {}{status}",
                e.code, e.message
            );
            Err(e)
        }
        Ok(result) => result,
        Err(Unanswered::Hung) => {
            let details = json!({ "backend": "videotoolbox", "deadlineMs": deadline.as_millis() });
            let message = "VideoToolbox's gate session did not open in time";
            Err(CoreError::new("ENCODER_HUNG", message).with_details(details))
        }
        Err(Unanswered::Failed(reason)) => {
            let details = json!({ "backend": "videotoolbox", "reason": reason });
            let message = "VideoToolbox's gate check ended without an answer";
            Err(CoreError::new("ENCODE_FAILED", message).with_details(details))
        }
    }
}

/// Why a [`bounded`] check gave no answer.
pub(super) enum Unanswered {
    /// It did not answer by its deadline.
    Hung,
    /// Its thread did not start (`"thread"`) or ended without answering (`"noAnswer"`).
    Failed(&'static str),
}

/// Runs `check` on a detached thread named `name` and waits for its answer no longer than
/// `deadline`; past it the thread is abandoned (it runs on and drops whatever it made). No
/// answer is one line on stderr (`fin-codecs: <name>: …`, with the deadline and the time
/// waited), so a worker's log shows a VM's wedged codec service. Shared by the VideoToolbox
/// gate and, in a VM, the AV1 decoder gate (`av1_decode_available`). In `testing` builds a
/// stall set by `stall_videotoolbox_session_probe` holds the thread first.
pub(super) fn bounded<T: Send + 'static>(
    name: &str,
    deadline: Duration,
    check: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Unanswered> {
    #[cfg(feature = "testing")]
    let stall = hooks::STALL
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let start = Instant::now();
    let (tx, rx) = sync_channel(1);
    let spawned = thread::Builder::new().name(name.into()).spawn(move || {
        #[cfg(feature = "testing")]
        if let Some(release) = stall {
            let _ = release.recv();
        }
        let _ = tx.send(check());
    });
    let unanswered = match spawned {
        Err(_) => Unanswered::Failed("thread"),
        Ok(_) => match rx.recv_timeout(deadline) {
            Ok(answer) => return Ok(answer),
            Err(RecvTimeoutError::Timeout) => Unanswered::Hung,
            Err(RecvTimeoutError::Disconnected) => Unanswered::Failed("noAnswer"),
        },
    };
    let (deadline_ms, ms) = (deadline.as_millis(), start.elapsed().as_millis());
    match unanswered {
        Unanswered::Hung => eprintln!(
            "fin-codecs: {name}: the VM session check did not answer within its {deadline_ms} ms deadline (waited {ms} ms)"
        ),
        Unanswered::Failed(why) => eprintln!(
            "fin-codecs: {name}: the VM session check gave no answer ({why}) after {ms} ms (deadline {deadline_ms} ms)"
        ),
    }
    Err(unanswered)
}

/// How long a VM gate check is waited for: [`vm_gate_check_deadline`], unscaled (or the
/// `testing` override, `set_videotoolbox_gate_deadline`).
pub(super) fn vm_check_deadline() -> Duration {
    #[cfg(feature = "testing")]
    if let Some(d) = *hooks::DEADLINE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
    {
        return d;
    }
    vm_gate_check_deadline()
}

/// Opens the gate's H.264 encoder (dropped at once): the error it failed with, if any.
fn vt_session_check(cfg: &EncoderConfig) -> Result<(), CoreError> {
    #[cfg(feature = "testing")]
    {
        match hooks::STATUS.load(Ordering::SeqCst) {
            0 => {}
            hooks::MADE => return Ok(()),
            status => {
                let details = json!({ "backend": "videotoolbox", "status": status });
                return Err(CoreError::new("ENCODE_FAILED", "forced").with_details(details));
            }
        }
    }
    encode::session_check(cfg)
}

/// Whether this process runs in a macOS VM (`kern.hv_vmm_present` = 1; an unreadable sysctl is
/// a real Mac). `testing` builds also count `FIN_TEST_MAC_VM=1` (`testing::VM_ENV`).
pub(super) fn in_vm() -> bool {
    #[cfg(feature = "testing")]
    if super::testing::vm_forced() {
        return true;
    }
    sys::vmm_present() == Some(true)
}

/// The gate's test hooks (re-exported from `apple::testing`).
#[cfg(feature = "testing")]
pub(super) mod hooks {
    use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{Mutex, PoisonError};
    use std::time::Duration;

    use super::VT_GATE;

    pub(super) static STATUS: AtomicI32 = AtomicI32::new(0);
    /// A forced session made (not a failure status).
    pub(super) const MADE: i32 = 1;
    pub(super) static CHECKS: AtomicU64 = AtomicU64::new(0);
    pub(super) static STALL: Mutex<Option<Receiver<()>>> = Mutex::new(None);
    pub(super) static DEADLINE: Mutex<Option<Duration>> = Mutex::new(None);

    /// Makes [`videotoolbox_available`](super::videotoolbox_available)'s session check (made
    /// only in a VM) fail with `status` as an encoder's `ENCODE_FAILED` would (-12908, no
    /// encoder: definite; any other: no after a second try), succeed without a session at 1,
    /// or check for real again at 0. `false` once an answer is kept.
    pub fn fail_videotoolbox_session_probe(status: i32) -> bool {
        STATUS.store(status, Ordering::SeqCst);
        VT_GATE.kept().is_none()
    }

    /// Makes the next bounded VM gate check (the VideoToolbox gate's session check, or the AV1
    /// gate's in a VM) stall, as a wedged VM codec service would, until the returned sender
    /// sends or is dropped (then it goes on as it would have).
    pub fn stall_videotoolbox_session_probe() -> Sender<()> {
        let (tx, rx) = channel();
        *STALL.lock().unwrap_or_else(PoisonError::into_inner) = Some(rx);
        tx
    }

    /// Waits for each VM gate check (VideoToolbox's, and AV1's in a VM) no longer than
    /// `deadline` (`None`: the fixed `vm_gate_check_deadline` again). `Duration::ZERO` times out any check that has not answered already.
    pub fn set_videotoolbox_gate_deadline(deadline: Option<Duration>) {
        *DEADLINE.lock().unwrap_or_else(PoisonError::into_inner) = deadline;
    }

    /// Session checks the VideoToolbox gate has made so far in this process (forced ones too),
    /// each counted when its ask starts it, before its thread runs.
    pub fn videotoolbox_session_checks() -> u64 {
        CHECKS.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
