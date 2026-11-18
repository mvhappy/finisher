//! Linux (plan 6B-1 Task 8): 6A's software pair (dav1d, SVT-AV1) is every video backend until
//! 6B-2 adds VA-API (and libvpx for VP9, Decision 16), so H.264, HEVC and VP9 decode are
//! `laterBatch` 6B-2 and H.264 export needs the codec plugin. AAC is built (6C Decision 9:
//! symphonia decodes AAC-LC, vo-aacenc encodes it), so it has no gap (sp6 §26.7 residual 19);
//! HE-AAC decode takes the codec plugin (6C Task 17).

use fin_media::jobs::{AudioProfile, CapLevel, Profile};
use fin_media::{AudioCodec, VideoCodec};

use super::Gap;
use crate::config::AdapterBinding;
use crate::registry::ProbeResult;

pub(super) fn backends() -> ProbeResult {
    ProbeResult::software_only()
}

/// No OS query (no platform decoder before 6B-2).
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
    let later = matches!(codec, VideoCodec::H264 | VideoCodec::Hevc | VideoCodec::Vp9);
    if later && decode == CapLevel::None {
        gaps.push(Gap::LinuxDecodeLater);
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
