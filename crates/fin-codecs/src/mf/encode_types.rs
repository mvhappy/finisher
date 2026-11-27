//! The media types of a Media Foundation H.264 encoder session and the pictures it takes
//! (plan 6B-1 Task 7): the H.264 output type (size, rate, mean bitrate, profile, an export's
//! level (6E Task 33), colour), the NV12 input type, and a picture as tight NV12 bytes.

use fin_media::jobs::Profile;
use fin_media::{Matrix, PixelFormat, Primaries, Range, Transfer};
use windows::Win32::Media::MediaFoundation::{
    MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_MPEG2_LEVEL, MF_MT_MPEG2_PROFILE, MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION,
    MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX, MFMediaType_Video,
    MFNominalRange_0_255, MFNominalRange_16_235, MFVideoFormat_H264, MFVideoFormat_NV12,
    MFVideoInterlace_Progressive, MFVideoPrimaries_BT709, MFVideoPrimaries_BT2020,
    MFVideoTransFunc_709, MFVideoTransFunc_2084, MFVideoTransFunc_HLG, MFVideoTransFunc_sRGB,
    MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_BT709, MFVideoTransferMatrix_BT2020_10,
};

use super::codecapi;
use super::sys::{Hr, MediaType, Mfplat};
use crate::config::EncoderConfig;
use crate::frame::RawFrame;

/// The output type: H.264 of `cfg`'s size, rate, bitrate, profile and colour, at `level`
/// (`level_idc`) when given (an export's), else the MFT's own. `colour: false` leaves the colour
/// attributes out: Microsoft's AVC DX12 encoder writes them into the stream's SPS but not into
/// the sequence header it gives before the first frame (measured), so the record would not be
/// the stream's; its colour is the container's (`colr`) alone.
pub(super) fn output_type(
    mf: &Mfplat,
    cfg: &EncoderConfig,
    level: Option<u8>,
    colour: bool,
) -> Result<MediaType, Hr> {
    let t = MediaType::new(mf)?;
    t.set_guid(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    t.set_guid(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
    let rate = (cfg.rate.num().max(1) as u32, cfg.rate.den().max(1) as u32);
    t.set_video(cfg.size.width, cfg.size.height, rate)?;
    t.set_u32(&MF_MT_AVG_BITRATE, codecapi::mean_bitrate(cfg))?;
    t.set_u32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    let profile = match cfg.profile {
        Some(Profile::Baseline) => 66,
        Some(Profile::Main) => 77,
        _ => 100,
    };
    t.set_u32(&MF_MT_MPEG2_PROFILE, profile)?;
    if let Some(l) = level {
        t.set_u32(&MF_MT_MPEG2_LEVEL, u32::from(l))?;
    }
    if !colour {
        return Ok(t);
    }
    let c = cfg.colour;
    let primaries = match c.primaries {
        Primaries::Bt709 => Some(MFVideoPrimaries_BT709.0),
        Primaries::Bt2020 => Some(MFVideoPrimaries_BT2020.0),
        _ => None,
    };
    let transfer = match c.transfer {
        Transfer::Bt709 => Some(MFVideoTransFunc_709.0),
        Transfer::Srgb => Some(MFVideoTransFunc_sRGB.0),
        Transfer::Pq => Some(MFVideoTransFunc_2084.0),
        Transfer::Hlg => Some(MFVideoTransFunc_HLG.0),
        _ => None,
    };
    let matrix = match c.matrix {
        Matrix::Bt709 => Some(MFVideoTransferMatrix_BT709.0),
        Matrix::Bt601 => Some(MFVideoTransferMatrix_BT601.0),
        Matrix::Bt2020Ncl => Some(MFVideoTransferMatrix_BT2020_10.0),
        _ => None,
    };
    for (key, v) in [
        (&MF_MT_VIDEO_PRIMARIES, primaries),
        (&MF_MT_TRANSFER_FUNCTION, transfer),
        (&MF_MT_YUV_MATRIX, matrix),
    ] {
        if let Some(v) = v {
            t.set_u32(key, v as u32)?;
        }
    }
    let range = match c.range {
        Range::Full => MFNominalRange_0_255.0,
        Range::Limited => MFNominalRange_16_235.0,
    };
    t.set_u32(&MF_MT_VIDEO_NOMINAL_RANGE, range as u32)?;
    Ok(t)
}

pub(super) fn input_type(mf: &Mfplat, cfg: &EncoderConfig) -> Result<MediaType, Hr> {
    let t = MediaType::new(mf)?;
    t.set_guid(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    t.set_guid(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
    let rate = (cfg.rate.num().max(1) as u32, cfg.rate.den().max(1) as u32);
    t.set_video(cfg.size.width, cfg.size.height, rate)?;
    t.set_u32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    t.set_u32(&MF_MT_DEFAULT_STRIDE, cfg.size.width)?;
    Ok(t)
}

/// A picture as tight NV12 bytes (I420 is interleaved; P010 is not H.264 8-bit's).
pub(super) fn nv12(f: &RawFrame, w: u32, h: u32) -> Option<Vec<u8>> {
    if (f.size.width, f.size.height) != (w, h) {
        return None;
    }
    let (w, h, cw, ch) = (
        w as usize,
        h as usize,
        w.div_ceil(2) as usize,
        h.div_ceil(2) as usize,
    );
    let mut out = Vec::with_capacity(w * h + 2 * cw * ch);
    for r in 0..h {
        out.extend_from_slice(f.planes[0].data.get(r * f.planes[0].stride..)?.get(..w)?);
    }
    match f.format {
        PixelFormat::Nv12 => {
            for r in 0..ch {
                out.extend_from_slice(
                    f.planes[1]
                        .data
                        .get(r * f.planes[1].stride..)?
                        .get(..2 * cw)?,
                );
            }
        }
        PixelFormat::I420 => {
            for r in 0..ch {
                let u = f.planes[1].data.get(r * f.planes[1].stride..)?.get(..cw)?;
                let v = f.planes[2].data.get(r * f.planes[2].stride..)?.get(..cw)?;
                out.extend(u.iter().zip(v).flat_map(|(&u, &v)| [u, v]));
            }
        }
        _ => return None,
    }
    Some(out)
}
