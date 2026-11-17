//! An encoder MFT's `ICodecAPI` properties from the encoder configuration (plan 6B-1 Task 7):
//! GOP size, no B-frames (but in test fixtures), the rate control mode and its value, and
//! forced keyframes. One of the two files that may name `CODECAPI_AVEnc*`
//! (`check-encoder-call-sites`).

use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonQuality,
    CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVDefaultBPictureCount,
    CODECAPI_AVEncMPVGOPSize, CODECAPI_AVEncVideoEncodeQP, CODECAPI_AVEncVideoForceKeyFrame,
    eAVEncCommonRateControlMode_Quality, eAVEncCommonRateControlMode_UnconstrainedVBR,
};

use super::sys::{CodecApi, Hr};
use crate::config::{EncoderConfig, RateControl};

/// A property the encoder refused: which one (its short name) and the `HRESULT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refused {
    pub(crate) property: &'static str,
    pub(crate) hr: Hr,
}

fn set(property: &'static str, r: Result<(), Hr>) -> Result<(), Refused> {
    r.map_err(|hr| Refused { property, hr })
}

/// `Crf(q)` (SVT-AV1's 0…63, 0 best) on the encoders' 0…100 quality scale (100 best).
pub(crate) fn quality(q: u8) -> u32 {
    100 - (u32::from(q.min(63)) * 100).div_ceil(63)
}

/// The mean bitrate a session is opened with: `Vbr`'s, else a ceiling the quality modes keep
/// under (the output type wants one).
pub(crate) fn mean_bitrate(cfg: &EncoderConfig) -> u32 {
    match cfg.rc {
        RateControl::Vbr { bps } => bps,
        _ => {
            let pixels = u64::from(cfg.size.width) * u64::from(cfg.size.height);
            (pixels * 8).clamp(1_000_000, 100_000_000) as u32
        }
    }
}

/// Applies `cfg` before the media types are set: the GOP (`interval` frames), B-frames
/// (`b_frames`: 2 between references, test fixtures only; else none), the rate control.
pub(crate) fn configure(api: &CodecApi, cfg: &EncoderConfig) -> Result<(), Refused> {
    set(
        "gopSize",
        api.set_u32(&CODECAPI_AVEncMPVGOPSize, cfg.gop.interval()),
    )?;
    let b = if cfg.gop.b_frames { 2 } else { 0 };
    // An encoder that has no B-frames at all may not know the property; it makes none anyway.
    if b > 0 || api.supports(&CODECAPI_AVEncMPVDefaultBPictureCount) {
        set(
            "bFrames",
            api.set_u32(&CODECAPI_AVEncMPVDefaultBPictureCount, b),
        )?;
    }
    let mode = |m: i32| api.set_u32(&CODECAPI_AVEncCommonRateControlMode, m as u32);
    match cfg.rc {
        RateControl::Vbr { bps } => {
            set(
                "rateControl",
                mode(eAVEncCommonRateControlMode_UnconstrainedVBR.0),
            )?;
            set(
                "meanBitRate",
                api.set_u32(&CODECAPI_AVEncCommonMeanBitRate, bps),
            )?;
        }
        RateControl::Crf(q) => {
            set("rateControl", mode(eAVEncCommonRateControlMode_Quality.0))?;
            set(
                "quality",
                api.set_u32(&CODECAPI_AVEncCommonQuality, quality(q)),
            )?;
        }
        RateControl::Cqp(q) => {
            set("rateControl", mode(eAVEncCommonRateControlMode_Quality.0))?;
            // One QP for every picture (`AVEncVideoEncodeQP` is a plain QP; the packed form is
            // `AVEncVideoEncodeFrameTypeQP`'s).
            let qp = u64::from(q.min(51));
            set("qp", api.set_u64(&CODECAPI_AVEncVideoEncodeQP, qp))?;
        }
    }
    Ok(())
}

/// Asks for the next picture to be a keyframe.
pub(crate) fn force_key(api: &CodecApi) -> Result<(), Refused> {
    set(
        "forceKeyFrame",
        api.set_u32(&CODECAPI_AVEncVideoForceKeyFrame, 1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crf_maps_onto_the_quality_scale() {
        assert_eq!((quality(0), quality(63), quality(200)), (100, 0, 0));
        assert!(quality(20) > quality(38) && quality(38) > quality(45));
        assert_eq!(quality(38), 39);
    }
}
