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

use std::sync::OnceLock;

use fin_core::CoreError;
use fin_media::backend::BackendEntry;
use fin_media::jobs::Profile;
use fin_media::{Chroma, VideoCodec};

use crate::config::{DecoderConfig, StreamDesc};
use crate::registry::{DecoderBackend, entry};
use crate::traits::VideoDecoder;

pub use encode::VideoToolboxEncoderBackend;

/// VideoToolbox as a registry decoder: hardware first, class `os`.
pub struct VideoToolboxBackend;

/// Whether this machine decodes AV1 with VideoToolbox (Apple M3 and later), asked once per
/// process.
///
/// `VTIsHardwareDecodeSupported` alone is not enough: a macOS VM on an M3 or later (GitHub's
/// `macos-15` runners) answers yes to it but has no AV1 decoder to make a session with
/// (`kVTCouldNotFindVideoDecoderErr`), so the registry would pick VideoToolbox, the worker would
/// fall back to dav1d and every cache key planned for VideoToolbox would mismatch. So a yes is
/// confirmed by making a real decompression session, through the decoder's own path
/// (`format::describe`'s description, `Session::open`), for a small 8-bit 4:2:0 Main stream.
pub fn av1_decode_available() -> bool {
    *AV1_AVAILABLE
        .get_or_init(|| sys::hardware_decode(u32::from_be_bytes(*b"av01")) && av1_session_opens())
}

static AV1_AVAILABLE: OnceLock<bool> = OnceLock::new();

/// An `av1C` record: version 1, Main profile, level 4.0, 8-bit 4:2:0, no config OBUs.
const PROBE_AV1C: [u8; 4] = [0x81, 0x08, 0x0c, 0x00];

/// Whether VideoToolbox makes an AV1 decompression session (one that is dropped at once).
fn av1_session_opens() -> bool {
    #[cfg(feature = "testing")]
    if testing::AV1_SESSION_FAILS.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    let av01 = u32::from_be_bytes(*b"av01");
    sys::FormatDesc::video(av01, 64, 64, &[("av1C", &PROBE_AV1C)])
        .and_then(|desc| session::Session::open(desc, format::NV12_VIDEO))
        .is_ok()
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
    /// any chroma (VideoToolbox converts it).
    fn decodes(&self, s: &StreamDesc) -> bool {
        let yuv420 = s.chroma == Chroma::Yuv420;
        match s.codec {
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
        }
    }

    fn open(&self, cfg: &DecoderConfig) -> Result<Box<dyn VideoDecoder>, CoreError> {
        Ok(Box::new(decode::open(cfg)?))
    }
}

/// Test hooks: a VideoToolbox decoder whose session can be torn down as a GPU change would, and
/// whose sessions can be counted.
#[cfg(feature = "testing")]
pub mod testing {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    pub(super) static AV1_SESSION_FAILS: AtomicBool = AtomicBool::new(false);

    /// Makes [`av1_decode_available`]'s session check fail, as in a VM with no AV1 decoder.
    /// The answer is kept once asked, so this works only before the first ask in the process:
    /// `false` when it came too late.
    pub fn fail_av1_session_probe() -> bool {
        AV1_SESSION_FAILS.store(true, Ordering::SeqCst);
        AV1_AVAILABLE.get().is_none()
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
