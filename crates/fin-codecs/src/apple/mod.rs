//! VideoToolbox (macOS; plan 6B-1 Tasks 4–5, spec §6.1–6.2, §10.1): decoding H.264, HEVC
//! Main/Main10, AV1 (where the machine decodes it in hardware: M3 and later), VP9 (after the
//! supplemental decoder's registration) and ProRes, to NV12 or P010, HDR tone-mapped to SDR by
//! the OS; encoding H.264 High for proxies and HEVC Main/Main10 for test fixtures only (the
//! policy decides, Task 5). Class `os`. `unsafe` lives only in `sys` (`sys.rs`, `sys/`).
//!
//! - `sys`: the OS calls behind safe functions (`sys/decompress.rs`, `sys/compress.rs`);
//! - `format`: format descriptions from the track's records, pixel formats, the colour a frame
//!   is read with (container tags, then the stream's VUI or AV1 sequence header), HDR;
//! - `session`: a session's life (made again on a seek, rebuilt when lost) and its typed errors;
//! - `decode`: the decoder (presentation-order queue, replay after a rebuild);
//! - `encode`: the encoder (`VideoToolboxEncoderBackend`, reached only through `open_encoder`);
//! - `transfer`: planes copied out, HDR through `VTPixelTransferSession`.

mod decode;
mod encode;
mod format;
mod session;
#[allow(unsafe_code)]
mod sys;
mod transfer;

use std::sync::atomic::{AtomicU8, Ordering};

use fin_core::CoreError;
use fin_media::backend::BackendEntry;
use fin_media::jobs::Profile;
use fin_media::{Chroma, VideoCodec};

use crate::config::{DecoderConfig, StreamDesc};
use crate::registry::{DecoderBackend, entry};
use crate::traits::VideoDecoder;
use sys::Status;

pub use encode::VideoToolboxEncoderBackend;

/// VideoToolbox as a registry decoder: hardware first, class `os`.
pub struct VideoToolboxBackend;

/// Whether this machine decodes AV1 with VideoToolbox (Apple M3 and later).
///
/// `VTIsHardwareDecodeSupported` alone is not enough: a macOS VM on an M3 or later (GitHub's
/// `macos-15` runners) answers yes to it but has no AV1 decoder to make a session with
/// (`kVTCouldNotFindVideoDecoderErr`), so the registry would pick VideoToolbox, the worker would
/// fall back to dav1d and every cache key planned for VideoToolbox would mismatch. So a yes is
/// confirmed by making a real decompression session, through the decoder's own path
/// (`format::describe`'s description, `Session::open`), for a small 8-bit 4:2:0 Main stream.
///
/// The answer is kept for the process only when it is definite: a session made, no hardware
/// decode, or a "no decoder" status (`session::NO_DECODER`). Any other failure (the decoder
/// not available just now, an XPC hiccup, a GPU change) is tried once more and, failing again,
/// answers no this time only: host and workers each ask, and a no kept from a passing failure
/// on one side would plan AV1 for dav1d there and VideoToolbox on the other (`PLAN_MISMATCH`).
pub fn av1_decode_available() -> bool {
    match AV1_GATE.load(Ordering::Acquire) {
        YES => return true,
        NO => return false,
        _ => {}
    }
    let answer = if sys::hardware_decode(AV01) {
        av1_gate(av1_session_check)
    } else {
        Some(false)
    };
    if let Some(yes) = answer {
        AV1_GATE.store(if yes { YES } else { NO }, Ordering::Release);
    }
    answer.unwrap_or(false)
}

/// [`av1_decode_available`]'s kept answer: [`UNKNOWN`] until a definite one.
static AV1_GATE: AtomicU8 = AtomicU8::new(UNKNOWN);
const UNKNOWN: u8 = 0;
const YES: u8 = 1;
const NO: u8 = 2;

const AV01: u32 = u32::from_be_bytes(*b"av01");

/// An `av1C` record: version 1, Main profile, level 4.0, 8-bit 4:2:0, no config OBUs.
const PROBE_AV1C: [u8; 4] = [0x81, 0x08, 0x0c, 0x00];

/// The session check's answer to keep, `None` when it failed twice with a status that is not a
/// definite "no decoder".
fn av1_gate(mut check: impl FnMut() -> Result<(), Status>) -> Option<bool> {
    for _ in 0..2 {
        match check() {
            Ok(()) => return Some(true),
            Err(status) if session::NO_DECODER.contains(&status) => return Some(false),
            Err(_) => {}
        }
    }
    None
}

/// Makes an AV1 decompression session (dropped at once): the status it failed with, if any.
fn av1_session_check() -> Result<(), Status> {
    #[cfg(feature = "testing")]
    {
        testing::AV1_SESSION_CHECKS.fetch_add(1, Ordering::SeqCst);
        match testing::AV1_SESSION_STATUS.load(Ordering::SeqCst) {
            0 => {}
            forced => return Err(forced),
        }
    }
    sys::FormatDesc::video(AV01, 64, 64, &[("av1C", &PROBE_AV1C)])
        .and_then(|desc| session::Session::open(desc, format::NV12_VIDEO))
        .map(drop)
}

/// Whether VideoToolbox can make a session in this process (#228): asked before it is offered
/// as a decoder ([`VideoToolboxBackend`]'s `decodes`) or an encoder
/// ([`VideoToolboxEncoderBackend`]'s `encodes`), so a worker where none can be made has no
/// VideoToolbox at all (an H.264 proxy is `CODEC_UNAVAILABLE`, AV1 goes to dav1d, and
/// `media.capabilities` lists it nowhere) instead of a backend whose sessions fail
/// (`ENCODE_FAILED`). The OS's own queries (`VTIsHardwareDecodeSupported`) open no session: a
/// confined media worker in a macOS VM, whose `worker` profile grants neither of the VM's
/// paravirtual clients (`AppleParavirtDeviceUserClient`,
/// `AppleVideoToolboxParavirtualizationUserClient`), still gets their answers, but no session.
///
/// The check opens an H.264 encoder as a proxy's is (`encode::session_check`: made, configured,
/// its primer encoded), the session every Mac this runs on makes in hardware, and drops it. Its
/// answer is kept for the process, as [`av1_decode_available`]'s is, when it is definite: a
/// session made (yes); a definite failure (`probe::open_failure::definite`: no encoder here, a
/// refused configuration) or, in a VM (`kern.hv_vmm_present`; not a supported host, D31), a
/// failure twice (no). Any other failure, twice, on a real Mac may be the machine's load
/// (#1018): that ask answers yes and the next checks again, so the probe's test clip and a
/// job's open meet the failure and say so (`openFailed`, a provisional report).
pub fn videotoolbox_available() -> bool {
    match VT_GATE.load(Ordering::Acquire) {
        YES => return true,
        NO => return false,
        _ => {}
    }
    let (kept, now) = vt_gate(vt_session_check, in_vm());
    if let Some(yes) = kept {
        VT_GATE.store(if yes { YES } else { NO }, Ordering::Release);
    }
    now
}

/// [`videotoolbox_available`]'s kept answer: [`UNKNOWN`] until a definite one.
static VT_GATE: AtomicU8 = AtomicU8::new(UNKNOWN);

/// The session check's answer to keep (`None`: none) and this ask's.
fn vt_gate(mut check: impl FnMut() -> Result<(), CoreError>, vm: bool) -> (Option<bool>, bool) {
    for _ in 0..2 {
        match check() {
            Ok(()) => return (Some(true), true),
            Err(e) if crate::probe::open_failure::definite(&e) => return (Some(false), false),
            Err(_) => {}
        }
    }
    if vm {
        (Some(false), false)
    } else {
        (None, true)
    }
}

/// Opens the gate's H.264 encoder (dropped at once): the error it failed with, if any.
fn vt_session_check() -> Result<(), CoreError> {
    #[cfg(feature = "testing")]
    {
        testing::VT_SESSION_CHECKS.fetch_add(1, Ordering::SeqCst);
        match testing::VT_SESSION_STATUS.load(Ordering::SeqCst) {
            0 => {}
            status => {
                let details = serde_json::json!({ "backend": "videotoolbox", "status": status });
                return Err(CoreError::new("ENCODE_FAILED", "forced").with_details(details));
            }
        }
    }
    encode::session_check()
}

/// Whether this process runs in a macOS VM (`kern.hv_vmm_present` = 1; an unreadable sysctl is
/// a real Mac). `testing` builds also count `FIN_TEST_MAC_VM=1` ([`testing::VM_ENV`]).
fn in_vm() -> bool {
    #[cfg(feature = "testing")]
    if testing::vm_forced() {
        return true;
    }
    sys::vmm_present() == Some(true)
}

/// Whether VideoToolbox decodes VP9 here (the supplemental decoder, registered on first ask).
pub fn vp9_decode_available() -> bool {
    sys::register_vp9();
    sys::hardware_decode(u32::from_be_bytes(*b"vp09"))
}

/// Whether VideoToolbox decodes `codec` (at `profile`) in hardware on this machine
/// (`VTIsHardwareDecodeSupported`; VP9 after its registration): the capability probe's answer
/// for a row it has no fixture to decode (plan 6B-1 Task 8). AV1's is [`av1_decode_available`]'s
/// (confirmed by a session), so the probe's row and the registry's pick agree.
pub fn hardware_decode(codec: VideoCodec, profile: Option<Profile>) -> bool {
    let fourcc = match (codec, profile) {
        (VideoCodec::H264, _) => b"avc1",
        (VideoCodec::Hevc, _) => b"hvc1",
        (VideoCodec::Av1, _) => return av1_decode_available(),
        (VideoCodec::Vp9, _) => {
            sys::register_vp9();
            b"vp09"
        }
        (VideoCodec::ProRes, Some(Profile::ProRes4444)) => b"ap4h",
        (VideoCodec::ProRes, _) => b"apcn",
        _ => return false,
    };
    sys::hardware_decode(u32::from_be_bytes(*fourcc))
}

impl DecoderBackend for VideoToolboxBackend {
    fn entry(&self) -> &'static BackendEntry {
        entry("videotoolbox")
    }

    fn hw(&self) -> bool {
        true
    }

    /// 4:2:0 at the depths each codec's profiles carry (the output is NV12 or P010); ProRes at
    /// any chroma (VideoToolbox converts it). None where VideoToolbox makes no session
    /// ([`videotoolbox_available`]).
    fn decodes(&self, s: &StreamDesc) -> bool {
        let yuv420 = s.chroma == Chroma::Yuv420;
        let claims = match s.codec {
            VideoCodec::H264 => yuv420 && s.bit_depth == 8,
            VideoCodec::Hevc => {
                yuv420
                    && matches!(s.bit_depth, 8 | 10)
                    && matches!(s.profile, None | Some(Profile::Main | Profile::Main10))
            }
            VideoCodec::Av1 => {
                yuv420
                    && matches!(s.bit_depth, 8 | 10)
                    && matches!(s.profile, None | Some(Profile::Main))
                    && av1_decode_available()
            }
            VideoCodec::Vp9 => yuv420 && matches!(s.bit_depth, 8 | 10) && vp9_decode_available(),
            VideoCodec::ProRes => true,
            _ => false,
        };
        claims && videotoolbox_available()
    }

    fn open(&self, cfg: &DecoderConfig) -> Result<Box<dyn VideoDecoder>, CoreError> {
        Ok(Box::new(decode::open(cfg)?))
    }
}

/// Test hooks: the AV1 gate's and the VideoToolbox gate's session checks forced to fail and
/// their kept answers read, a VM faked, and a VideoToolbox decoder whose session can be torn down
/// as a GPU change would, and whose sessions can be counted.
#[cfg(feature = "testing")]
pub mod testing {
    use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

    use super::*;

    pub(super) static VT_SESSION_STATUS: AtomicI32 = AtomicI32::new(0);
    pub(super) static VT_SESSION_CHECKS: AtomicU64 = AtomicU64::new(0);

    /// `FIN_TEST_MAC_VM=1`: this process counts as a macOS VM ([`in_vm`], and the VideoToolbox
    /// gate's), so a Mac runs the VM path (`fin-workers`' `self_sandbox_macos`).
    pub const VM_ENV: &str = "FIN_TEST_MAC_VM";

    static FAKE_VM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// Counts this process as a macOS VM (`true`) or not, as [`VM_ENV`] does, from inside it.
    pub fn fake_vm(vm: bool) {
        FAKE_VM.store(vm, Ordering::SeqCst);
    }

    pub(super) fn vm_forced() -> bool {
        FAKE_VM.load(Ordering::SeqCst) || std::env::var_os(VM_ENV).is_some_and(|v| v == "1")
    }

    /// Makes [`videotoolbox_available`]'s session check fail with `status` as an encoder's
    /// `ENCODE_FAILED` would (-12908, no encoder: definite; any other: definite only in a VM),
    /// or check for real again at 0. As [`fail_av1_session_probe`]: `false` once an answer is
    /// kept.
    pub fn fail_videotoolbox_session_probe(status: i32) -> bool {
        VT_SESSION_STATUS.store(status, Ordering::SeqCst);
        VT_GATE.load(Ordering::SeqCst) == UNKNOWN
    }

    /// The VideoToolbox gate's kept answer, `None` before a definite one.
    pub fn videotoolbox_gate_kept() -> Option<bool> {
        match VT_GATE.load(Ordering::SeqCst) {
            YES => Some(true),
            NO => Some(false),
            _ => None,
        }
    }

    /// Forgets the VideoToolbox gate's kept answer, so the next ask checks again.
    pub fn forget_videotoolbox_gate() {
        VT_GATE.store(UNKNOWN, Ordering::SeqCst);
    }

    /// Session checks the VideoToolbox gate has made so far in this process (forced ones too).
    pub fn videotoolbox_session_checks() -> u64 {
        VT_SESSION_CHECKS.load(Ordering::SeqCst)
    }

    pub(super) static AV1_SESSION_STATUS: AtomicI32 = AtomicI32::new(0);
    pub(super) static AV1_SESSION_CHECKS: AtomicU64 = AtomicU64::new(0);

    /// Makes [`av1_decode_available`]'s session check fail with `status` (-12906, a VM with no
    /// AV1 decoder; -12913, a decoder not available just now), or check for real again at 0.
    /// A definite answer is kept for the process, so call this before any other thread can ask
    /// (a thread inside the first ask has not kept its answer yet): `false` when one is kept.
    pub fn fail_av1_session_probe(status: i32) -> bool {
        AV1_SESSION_STATUS.store(status, Ordering::SeqCst);
        AV1_GATE.load(Ordering::SeqCst) == UNKNOWN
    }

    /// The gate's kept answer, `None` before a definite one.
    pub fn av1_gate_kept() -> Option<bool> {
        match AV1_GATE.load(Ordering::SeqCst) {
            YES => Some(true),
            NO => Some(false),
            _ => None,
        }
    }

    /// Forgets the gate's kept answer, so the next ask checks again.
    pub fn forget_av1_gate() {
        AV1_GATE.store(UNKNOWN, Ordering::SeqCst);
    }

    /// Session checks the gate has made so far in this process (forced ones included).
    pub fn av1_session_checks() -> u64 {
        AV1_SESSION_CHECKS.load(Ordering::SeqCst)
    }

    /// `VTIsHardwareDecodeSupported('av01')` alone, without the session check.
    pub fn av1_hardware_decode() -> bool {
        sys::hardware_decode(AV01)
    }

    /// Whether this process runs in a VM (`sysctl kern.hv_vmm_present`, or [`VM_ENV`]), `None`
    /// when the sysctl cannot be read.
    pub fn in_vm() -> Option<bool> {
        if vm_forced() {
            return Some(true);
        }
        sys::vmm_present()
    }

    pub struct Invalidatable(super::decode::VtDecoder);

    /// Opens `cfg.track` on VideoToolbox directly (no registry).
    pub fn open(cfg: &DecoderConfig) -> Result<Invalidatable, CoreError> {
        decode::open(cfg).map(Invalidatable)
    }

    impl Invalidatable {
        /// Tears the live session down; the next packet finds it lost.
        pub fn invalidate_session(&self) {
            self.0.invalidate_session()
        }

        /// The next frame out of the session is reported as a lost session through the output
        /// callback (not by `decode_frame`), as when the OS tears it down mid-frame.
        pub fn lose_next_output(&self) {
            self.0.lose_next_output()
        }

        /// Sessions made so far: one at open, one per `flush`, one per rebuild.
        pub fn sessions_made(&self) -> u64 {
            self.0.sessions_made()
        }

        /// Sets the least time between rebuilds of a lost session (60 s by default).
        pub fn set_rebuild_window(&mut self, window: std::time::Duration) {
            self.0.set_rebuild_window(window)
        }

        pub fn decoder(&mut self) -> &mut dyn VideoDecoder {
            &mut self.0
        }
    }
}
