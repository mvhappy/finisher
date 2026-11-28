//! The Media Foundation, D3D11 and DXGI calls behind safe functions (plan 6B-1 Tasks 6–7):
//! the only `unsafe` of `mf` (`#[allow(unsafe_code)]` on this module in `mf/mod.rs`; every
//! block carries a `// SAFETY:` comment).
//!
//! - `com`: COM per thread, `mfplat.dll` loaded at run time and started once (an N edition
//!   without the Media Feature Pack has none: [`Missing`]);
//! - `d3d`: a D3D11 device on the compositor's adapter (by LUID), its DXGI device manager and
//!   staging copies of decoded textures;
//! - `enumerate`: MFTs by category and subtype, hardware ones of one adapter;
//! - `os`: the edition (LTSC lacks the Store codec extensions);
//! - `props`: an encoder's `ICodecAPI` properties (the GUIDs passed in);
//! - `sample`: packets in, pictures and packets out;
//! - `transform`: one MFT, sync or async (by its events), and media types.
//!
//! Microsoft's H.264 encoder, the encoder category and the encoder `CODECAPI_AVEnc*`
//! properties are never named here (`check-encoder-call-sites`): `mf/encode.rs` and
//! `mf/codecapi.rs` pass them in.

mod com;
mod d3d;
mod enumerate;
mod os;
mod props;
mod sample;
mod transform;

#[cfg(feature = "testing")]
pub(crate) use com::hide_media_foundation;
pub(crate) use com::{Hr, Mfplat, Missing, startup};
pub(crate) use d3d::{D3d, adapter, adapters, default_luid, dxva, video_device};
pub(crate) use enumerate::{Found, Side, all_hardware, enumerate};
pub(crate) use os::{ltsc, os_build, umd_version};
pub(crate) use props::CodecApi;
pub(crate) use sample::{
    Layout, bytes, clean_point, decode_time, input, planes, texture_input, time,
};
pub(crate) use transform::{Event, MediaType, Mft, Output};

use windows::Win32::Media::MediaFoundation::MFT_CATEGORY_VIDEO_DECODER;
use windows::core::GUID;

/// The video decoder MFTs taking `subtype`, best first: hardware ones of the adapter `luid`
/// names (any adapter's when `None`), then software ones.
pub(crate) fn decoders(mf: &Mfplat, subtype: &GUID, luid: Option<u64>) -> Result<Vec<Found>, Hr> {
    enumerate(
        mf,
        &MFT_CATEGORY_VIDEO_DECODER,
        subtype,
        Side::Input,
        true,
        true,
        luid,
    )
}

/// Device removal (`DXGI_ERROR_DEVICE_REMOVED`, `_HUNG`, `_RESET`, `_DRIVER_INTERNAL_ERROR`)
/// and a hardware MFT that would not start streaming: the device is gone, not the data bad.
pub(crate) fn device_lost(hr: Hr) -> bool {
    const LOST: [u32; 5] = [
        0x887A_0005,
        0x887A_0006,
        0x887A_0007,
        0x887A_0020,
        0xC00D_3704,
    ];
    LOST.contains(&(hr as u32))
}
