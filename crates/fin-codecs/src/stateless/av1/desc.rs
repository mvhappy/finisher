//! What the machine accepts of a sequence (Main profile, 8- or 10-bit 4:2:0, Decision 5) and
//! the neutral [`PictureDesc::Av1`] it hands the backend.

use cros_codecs::codec::av1::parser::{BitDepth, FrameHeaderObu, Profile, SequenceHeaderObu};
use fin_core::CoreError;
use serde_json::json;

use super::super::{CodecPicture, PictureDesc, SurfaceFormat, SurfaceId};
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
