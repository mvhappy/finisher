//! Linux (plan 6B-1 Task 8, 6B-2 Task 10): every video backend is Finisher's own software:
//! dav1d (AV1 decode), libvpx (VP9 decode, 6B-2 Task 9) and SVT-AV1 (AV1 encode). Linux hardware
//! decode waits for issue #18 (VA-API). Finisher has no H.264 or HEVC code at all (6B-2 OD1), so
//! their decode rows point to the codec plugin (`h26xPluginLinux`), as H.264 export does. AAC is
//! built (6C Decision 9: symphonia decodes AAC-LC, vo-aacenc encodes it), so it has no gap (sp6
//! §26.7 residual 19); HE-AAC decode takes the codec plugin (6C Task 17).

use std::sync::Arc;

use fin_media::jobs::{AudioProfile, CapLevel, Profile};
use fin_media::{AudioCodec, VideoCodec};

use super::Gap;
use crate::av1::{Dav1dBackend, SvtBackend};
use crate::config::AdapterBinding;
use crate::registry::ProbeResult;
use crate::vpx::LibvpxBackend;

/// dav1d, libvpx and SVT-AV1: software, always built, so no fixture decodes on Linux.
pub(super) fn backends() -> ProbeResult {
    ProbeResult::new(
        vec![Arc::new(Dav1dBackend), Arc::new(LibvpxBackend)],
        vec![Arc::new(SvtBackend)],
    )
}

/// No OS query (no platform decoder on Linux; VA-API is issue #18).
pub(super) fn hw_decode(
    _codec: VideoCodec,
    _profile: Option<Profile>,
    _bit_depth: u8,
    _adapter: Option<AdapterBinding>,
) -> Option<bool> {
    None
}

pub(super) fn gaps(
    codec: VideoCodec,
    decode: CapLevel,
    encode: CapLevel,
    _adapter: Option<AdapterBinding>,
) -> Vec<Gap> {
    let mut gaps = Vec::new();
    let h26x = matches!(codec, VideoCodec::H264 | VideoCodec::Hevc);
    if h26x && decode == CapLevel::None {
        gaps.push(Gap::H26xPluginLinux);
    }
    if codec == VideoCodec::H264 && encode == CapLevel::None {
        gaps.push(Gap::H264ExportPluginLinux);
    }
    gaps
}

/// HE-AAC: symphonia decodes AAC-LC only, so HE-AAC takes the codec plugin (6C Decision 9).
pub(super) fn audio_gaps(
    codec: AudioCodec,
    profile: Option<AudioProfile>,
    decode: CapLevel,
    _encode: CapLevel,
) -> Vec<Gap> {
    let he = codec == AudioCodec::Aac && profile == Some(AudioProfile::HeAac);
    if he && decode == CapLevel::None {
        vec![Gap::HeAacPluginLinux]
    } else {
        Vec::new()
    }
}

/// Every audio backend of this build is here.
pub(super) fn audio_backend_here(_name: &str) -> bool {
    true
}
