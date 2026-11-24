//! The DXGI and D3D11 video calls behind `d3d11va`'s [`super::DeviceHost`] and
//! [`super::VideoDevice`] (Windows only), the decoder's calls among them: the only `unsafe` of
//! `d3d11va`
//! (`#[allow(unsafe_code)]` on this module in `d3d11va/mod.rs`; every block carries a
//! `// SAFETY:` comment). Adapters and device creation are 6B-1's (`mf::sys::d3d`), reused
//! through its `video_device` entry.
//!
//! Written against the `windows` 0.62 crate and checked with `cargo check` for Windows; the
//! Windows GPU bench runs its rows (`tests/d3d11va_device.rs`, `FIN_REQUIRE_D3D11VA=1`).

mod decoder;
mod device;

pub use device::{SysDevice, SysHost};

use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
    DXGI_ERROR_DRIVER_INTERNAL_ERROR,
};

/// The `windows` crate's device-lost codes, which [`super::device_lost`] lists by value.
pub fn sys_lost_codes() -> [i32; 4] {
    [
        DXGI_ERROR_DEVICE_REMOVED.0,
        DXGI_ERROR_DEVICE_HUNG.0,
        DXGI_ERROR_DEVICE_RESET.0,
        DXGI_ERROR_DRIVER_INTERNAL_ERROR.0,
    ]
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0, D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2,
        D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0,
    };

    use super::super::{DxvaProfile, device_lost};

    #[test]
    fn profile_guids_match_the_sdk() {
        assert_eq!(
            DxvaProfile::Vp9Profile0.guid().0,
            D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0.to_u128()
        );
        assert_eq!(
            DxvaProfile::Vp9Profile2.guid().0,
            D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2.to_u128()
        );
        assert_eq!(
            DxvaProfile::Av1Profile0.guid().0,
            D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0.to_u128()
        );
    }

    #[test]
    fn lost_codes_match_the_sdk() {
        for hr in super::sys_lost_codes() {
            assert!(device_lost(hr), "{hr:#x}");
        }
    }
}
