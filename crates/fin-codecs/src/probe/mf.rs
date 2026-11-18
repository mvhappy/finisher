//! Windows 11 (plan 6B-1 Tasks 6–8): Media Foundation before 6A's software pair.
//!
//! - **Backends** of the compositor's adapter (`backends_on`; the hardware adapter with the most
//!   video memory when no GPU is open yet): Microsoft's decoder MFTs (`mf-ms`, decoding on that
//!   GPU through DXVA) before dav1d; that GPU vendor's hardware H.264 encoder MFT (`mf-hw`) and Microsoft's H.264
//!   encoder MFT (`mf-ms`) before SVT-AV1. The report's encoder adapters carry the GPU's PCI ids
//!   and driver major version.
//! - **Hardware decode** of a row without a fixture (HEVC, VP9, 10-bit) is the adapter's DXVA
//!   decoder profile, which Microsoft's MFTs use.
//! - **Gaps:** `MediaFeaturePack` (no Media Foundation: an N edition), `HevcExtensions` and
//!   `Av1Extension` (Microsoft's MFT for the codec is not installed), `LtscStoreCodecs` (an LTSC
//!   edition missing one of them; "may lack" until an LTSC host verifies, Task 21), and
//!   `GpuDriverDecode` (Microsoft's MFT decodes H.264 only in software on a GPU vendor's
//!   adapter, which every GPU Windows 11 runs on decodes: its driver lacks the DXVA profile).
//!   All of them are of the probe's adapter (the compositor's), each row at its own depth. AAC
//!   is Media Foundation's (6C Task 16): `MediaFeaturePack` without it.

use fin_media::jobs::{AudioProfile, CapLevel, Profile};
use fin_media::{AudioCodec, VideoCodec};

use super::Gap;
use crate::config::AdapterBinding;
use crate::registry::ProbeResult;

/// PCI vendors whose GPUs all decode H.264 in hardware (AMD, NVIDIA, Intel).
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

/// `adapter`'s DXVA answer at the row's bit depth (else the default adapter's), when Media
/// Foundation is here.
pub(super) fn hw_decode(
    codec: VideoCodec,
    profile: Option<Profile>,
    bit_depth: u8,
    adapter: Option<AdapterBinding>,
) -> Option<bool> {
    if !crate::mf::media_foundation() {
        return None;
    }
    let luid = adapter.and_then(|a| a.luid);
    Some(crate::mf::hardware_decode(codec, profile, bit_depth, luid))
}

pub(super) fn gaps(
    codec: VideoCodec,
    decode: CapLevel,
    _encode: CapLevel,
    adapter: Option<AdapterBinding>,
) -> Vec<Gap> {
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
    // Only H.264 (8-bit, the one row): every GPU Windows 11 runs on decodes it in hardware, so
    // software decode on a GPU vendor's adapter means its driver lacks the DXVA profile. HEVC
    // and 10-bit depend on the GPU itself.
    let vendor = match adapter {
        Some(a) => Some(a.id.vendor_id),
        None => crate::mf::adapter(None).map(|a| a.id.vendor_id),
    };
    let driver_should = codec == VideoCodec::H264
        && installed
        && decode == CapLevel::Sw
        && vendor.is_some_and(|v| GPU_VENDORS.contains(&v));
    if driver_should {
        gaps.push(Gap::GpuDriverDecode);
    }
    gaps
}

/// Whether the audio backend `name` is here: `mediafoundation` only with Media Foundation.
pub(super) fn audio_backend_here(name: &str) -> bool {
    name != "mediafoundation" || crate::mf::media_foundation()
}

/// AAC is Media Foundation's (6C Task 16): none on an N edition without the Media Feature Pack.
pub(super) fn audio_gaps(
    codec: AudioCodec,
    _profile: Option<AudioProfile>,
    _decode: CapLevel,
    _encode: CapLevel,
) -> Vec<Gap> {
    if codec == AudioCodec::Aac && !crate::mf::media_foundation() {
        vec![Gap::MediaFeaturePack]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The driver guidance is for H.264 decoded in software on a GPU vendor's adapter only:
    /// every GPU Windows 11 runs on decodes H.264 in hardware, while HEVC (and any 10-bit
    /// profile) depends on the GPU, so software decode there is no sign of a missing driver.
    #[test]
    fn driver_guidance_only_for_h264() {
        let ours = crate::mf::adapter(None).is_some_and(|a| GPU_VENDORS.contains(&a.id.vendor_id));
        if !ours || !crate::mf::decodes(VideoCodec::Hevc) {
            eprintln!("notice: no GPU vendor's adapter or no HEVC decoder MFT; skipped");
            return;
        }
        let sw = |codec| gaps(codec, CapLevel::Sw, CapLevel::None, None);
        assert!(sw(VideoCodec::H264).contains(&Gap::GpuDriverDecode));
        assert!(!sw(VideoCodec::Hevc).contains(&Gap::GpuDriverDecode));
    }
}
