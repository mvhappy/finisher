//! Frame blending in the reference (6D Decision 26, [`crate::blend_frames`]): each frame of the
//! pair ingested as any picture, then mixed texel by texel by [`crate::blend_frames::mix`] in a
//! fixed order; one frame alone is its ingest, untouched.

use super::mipchain::Image;
use super::{ingest, rgba};
use crate::blend_frames::mix;
use crate::picture::{FramePair, PartPicture, Picture};

/// A picture as premultiplied R′G′B′A at level 0.
pub(crate) fn ingest_picture(p: &Picture) -> Image {
    match p {
        Picture::Yuv(f) => ingest::ingest(f),
        Picture::Rgba(r) | Picture::Part(PartPicture { raster: r, .. }) => rgba::ingest(r),
        // The reference reads no GPU memory (`TexturePicture`): its provider gives it the bytes.
        #[cfg(not(target_os = "wasi"))]
        Picture::Texture(_) => {
            panic!("the CPU reference cannot read a texture picture: give it the picture's bytes")
        }
    }
}

/// The pair's level 0: `a`, or `a` and `b` mixed by `w` (settled: same size).
pub(crate) fn level0(pair: &FramePair) -> Image {
    let mut a = ingest_picture(&pair.a);
    if !pair.blends() {
        return a;
    }
    let b = ingest_picture(&pair.b);
    debug_assert_eq!((a.width, a.height), (b.width, b.height), "a settled pair");
    for (pa, pb) in a.px.iter_mut().zip(&b.px) {
        *pa = mix(*pa, *pb, pair.w);
    }
    a
}
