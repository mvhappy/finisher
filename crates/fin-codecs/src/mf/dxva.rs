//! The adapter's DXVA decoder profiles: the capability probe's hardware-decode answer for a
//! row without a fixture (plan 6B-1 Task 8).

use std::sync::{Mutex, PoisonError};

use fin_media::VideoCodec;
use fin_media::jobs::Profile;

use super::sys;

type Query = (VideoCodec, u8, Option<u64>);

/// The queries asked while the test hook logs them (`None`: not logging).
static LOG: Mutex<Option<Vec<Query>>> = Mutex::new(None);

fn record(codec: VideoCodec, bit_depth: u8, adapter: Option<u64>) {
    let mut log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(l) = log.as_mut() {
        l.push((codec, bit_depth, adapter));
    }
}

#[cfg(feature = "testing")]
pub(super) fn log(on: bool) -> Vec<Query> {
    let mut log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    let was = log.take().unwrap_or_default();
    if on {
        *log = Some(Vec::new());
    }
    was
}

/// Whether `adapter`'s GPU (else the default one) decodes `codec` at `profile` (and
/// `bit_depth`) in hardware through DXVA, which Microsoft's decoder MFTs use: the capability
/// probe's answer for a row it has no fixture to decode (plan 6B-1 Task 8).
pub fn hardware_decode(
    codec: VideoCodec,
    profile: Option<Profile>,
    bit_depth: u8,
    adapter: Option<u64>,
) -> bool {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0, D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
        D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10,
        D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2, D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0,
    };
    let ten = bit_depth > 8 || profile == Some(Profile::Main10);
    let guid = match (codec, ten) {
        (VideoCodec::H264, false) => D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
        (VideoCodec::Hevc, false) => D3D11_DECODER_PROFILE_HEVC_VLD_MAIN,
        (VideoCodec::Hevc, true) => D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10,
        (VideoCodec::Vp9, false) => D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0,
        (VideoCodec::Vp9, true) => D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2,
        (VideoCodec::Av1, _) => D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0,
        _ => return false,
    };
    record(codec, bit_depth, adapter);
    sys::dxva(adapter, &guid, ten).unwrap_or(false)
}
