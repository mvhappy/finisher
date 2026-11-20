//! Linux (plan 6B-1 Task 8, 6B-2 Task 10): every video backend is Finisher's own software:
//! dav1d (AV1 decode), libvpx (VP9 decode, 6B-2 Task 9; x86_64 only, so VP9 on Linux aarch64
//! takes the codec plugin, `vp9PluginLinux`, until libvpx is built there) and SVT-AV1 (AV1
//! encode). Linux hardware decode waits for issue #18 (VA-API). Compiled for any Unix that is not
//! macOS; libvpx only where `fin-vpx-sys` builds it. Finisher has no H.264 or HEVC code at all
//! (6B-2 OD1), so their decode rows point to the codec plugin (`h26xPluginLinux`), as H.264
//! export does. AAC is built (6C Decision 9: symphonia decodes AAC-LC, vo-aacenc encodes it), so
//! it has no gap (sp6 §26.7 residual 19); HE-AAC decode takes the codec plugin (6C Task 17).

use std::sync::Arc;

use fin_media::jobs::{AudioProfile, CapLevel, Profile};
use fin_media::{AudioCodec, VideoCodec};

use super::Gap;
use crate::av1::{Dav1dBackend, SvtBackend};
use crate::config::AdapterBinding;
use crate::registry::{DecoderBackend, ProbeResult};

/// Whether this build has libvpx (Linux x86_64; gated off on aarch64, `fin-vpx-sys`).
const LIBVPX: bool = cfg!(all(target_os = "linux", target_arch = "x86_64"));

/// libvpx's backend where it is built.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn libvpx() -> Option<Arc<dyn DecoderBackend>> {
    Some(Arc::new(crate::vpx::LibvpxBackend))
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn libvpx() -> Option<Arc<dyn DecoderBackend>> {
    None
}

/// dav1d, libvpx (where built) and SVT-AV1: software, always built, so no fixture decodes on
/// Linux.
pub(super) fn backends() -> ProbeResult {
    let mut decoders: Vec<Arc<dyn DecoderBackend>> = vec![Arc::new(Dav1dBackend)];
    decoders.extend(libvpx());
    ProbeResult::new(decoders, vec![Arc::new(SvtBackend)])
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
    gaps.extend(vp9_gap(LIBVPX, codec, decode));
    gaps
}

/// VP9 decode with no decoder on a build without libvpx (Linux aarch64). With libvpx built, a
/// VP9 row without it (a test's backends) says nothing, as before.
fn vp9_gap(libvpx: bool, codec: VideoCodec, decode: CapLevel) -> Option<Gap> {
    (!libvpx && codec == VideoCodec::Vp9 && decode == CapLevel::None).then_some(Gap::Vp9PluginLinux)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The libvpx gate (6B-2 Batch C review, S3): x86_64 Linux lists libvpx and gives VP9 no
    /// guidance; any other target (aarch64) has no VP9 decoder and points to the codec plugin.
    #[test]
    fn libvpx_is_listed_only_where_it_is_built() {
        let names: Vec<_> = backends()
            .decoders()
            .iter()
            .map(|d| d.entry().name)
            .collect();
        let x86_64_linux = cfg!(target_os = "linux") && cfg!(target_arch = "x86_64");
        assert_eq!(LIBVPX, x86_64_linux);
        assert_eq!(LIBVPX, fin_vpx_sys_built());
        if x86_64_linux {
            assert_eq!(names, ["dav1d", "libvpx"]);
        } else {
            assert_eq!(names, ["dav1d"]);
        }
        let none = CapLevel::None;
        assert_eq!(
            vp9_gap(false, VideoCodec::Vp9, none),
            Some(Gap::Vp9PluginLinux)
        );
        assert_eq!(vp9_gap(true, VideoCodec::Vp9, none), None);
        assert_eq!(vp9_gap(false, VideoCodec::Vp9, CapLevel::Sw), None);
        assert_eq!(vp9_gap(false, VideoCodec::Av1, none), None);
        let want: Vec<Gap> = vp9_gap(LIBVPX, VideoCodec::Vp9, none).into_iter().collect();
        assert_eq!(gaps(VideoCodec::Vp9, none, none, None), want);
    }

    #[cfg(target_os = "linux")]
    fn fin_vpx_sys_built() -> bool {
        fin_vpx_sys::BUILT
    }

    #[cfg(not(target_os = "linux"))]
    fn fin_vpx_sys_built() -> bool {
        false
    }
}
