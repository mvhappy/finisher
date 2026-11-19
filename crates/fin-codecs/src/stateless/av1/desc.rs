//! What the machine accepts of a sequence (Main profile, 8- or 10-bit 4:2:0, Decision 5) and
//! the neutral [`PictureDesc::Av1`] it hands the backend.

use cros_codecs::codec::av1::parser::{BitDepth, FrameHeaderObu, Profile, SequenceHeaderObu};
use fin_core::CoreError;
use serde_json::json;

use super::super::guard::corrupt;
use super::super::{CodecPicture, PictureDesc, SurfaceFormat, SurfaceId, ref_scalable};
use super::refs::RefMap;

/// `CODEC_UNAVAILABLE {reason}` for an AV1 stream the machine does not decode.
fn unavailable(reason: &str, message: &str, details: serde_json::Value) -> CoreError {
    let mut e = CoreError::new("CODEC_UNAVAILABLE", message.to_string());
    e.details = json!({ "reason": reason, "codec": "av1" });
    if let (Some(d), Some(more)) = (e.details.as_object_mut(), details.as_object()) {
        d.extend(more.clone());
    }
    e
}

/// Main profile only: High (4:4:4) and Professional (4:2:2, 12-bit) are `reason: profile`,
/// monochrome Main is `reason: chroma` (the surfaces are NV12/P010).
pub(super) fn check_sequence(seq: &SequenceHeaderObu) -> Result<SurfaceFormat, CoreError> {
    if seq.seq_profile != Profile::Profile0 {
        return Err(unavailable(
            "profile",
            "the stateless AV1 decoder takes the Main profile only",
            json!({ "profile": seq.seq_profile as u8 }),
        ));
    }
    if seq.color_config.mono_chrome {
        return Err(unavailable(
            "chroma",
            "the stateless AV1 decoder takes 4:2:0 colour only",
            json!({ "monochrome": true }),
        ));
    }
    Ok(match seq.bit_depth {
        BitDepth::Depth8 => SurfaceFormat::Nv12,
        // Main allows 8 and 10 bits; 12 is Professional only.
        _ => SurfaceFormat::P010,
    })
}

pub(super) fn bit_depth(seq: &SequenceHeaderObu) -> u8 {
    match seq.bit_depth {
        BitDepth::Depth8 => 8,
        BitDepth::Depth10 => 10,
        BitDepth::Depth12 => 12,
    }
}

/// The sequence's largest frame: the surfaces' size.
pub(super) fn max_size(seq: &SequenceHeaderObu) -> (u32, u32) {
    (
        u32::from(seq.max_frame_width_minus_1) + 1,
        u32::from(seq.max_frame_height_minus_1) + 1,
    )
}

/// A frame's decoded size: the upscaled width (superres) and the frame height, what its
/// reference slot keeps.
pub(super) fn coded(h: &FrameHeaderObu) -> (u32, u32) {
    (h.upscaled_width, h.frame_height)
}

/// A frame no larger than the sequence's largest (the frame size semantics:
/// `frame_width_minus_1 <= max_frame_width_minus_1`; the surfaces have that size), and an inter
/// frame's references within the scaling bound ([`ref_scalable`], against `FrameWidth` before
/// superres, AV1 7.11.3.3). `MEDIA_CORRUPT {check: frameSize | refSize}`.
pub(super) fn check_size(
    seq: &SequenceHeaderObu,
    h: &FrameHeaderObu,
    refs: &RefMap,
) -> Result<(), CoreError> {
    let (max, size) = (max_size(seq), coded(h));
    if size.0 > max.0 || size.1 > max.1 {
        let mut e = corrupt("frameSize");
        e.details["width"] = json!(size.0);
        e.details["height"] = json!(size.1);
        e.details["maxWidth"] = json!(max.0);
        e.details["maxHeight"] = json!(max.1);
        return Err(e);
    }
    if h.frame_is_intra {
        return Ok(());
    }
    let frame = (h.frame_width, h.frame_height);
    for &i in &h.ref_frame_idx {
        let Some(r) = refs.size(i.into()) else {
            continue;
        };
        if !ref_scalable(frame, r) {
            let mut e = corrupt("refSize");
            e.details["slot"] = json!(i);
            e.details["width"] = json!(frame.0);
            e.details["height"] = json!(frame.1);
            e.details["refWidth"] = json!(r.0);
            e.details["refHeight"] = json!(r.1);
            return Err(e);
        }
    }
    Ok(())
}

pub(super) fn picture<'a>(
    seq: &'a SequenceHeaderObu,
    h: &'a FrameHeaderObu,
    target: SurfaceId,
    refs: &RefMap,
) -> PictureDesc<'a> {
    PictureDesc {
        target,
        coded: coded(h),
        bit_depth: bit_depth(seq),
        codec: CodecPicture::Av1 {
            seq,
            frame: h,
            refs: refs.surfaces(),
            ref_sizes: refs.sizes(),
        },
    }
}
