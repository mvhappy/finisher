//! macOS (plan 6B-1 Tasks 4, 5, 8): VideoToolbox decode and encode before 6A's software pair.
//! Hardware decode of a row without a fixture comes from `VTIsHardwareDecodeSupported`; the
//! only OS gap is AAC (AudioToolbox is 6C Task 15's).

use std::sync::Arc;

use fin_media::jobs::{CapLevel, Profile};
use fin_media::{AudioCodec, VideoCodec};

use super::Gap;
use crate::config::AdapterBinding;
use crate::registry::{DecoderBackend, EncoderBackend, ProbeResult};

/// VideoToolbox (decode and encode), then dav1d and SVT-AV1.
pub(super) fn backends() -> ProbeResult {
    let decoders: Vec<Arc<dyn DecoderBackend>> = vec![
        Arc::new(crate::apple::VideoToolboxBackend),
        Arc::new(crate::av1::Dav1dBackend),
    ];
    let encoders: Vec<Arc<dyn EncoderBackend>> = vec![
        Arc::new(crate::apple::VideoToolboxEncoderBackend),
        Arc::new(crate::av1::SvtBackend),
    ];
    ProbeResult::new(decoders, encoders)
}

/// Whether VideoToolbox decodes `codec` in hardware here.
pub(super) fn hw_decode(
    codec: VideoCodec,
    profile: Option<Profile>,
    _bit_depth: u8,
    _adapter: Option<AdapterBinding>,
) -> Option<bool> {
    Some(crate::apple::hardware_decode(codec, profile))
}

/// macOS adds no video gap: VideoToolbox decodes every row's codec (AV1 on M3 and later;
/// dav1d before) and encodes H.264.
pub(super) fn gaps(
    _codec: VideoCodec,
    _decode: CapLevel,
    _encode: CapLevel,
    _adapter: Option<AdapterBinding>,
) -> Vec<Gap> {
    Vec::new()
}

/// AAC waits for AudioToolbox (6C Task 15).
pub(super) fn audio_gaps(codec: AudioCodec, decode: CapLevel, encode: CapLevel) -> Vec<Gap> {
    let none = decode == CapLevel::None || encode == CapLevel::None;
    if codec == AudioCodec::Aac && none {
        vec![Gap::OsAacLater]
    } else {
        Vec::new()
    }
}

/// Every audio backend of this build is here.
pub(super) fn audio_backend_here(_name: &str) -> bool {
    true
}
