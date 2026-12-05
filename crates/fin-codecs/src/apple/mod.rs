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
mod gate;
mod session;
#[allow(unsafe_code)]
mod sys;
mod transfer;

#[cfg(feature = "testing")]
use std::sync::atomic::Ordering;

use fin_core::CoreError;
use fin_media::backend::BackendEntry;
use fin_media::jobs::Profile;
use fin_media::{Chroma, VideoCodec};

use crate::config::{DecoderConfig, StreamDesc};
use crate::registry::{DecoderBackend, entry};
use crate::traits::VideoDecoder;
use sys::Status;

pub use encode::VideoToolboxEncoderBackend;
pub use gate::videotoolbox_available;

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
///
/// It asks [`videotoolbox_available`] first: where VideoToolbox makes no session, no AV1 session
/// is tried. In a VM the session check runs as the VideoToolbox gate's does
/// (`gate::bounded`, the same deadline): one that does not answer in time is a definite no.
/// Asks are serialised as the VideoToolbox gate's are (`gate::Kept`): concurrent first askers
/// wait for the one checking instead of each keeping its own check's answer.
pub fn av1_decode_available() -> bool {
    AV1_GATE.ask(|| {
        if !videotoolbox_available() || !sys::hardware_decode(AV01) {
            Some(false)
        } else {
            av1_gate(av1_check)
        }
    })
}

/// [`av1_decode_available`]'s kept answer: unknown until a definite one.
static AV1_GATE: gate::Kept = gate::Kept::new();
const AV01: u32 = u32::from_be_bytes(*b"av01");

/// An `av1C` record: version 1, Main profile, level 4.0, 8-bit 4:2:0, no config OBUs.
const PROBE_AV1C: [u8; 4] = [0x81, 0x08, 0x0c, 0x00];

/// Not OS statuses: a VM's AV1 session check that did not answer by its deadline (definite),
/// or whose thread did not start or answer (tried again, as a passing failure is).
const AV1_HUNG: Status = i32::MIN;
const AV1_NO_ANSWER: Status = i32::MIN + 1;

/// The session check's answer to keep, `None` when it failed twice with a status that is not a
/// definite "no decoder" (or a hang, [`AV1_HUNG`]).
fn av1_gate(mut check: impl FnMut() -> Result<(), Status>) -> Option<bool> {
    for _ in 0..2 {
        match check() {
            Ok(()) => return Some(true),
            Err(status) if status == AV1_HUNG || session::NO_DECODER.contains(&status) => {
                return Some(false);
            }
            Err(_) => {}
        }
    }
    None
}

/// One AV1 session check, counted (`testing`) before it starts: in a VM bounded as the
/// VideoToolbox gate's is (`gate::bounded`, the same deadline; past it, [`AV1_HUNG`]), and a
/// failed one is a line on stderr, as that gate's is.
fn av1_check() -> Result<(), Status> {
    #[cfg(feature = "testing")]
    testing::AV1_SESSION_CHECKS.fetch_add(1, Ordering::SeqCst);
    if !gate::in_vm() {
        return av1_session_check();
    }
    let start = std::time::Instant::now();
    match gate::bounded("av1-gate", gate::vm_check_deadline(), av1_session_check) {
        Ok(Err(status)) => {
            let ms = start.elapsed().as_millis();
            eprintln!(
                "fin-codecs: av1-gate: the VM session check failed after {ms} ms: status {status}"
            );
            Err(status)
        }
        Ok(result) => result,
        Err(gate::Unanswered::Hung) => Err(AV1_HUNG),
        Err(gate::Unanswered::Failed(_)) => Err(AV1_NO_ANSWER),
    }
}

/// Makes an AV1 decompression session (dropped at once): the status it failed with, if any.
fn av1_session_check() -> Result<(), Status> {
    #[cfg(feature = "testing")]
    {
        match testing::AV1_SESSION_STATUS.load(Ordering::SeqCst) {
            0 => {}
            forced => return Err(forced),
        }
    }
    sys::FormatDesc::video(AV01, 64, 64, &[("av1C", &PROBE_AV1C)])
        .and_then(|desc| session::Session::open(desc, format::NV12_VIDEO))
        .map(drop)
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

    use super::gate::VT_GATE;
    use super::*;
    pub use gate::hooks::{
        fail_videotoolbox_session_probe, set_videotoolbox_gate_deadline,
        stall_videotoolbox_session_probe, videotoolbox_session_checks,
    };

    /// `FIN_TEST_MAC_VM=1`: this process counts as a macOS VM (the VideoToolbox gate's `in_vm`), so a Mac runs the VM path (`fin-workers`' `self_sandbox_macos`).
    pub const VM_ENV: &str = "FIN_TEST_MAC_VM";

    static FAKE_VM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// Counts this process as a macOS VM (`true`) or not, as [`VM_ENV`] does, from inside it.
    pub fn fake_vm(vm: bool) {
        FAKE_VM.store(vm, Ordering::SeqCst);
    }

    pub(super) fn vm_forced() -> bool {
        FAKE_VM.load(Ordering::SeqCst) || std::env::var_os(VM_ENV).is_some_and(|v| v == "1")
    }

    /// The VideoToolbox gate's kept answer, `None` before the first ask.
    pub fn videotoolbox_gate_kept() -> Option<bool> {
        VT_GATE.kept()
    }

    /// Forgets the VideoToolbox gate's kept answer, so the next ask checks again.
    pub fn forget_videotoolbox_gate() {
        VT_GATE.forget();
    }

    /// Keeps `yes` as the VideoToolbox gate's answer, as a check would have (the AV1 gate's
    /// prerequisite, so its own tests do not depend on this machine's VideoToolbox gate).
    pub fn keep_videotoolbox_gate(yes: bool) {
        VT_GATE.keep(yes);
    }

    pub(super) static AV1_SESSION_STATUS: AtomicI32 = AtomicI32::new(0);
    pub(super) static AV1_SESSION_CHECKS: AtomicU64 = AtomicU64::new(0);

    /// Makes [`av1_decode_available`]'s session check fail with `status` (-12906, a VM with no
    /// AV1 decoder; -12913, a decoder not available just now), or check for real again at 0.
    /// A definite answer is kept for the process, so call this before any other thread can ask
    /// (a thread inside the first ask has not kept its answer yet): `false` when one is kept.
    pub fn fail_av1_session_probe(status: i32) -> bool {
        AV1_SESSION_STATUS.store(status, Ordering::SeqCst);
        AV1_GATE.kept().is_none()
    }

    /// The gate's kept answer, `None` before a definite one.
    pub fn av1_gate_kept() -> Option<bool> {
        AV1_GATE.kept()
    }

    /// Forgets the gate's kept answer, so the next ask checks again.
    pub fn forget_av1_gate() {
        AV1_GATE.forget();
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
