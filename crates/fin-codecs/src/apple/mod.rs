//! VideoToolbox (macOS; plan 6B-1 Tasks 4–5, spec §6.1–6.2, §10.1): decoding H.264, HEVC
//! Main/Main10, AV1 (where the machine decodes it in hardware: M3 and later), VP9 (after the
//! supplemental decoder's registration) and ProRes, to NV12 or P010, HDR tone-mapped to SDR by
//! the OS. Class `os`. `unsafe` lives only in `sys.rs`.
//!
//! - `sys`: the OS calls behind safe functions;
//! - `format`: format descriptions from the track's records, pixel formats, colour, HDR;
//! - `session`: a session's life (rebuilt once when lost) and its typed errors;
//! - `decode`: the decoder (presentation-order queue, replay after a rebuild);
//! - `transfer`: planes copied out, HDR through `VTPixelTransferSession`.

mod decode;
mod format;
mod session;
#[allow(unsafe_code)]
mod sys;
mod transfer;

use fin_core::CoreError;
use fin_media::backend::BackendEntry;
use fin_media::jobs::Profile;
use fin_media::{Chroma, VideoCodec};

use crate::config::{DecoderConfig, StreamDesc};
use crate::registry::{DecoderBackend, entry};
use crate::traits::VideoDecoder;

/// VideoToolbox as a registry decoder: hardware first, class `os`.
pub struct VideoToolboxBackend;

/// Whether this machine decodes AV1 with VideoToolbox (Apple M3 and later).
pub fn av1_decode_available() -> bool {
    sys::hardware_decode(u32::from_be_bytes(*b"av01"))
}

/// Whether VideoToolbox decodes VP9 here (the supplemental decoder, registered on first ask).
pub fn vp9_decode_available() -> bool {
    sys::register_vp9();
    sys::hardware_decode(u32::from_be_bytes(*b"vp09"))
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

/// Test hooks: a VideoToolbox decoder whose session can be torn down as a GPU change would.
#[cfg(feature = "testing")]
pub mod testing {
    use super::*;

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

        pub fn decoder(&mut self) -> &mut dyn VideoDecoder {
            &mut self.0
        }
    }
}
