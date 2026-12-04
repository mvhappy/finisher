//! macOS (plan 6B-1 Tasks 4, 5, 8): VideoToolbox decode and encode before 6A's software pair.
//! Hardware decode of a row without a fixture comes from `VTIsHardwareDecodeSupported`, and
//! AV1's also needs a decompression session to open (the gate in `apple/mod.rs`,
//! `av1_decode_available`); AAC is AudioToolbox's (6C Task 15), so macOS has no gap.
//! VideoToolbox is offered at all only where its gate makes a session (`videotoolbox_available`,
//! #228: not in a confined media worker of a macOS VM).

use std::sync::Arc;

use fin_media::jobs::{AudioProfile, CapLevel, Profile};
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

/// macOS adds no audio gap: AudioToolbox decodes AAC-LC, HE-AAC and HE-AAC v2 and encodes
/// AAC-LC (6C Task 15); encoding HE-AAC is not offered anywhere.
pub(super) fn audio_gaps(
    _codec: AudioCodec,
    _profile: Option<AudioProfile>,
    _decode: CapLevel,
    _encode: CapLevel,
) -> Vec<Gap> {
    Vec::new()
}

/// Every audio backend of this build is here.
pub(super) fn audio_backend_here(_name: &str) -> bool {
    true
}
