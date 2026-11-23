//! The texture-array pool's D3D11 side (6B-2 Decision 8 as revised): one `ID3D11Texture2D`
//! array (NV12 or P010, `D3D11_BIND_DECODER`) per allocation, one slice per surface, a
//! decoder output view per slice. The stateless core's pool decides how many surfaces and when
//! to reallocate (no reallocation on a size decrease; no extra surface for AV1 film grain);
//! this checks the bounds again before anything is made, sizes the array for the decoder and
//! replaces the old array.

use fin_core::CoreError;
use fin_media::VideoCodec;
use serde_json::json;

use super::caps::DxvaProfile;
use crate::stateless::{MAX_SURFACES, MAX_SURFACES_LARGE, SurfaceFormat};

/// At or below this many pixels a decoder takes [`MAX_SURFACES`], above it
/// [`MAX_SURFACES_LARGE`] (4096 × 2304, as the stateless pool).
const LARGE_PIXELS: u64 = 4096 * 2304;

/// One texture array to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrayPlan {
    pub profile: DxvaProfile,
    pub format: SurfaceFormat,
    /// The array's size: the pictures' size aligned for the decoder ([`alignment`]).
    pub width: u32,
    pub height: u32,
    /// Slices (surfaces).
    pub count: usize,
    /// The coded picture size the decoder is made for.
    pub visible: (u32, u32),
}

/// Texture alignment per codec: AV1 surfaces 128-aligned, VP9 16 (as FFmpeg's DXVA code
/// aligns them, so every coding tool's writes stay inside the surface).
pub fn alignment(codec: VideoCodec) -> u32 {
    match codec {
        VideoCodec::Av1 => 128,
        _ => 16,
    }
}

/// The most surfaces a decoder of `size` takes.
pub fn max_surfaces(size: (u32, u32)) -> usize {
    if u64::from(size.0) * u64::from(size.1) > LARGE_PIXELS {
        MAX_SURFACES_LARGE
    } else {
        MAX_SURFACES
    }
}

/// The array for `count` surfaces of `format` at `size`, or `MEDIA_LIMIT {limit: surfaces}`
/// past the bound (checked before anything is made).
pub fn plan(
    profile: DxvaProfile,
    format: SurfaceFormat,
    size: (u32, u32),
    count: usize,
) -> Result<ArrayPlan, CoreError> {
    let max = max_surfaces(size);
    if count > max || count == 0 {
        return Err(CoreError::new(
            "MEDIA_LIMIT",
            "the stream needs more decoder surfaces than allowed",
        )
        .with_details(json!({
            "limit": "surfaces", "count": count, "max": max,
            "width": size.0, "height": size.1, "backend": "d3d11va",
        })));
    }
    let a = alignment(profile.codec());
    let up = |v: u32| v.div_ceil(a).saturating_mul(a);
    Ok(ArrayPlan {
        profile,
        format,
        width: up(size.0),
        height: up(size.1),
        count,
        visible: size,
    })
}
