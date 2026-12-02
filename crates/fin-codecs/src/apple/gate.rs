//! The VideoToolbox gate (#228): whether VideoToolbox can make a session in this process, asked
//! before it is offered as a decoder or an encoder. In a VM its check opens an H.264 encoder on
//! a thread of its own, bounded by the encoder hang deadline, so a wedged VM codec service
//! answers no instead of stalling the capability probe.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use fin_core::{CoreError, Rational};
use fin_media::backend::EncodePurpose;
use fin_media::{ColourTags, Size, VideoCodec};
use serde_json::json;

use super::{NO, UNKNOWN, YES, encode, sys};
use crate::config::{EncoderConfig, Gop, RateControl};
use crate::hung::scale::scaled_hang_deadline;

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
/// thread and is waited for no longer than that encoder's hang deadline (scaled by the QoS
/// scale, `hung::scale`); past it the thread is abandoned, as a hung encoder's is, and the
/// answer is no. A session made is yes; a definite failure (`probe::open_failure::definite`: no
/// encoder here, a refused configuration), a hang, or any other failure twice is no. On a real
/// Mac it opens none: every Mac this runs on makes that session, and a check under the
/// machine's load could fail for no lasting reason (#1018), so the answer is yes and a job's
/// own open meets any failure and says so. Either answer is kept for the process, and the first
/// ask is serialised: concurrent first askers wait for its answer instead of each checking.
pub fn videotoolbox_available() -> bool {
    if let Some(yes) = kept() {
        return yes;
    }
    let _first = FIRST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(yes) = kept() {
        return yes;
    }
    let yes = !in_vm() || vt_gate(bounded_check);
    VT_GATE.store(if yes { YES } else { NO }, Ordering::Release);
    yes
}

/// [`videotoolbox_available`]'s kept answer: [`UNKNOWN`] until the first ask.
pub(super) static VT_GATE: AtomicU8 = AtomicU8::new(UNKNOWN);

/// Held by the first ask while it checks.
static FIRST: Mutex<()> = Mutex::new(());

fn kept() -> Option<bool> {
    match VT_GATE.load(Ordering::Acquire) {
        YES => Some(true),
        NO => Some(false),
        _ => None,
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

/// The gate's encoder: a 64 × 64 H.264 proxy (its hang deadline is 4 s before scaling).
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

/// One session check on a detached thread, waited for up to the hang deadline: past it,
/// `ENCODER_HUNG` (the thread runs on and drops its session whenever its open returns).
fn bounded_check() -> Result<(), CoreError> {
    let cfg = check_config();
    let deadline = deadline(&cfg);
    let (tx, rx) = sync_channel(1);
    let spawned = thread::Builder::new()
        .name("videotoolbox-gate".into())
        .spawn(move || {
            let _ = tx.send(vt_session_check(&cfg));
        });
    if let Err(e) = spawned {
        let details = json!({ "backend": "videotoolbox", "reason": "thread" });
        let message = format!("VideoToolbox gate thread: {e}");
        return Err(CoreError::new("ENCODE_FAILED", message).with_details(details));
    }
    match rx.recv_timeout(deadline) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => {
            let details = json!({ "backend": "videotoolbox", "deadlineMs": deadline.as_millis() });
            let message = "VideoToolbox's gate session did not open in time";
            Err(CoreError::new("ENCODER_HUNG", message).with_details(details))
        }
        Err(RecvTimeoutError::Disconnected) => {
            let details = json!({ "backend": "videotoolbox", "reason": "noAnswer" });
            let message = "VideoToolbox's gate check ended without an answer";
            Err(CoreError::new("ENCODE_FAILED", message).with_details(details))
        }
    }
}

fn deadline(cfg: &EncoderConfig) -> Duration {
    #[cfg(feature = "testing")]
    if let Some(d) = *hooks::DEADLINE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
    {
        return d;
    }
    scaled_hang_deadline(cfg.hang_deadline())
}

/// Opens the gate's H.264 encoder (dropped at once): the error it failed with, if any.
fn vt_session_check(cfg: &EncoderConfig) -> Result<(), CoreError> {
    #[cfg(feature = "testing")]
    {
        hooks::CHECKS.fetch_add(1, Ordering::SeqCst);
        let stall = hooks::STALL
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(release) = stall {
            let _ = release.recv();
        }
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
fn in_vm() -> bool {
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

    use super::{UNKNOWN, VT_GATE};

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
        VT_GATE.load(Ordering::SeqCst) == UNKNOWN
    }

    /// Makes the gate's next session check stall, as a wedged VM codec service would, until the
    /// returned sender sends or is dropped (then it goes on as it would have).
    pub fn stall_videotoolbox_session_probe() -> Sender<()> {
        let (tx, rx) = channel();
        *STALL.lock().unwrap_or_else(PoisonError::into_inner) = Some(rx);
        tx
    }

    /// Waits for each session check no longer than `deadline` (`None`: the encoder hang
    /// deadline again). `Duration::ZERO` times out any check that has not answered already.
    pub fn set_videotoolbox_gate_deadline(deadline: Option<Duration>) {
        *DEADLINE.lock().unwrap_or_else(PoisonError::into_inner) = deadline;
    }

    /// Session checks the VideoToolbox gate has made so far in this process (forced ones too).
    pub fn videotoolbox_session_checks() -> u64 {
        CHECKS.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_is_bounded_by_the_proxy_hang_deadline() {
        assert_eq!(check_config().hang_deadline(), Duration::from_secs(4));
    }
}
