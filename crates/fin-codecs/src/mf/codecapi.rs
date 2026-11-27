//! An encoder MFT's `ICodecAPI` properties from the encoder configuration (plan 6B-1 Task 7):
//! GOP size, no B-frames (but in test fixtures), the rate control mode and its value (an
//! export's VBR peak-constrained within its level, 6E Task 33: [`ExportLimits`]), and forced
//! keyframes. One of the two files that may name `CODECAPI_AVEnc*`
//! (`check-encoder-call-sites`).

use fin_core::CoreError;
use fin_media::VideoCodec;
use fin_media::backend::EncodePurpose;
use fin_media::export::fit;
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonBufferSize, CODECAPI_AVEncCommonMaxBitRate,
    CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonQuality,
    CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVDefaultBPictureCount,
    CODECAPI_AVEncMPVGOPSize, CODECAPI_AVEncVideoEncodeQP, CODECAPI_AVEncVideoForceKeyFrame,
    CODECAPI_AVEncVideoMaxQP, eAVEncCommonRateControlMode_PeakConstrainedVBR,
    eAVEncCommonRateControlMode_Quality, eAVEncCommonRateControlMode_UnconstrainedVBR,
};

use super::sys::{CodecApi, Hr};
use crate::config::{EncoderConfig, RateControl};

/// An export's H.264 level and peak (6E Task 33, Task 3's note on MaxBR): the level the export
/// derives (`fit::h264_level` of its size, rate and bitrate) and the peak it may reach
/// (`fit::h264_peak`: 1.5 × the average, never past the level's MaxBR).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExportLimits {
    /// `level_idc` (Media Foundation's `eAVEncH264VLevel` values are the same numbers).
    pub(crate) level: u8,
    /// Bit/s, the rate and the buffer (one second of it) the session is constrained to.
    pub(crate) peak: u32,
}

/// The limits of an export's or a QA render's VBR H.264; `None` for anything else (proxies
/// keep the MFT's own level and unconstrained VBR). A size, rate and bitrate no level admits is
/// `ENCODE_FAILED {reason: level}` (the preflight refuses it first).
pub(crate) fn export_limits(cfg: &EncoderConfig) -> Result<Option<ExportLimits>, CoreError> {
    let export = matches!(cfg.purpose, EncodePurpose::Export | EncodePurpose::QaRender);
    let (RateControl::Vbr { bps }, VideoCodec::H264, true) = (cfg.rc, cfg.codec, export) else {
        return Ok(None);
    };
    let level = fit::h264_level(cfg.size, cfg.rate, bps).map_err(|_| {
        CoreError::new(
            "ENCODE_FAILED",
            "Media Foundation names no H.264 level for this size, rate and bitrate",
        )
        .with_details(serde_json::json!({ "reason": "level", "level": null }))
    })?;
    let peak = u32::try_from(fit::h264_peak(level, bps)).unwrap_or(u32::MAX);
    Ok(Some(ExportLimits {
        level: level.idc,
        peak,
    }))
}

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
/// (`b_frames`: 2 between references, test fixtures only; else none), the rate control: VBR
/// unconstrained, or peak-constrained at `limits.peak` with a buffer of one second of it (an
/// export's: within the level's MaxBR and MaxCPB, which is at least MaxBR at every level).
pub(crate) fn configure(
    api: &CodecApi,
    cfg: &EncoderConfig,
    limits: Option<ExportLimits>,
) -> Result<(), Refused> {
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
            let m = match limits {
                Some(_) => eAVEncCommonRateControlMode_PeakConstrainedVBR,
                None => eAVEncCommonRateControlMode_UnconstrainedVBR,
            };
            set("rateControl", mode(m.0))?;
            set(
                "meanBitRate",
                api.set_u32(&CODECAPI_AVEncCommonMeanBitRate, bps),
            )?;
            if let Some(l) = limits {
                set(
                    "maxBitRate",
                    api.set_u32(&CODECAPI_AVEncCommonMaxBitRate, l.peak),
                )?;
                set(
                    "bufferSize",
                    api.set_u32(&CODECAPI_AVEncCommonBufferSize, l.peak),
                )?;
                // The whole quantiser range, so the rate control can reach the peak on any
                // content (H.264's top QP is 51).
                if api.supports(&CODECAPI_AVEncVideoMaxQP) {
                    set("maxQp", api.set_u32(&CODECAPI_AVEncVideoMaxQP, 51))?;
                }
            }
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

    use fin_core::Rational;
    use fin_media::{ColourTags, Size};

    use crate::config::Gop;

    fn cfg(size: Size, rc: RateControl, purpose: EncodePurpose) -> EncoderConfig {
        EncoderConfig {
            codec: VideoCodec::H264,
            profile: None,
            size,
            rate: Rational::from_int(30),
            gop: Gop {
                key_every_frames: 30,
                closed: true,
                intra_only: false,
                b_frames: false,
            },
            rc,
            purpose,
            adapter: None,
            preset: None,
            threads: 1,
            colour: ColourTags::BT709,
        }
    }

    /// 6E Task 33: an export's and a QA render's VBR H.264 take the derived level and the peak
    /// (High 4.0 and 18 Mb/s for the social template's 1080 × 1920 at 30 fps and 12 Mb/s; 5.1
    /// and 67.5 Mb/s for 2160p at 45 Mb/s); a proxy, a matte and a quality mode take none; no
    /// level is a typed refusal.
    #[test]
    fn export_limits_from_the_level() {
        let vbr = |bps| RateControl::Vbr { bps };
        let social = Size::new(1080, 1920);
        let l = |size, rc, p| export_limits(&cfg(size, rc, p)).unwrap();
        let want = Some(ExportLimits {
            level: 40,
            peak: 18_000_000,
        });
        assert_eq!(l(social, vbr(12_000_000), EncodePurpose::Export), want);
        assert_eq!(l(social, vbr(12_000_000), EncodePurpose::QaRender), want);
        let uhd = Size::new(3840, 2160);
        assert_eq!(
            l(uhd, vbr(45_000_000), EncodePurpose::Export),
            Some(ExportLimits {
                level: 51,
                peak: 67_500_000,
            })
        );
        for p in [
            EncodePurpose::Proxy,
            EncodePurpose::Matte,
            EncodePurpose::Qualify,
        ] {
            assert_eq!(l(social, vbr(12_000_000), p), None, "{p:?}");
        }
        assert_eq!(l(social, RateControl::Crf(30), EncodePurpose::Export), None);
        let huge = Size::new(8192, 8192);
        let e = export_limits(&cfg(huge, vbr(12_000_000), EncodePurpose::Export)).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("ENCODE_FAILED", &"level".into())
        );
    }

    #[test]
    fn crf_maps_onto_the_quality_scale() {
        assert_eq!((quality(0), quality(63), quality(200)), (100, 0, 0));
        assert!(quality(20) > quality(38) && quality(38) > quality(45));
        assert_eq!(quality(38), 39);
    }
}
