//! Windows 11 (plan 6B-1 Tasks 6–8): Media Foundation before 6A's software pair.
//!
//! - **Backends** of the compositor's adapter (`backends_on`; the hardware adapter with the most
//!   video memory when no GPU is open yet): Microsoft's decoder MFTs (`mf-ms`, decoding on that GPU through DXVA)
//!   before dav1d; that GPU vendor's hardware H.264 encoder MFT (`mf-hw`) and Microsoft's H.264
//!   encoder MFT (`mf-ms`) before SVT-AV1. The report's encoder adapters carry the GPU's PCI ids
//!   and driver major version.
//! - **Hardware decode** of a row without a fixture (HEVC, VP9, 10-bit) is the adapter's DXVA
//!   decoder profile, which Microsoft's MFTs use.
//! - **Gaps:** `MediaFeaturePack` (no Media Foundation: an N edition), `HevcExtensions` and
//!   `Av1Extension` (Microsoft's MFT for the codec is not installed), `LtscStoreCodecs` (an LTSC
//!   edition missing one of them; "may lack" until an LTSC host verifies, Task 21), and
//!   `GpuDriverDecode` (Microsoft's MFT decodes H.264 or HEVC 8-bit only in software on a GPU
//!   vendor's adapter, which every such GPU of the last decade decodes: its driver lacks the
//!   DXVA profile). AAC is Media Foundation's (6C Task 16): `MediaFeaturePack` without it.

use fin_media::jobs::{CapLevel, Profile};
use fin_media::{AudioCodec, VideoCodec};

use super::Gap;
use crate::config::AdapterBinding;
use crate::registry::ProbeResult;

/// PCI vendors whose GPUs all decode H.264 and HEVC 8-bit in hardware (AMD, NVIDIA, Intel).
const GPU_VENDORS: [u32; 3] = [0x1002, 0x10de, 0x8086];

pub(super) fn backends() -> ProbeResult {
    backends_on(None)
}

/// Media Foundation's backends of `adapter` (else the default adapter: the most video memory).
pub(super) fn backends_on(adapter: Option<AdapterBinding>) -> ProbeResult {
    // DXGI's own reading of the adapter (by LUID): its driver major version, which wgpu's
    // D3D12 adapter information does not carry.
    let adapter = match adapter {
        Some(a) => crate::mf::adapter(a.luid)
            .filter(|_| a.luid.is_some())
            .or(Some(a)),
        None => crate::mf::adapter(None),
    };
    crate::mf::platform(adapter)
}

/// The adapter's DXVA answer, when Media Foundation is here.
pub(super) fn hw_decode(codec: VideoCodec, profile: Option<Profile>) -> Option<bool> {
    if !crate::mf::media_foundation() {
        return None;
    }
    let depth = if profile == Some(Profile::Main10) {
        10
    } else {
        8
    };
    Some(crate::mf::hardware_decode(codec, profile, depth, None))
}

pub(super) fn gaps(codec: VideoCodec, decode: CapLevel, _encode: CapLevel) -> Vec<Gap> {
    let ours = matches!(
        codec,
        VideoCodec::H264 | VideoCodec::Hevc | VideoCodec::Av1 | VideoCodec::Vp9
    );
    if !ours {
        return Vec::new();
    }
    if !crate::mf::media_foundation() {
        return vec![Gap::MediaFeaturePack];
    }
    let mut gaps = Vec::new();
    let installed = crate::mf::decodes(codec);
    match codec {
        VideoCodec::Hevc if !installed => gaps.push(Gap::HevcExtensions),
        VideoCodec::Av1 if !installed => gaps.push(Gap::Av1Extension),
        _ => {}
    }
    if !installed && codec != VideoCodec::H264 && crate::mf::ltsc() {
        gaps.push(Gap::LtscStoreCodecs);
    }
    let driver_should = matches!(codec, VideoCodec::H264 | VideoCodec::Hevc)
        && installed
        && decode == CapLevel::Sw
        && crate::mf::adapter(None).is_some_and(|a| GPU_VENDORS.contains(&a.id.vendor_id));
    if driver_should {
        gaps.push(Gap::GpuDriverDecode);
    }
    gaps
}

/// AAC is Media Foundation's (6C Task 16): none on an N edition without the Media Feature Pack.
pub(super) fn audio_gaps(codec: AudioCodec, _decode: CapLevel, _encode: CapLevel) -> Vec<Gap> {
    if codec == AudioCodec::Aac && !crate::mf::media_foundation() {
        vec![Gap::MediaFeaturePack]
    } else {
        Vec::new()
    }
}
