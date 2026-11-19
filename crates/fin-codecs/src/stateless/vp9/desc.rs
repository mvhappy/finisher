//! What the VP9 machine decides about one frame before it decodes it: the surface format its
//! profile and bit depth need (profiles 0 and 2, 4:2:0; profiles 1 and 3 refused `chroma`,
//! 12-bit refused `bitDepth`), the keyframe test on a packet's first byte, the reference-size
//! rule for reference scaling, and the errors.

use fin_core::CoreError;
use serde_json::json;

use super::super::SurfaceFormat;
use super::super::guard::corrupt;
use cros_codecs::codec::vp9::parser::{BitDepth, Header, Profile};

/// The surfaces and bit depth `h` decodes into, or `CODEC_UNAVAILABLE {reason: chroma |
/// bitDepth}`.
pub(super) fn format(h: &Header) -> Result<(SurfaceFormat, u8), CoreError> {
    let profile = match h.profile {
        Profile::Profile0 => 0,
        Profile::Profile1 => 1,
        Profile::Profile2 => 2,
        Profile::Profile3 => 3,
    };
    // Profiles 1 and 3 are 4:4:4, 4:2:2 or 4:4:0 (and the parser's `subsampling_*` says so for
    // the frames that carry a colour config); only 4:2:0 surfaces exist (Decision 5).
    if profile % 2 == 1 || !(h.subsampling_x && h.subsampling_y) {
        let mut e = unavailable("chroma", "VP9 other than 4:2:0 is not decoded here");
        e.details["profile"] = json!(profile);
        return Err(e);
    }
    match h.bit_depth {
        BitDepth::Depth8 => Ok((SurfaceFormat::Nv12, 8)),
        BitDepth::Depth10 => Ok((SurfaceFormat::P010, 10)),
        BitDepth::Depth12 => {
            let mut e = unavailable("bitDepth", "12-bit VP9 is not decoded here");
            e.details["profile"] = json!(profile);
            e.details["bitDepth"] = json!(12);
            Err(e)
        }
    }
}

fn unavailable(reason: &str, message: &str) -> CoreError {
    CoreError::new("CODEC_UNAVAILABLE", message)
        .with_details(json!({ "reason": reason, "codec": "vp9" }))
}

/// `CODEC_UNAVAILABLE {reason: refScaling}`: an inter frame of another size than a reference it
/// uses, on a backend that cannot scale references.
pub(super) fn no_ref_scaling(size: (u32, u32), reference: (u32, u32)) -> CoreError {
    let mut e = unavailable(
        "refScaling",
        "the stream predicts from references of another size, which this decoder cannot scale",
    );
    e.details["width"] = json!(size.0);
    e.details["height"] = json!(size.1);
    e.details["refWidth"] = json!(reference.0);
    e.details["refHeight"] = json!(reference.1);
    e
}

/// The spec's bound on reference scaling (§7.2, `frame_size_with_refs`): a reference is at most
/// twice the frame and at most 16 times smaller, in each dimension.
pub(super) fn scalable(size: (u32, u32), reference: (u32, u32)) -> bool {
    let (w, h) = (u64::from(size.0), u64::from(size.1));
    let (rw, rh) = (u64::from(reference.0), u64::from(reference.1));
    2 * w >= rw && 2 * h >= rh && w <= 16 * rw && h <= 16 * rh
}

/// `MEDIA_CORRUPT {reason: bitstream, check: refSize}`: a reference outside [`scalable`].
pub(super) fn bad_ref_size() -> CoreError {
    corrupt("refSize")
}

/// `MEDIA_CORRUPT {reason: bitstream, check: header}`: the parser refused a frame header.
pub(super) fn parse_error(message: String) -> CoreError {
    let mut e = corrupt("header");
    e.details["parser"] = json!(message);
    e
}

/// `DECODE_FAILED {reason: missingReference}`: the frame needs a slot that holds no picture
/// (decoding started past a keyframe, or an earlier frame failed: libvpx's resync rule).
pub(super) fn missing_reference(slot: Option<usize>) -> CoreError {
    CoreError::new(
        "DECODE_FAILED",
        "the frame refers to a picture the decoder does not have",
    )
    .with_details(json!({ "reason": "missingReference", "slot": slot }))
}

/// The packet's first frame is a key frame (uncompressed header, §6.2: `frame_marker`,
/// `profile_low_bit`, `profile_high_bit`, `reserved_zero` for profile 3, `show_existing_frame`,
/// `frame_type` 0).
pub(super) fn starts_key(data: &[u8]) -> bool {
    let Some(&b) = data.first() else {
        return false;
    };
    if b >> 6 != 0b10 {
        return false;
    }
    let profile = (b >> 5 & 1) | (b >> 4 & 1) << 1;
    // The bit after the profile (and profile 3's reserved bit).
    let at = if profile == 3 { 2 } else { 3 };
    let show_existing = b >> at & 1;
    let frame_type = b >> (at - 1) & 1;
    show_existing == 0 && frame_type == 0
}
