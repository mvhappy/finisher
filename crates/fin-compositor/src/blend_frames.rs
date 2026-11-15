//! Frame blending (6D Decision 26, `frameBlend: blend` on a clip): the layer's two source
//! frames around its source time ([`FramePair`], from `fin_media::frame_pair_at` in the
//! provider) are each ingested like any picture, then mixed as `(1 − w)·A + w·B` on
//! display-encoded premultiplied values ([`mix`], the crossfade's `accum::mix_encoded`, so as
//! editors' frame blending does), and the mix is the layer's level 0: its mip levels, effects
//! and mask see one picture. This module is the one definition both compositors follow: which
//! layers ask for a pair ([`fetch`]), which pairs are mixed ([`settle`]), the weight's uniform
//! ([`uniforms`]) and what a mix costs ([`upload_bytes`], [`transient_bytes`]);
//! `reference/blend_frames.rs` and `blend_frames.wgsl` (`blend_frames/gpu.rs`) are its twins.
//!
//! **Memory** ([`crate::memory`]): the second frame's upload is held for the frame like the
//! first's; the mix's two ingested frames are a draw's intermediates (its output is level 0,
//! already in the draw's levels). Both are charged in the walk's bound through the same checked
//! path as every draw, so both compositors refuse the same blended layers.

#[cfg(not(target_os = "wasi"))]
pub(crate) mod gpu;

use fin_core::FrameBlend;
use fin_core::eval::{ItemKind, Layer};
use serde_json::Value;

use crate::accum::mix_encoded;
use crate::memory::{blend_bytes, upload_bytes as picture_upload};
use crate::picture::{FramePair, PictureProvider, picture_readable};
use crate::source::LayerIssue;

/// The mix of one premultiplied texel of frame `a` with frame `b` at `b`'s weight `w`:
/// `a + w·(b − a)` per component (the crossfade's display-encoded mix).
pub fn mix(a: [f32; 4], b: [f32; 4], w: f32) -> [f32; 4] {
    mix_encoded(a, b, w)
}

/// `blend_frames.wgsl`'s uniform block: the weight, padded to a `vec4f`.
pub(crate) fn uniforms(w: f32) -> [f32; 4] {
    [w, 0.0, 0.0, 0.0]
}

/// The layer's picture or pictures: a clip with `frame_blend: Blend` asks the provider for its
/// pair ([`PictureProvider::frame_pair`]); every other layer for its one picture.
pub(crate) fn fetch<'p>(
    l: &Layer,
    src: &'p mut dyn PictureProvider,
) -> Result<FramePair<'p>, LayerIssue> {
    if l.kind == ItemKind::Clip && l.frame_blend == FrameBlend::Blend {
        src.frame_pair(l)
    } else {
        src.picture(l).map(FramePair::single)
    }
}

/// The pair as the compositors draw it, or the details of `UNSUPPORTED_PIXEL_FORMAT` when a
/// picture it draws is unreadable. A pair whose weight is not in `(0, 1)` (0, NaN: `a`; 1 or
/// more: `b`) or whose frames differ in size, display size or rotation is one frame: the nearer
/// (`b` when `w > 1/2`, ties to the earlier as `frame_at` breaks them). Only `a` is read when
/// it is drawn alone.
pub(crate) fn settle(pair: FramePair<'_>) -> Result<FramePair<'_>, Value> {
    let w = pair.w;
    if w.is_nan() || w <= 0.0 {
        picture_readable(&pair.a)?;
        return Ok(FramePair::single(pair.a));
    }
    if w >= 1.0 {
        picture_readable(&pair.b)?;
        return Ok(FramePair::single(pair.b));
    }
    let (a, b) = (&pair.a, &pair.b);
    let same = a.size() == b.size() && a.display() == b.display() && a.rotation() == b.rotation();
    if !same {
        let nearer = if w > 0.5 { pair.b } else { pair.a };
        picture_readable(&nearer)?;
        return Ok(FramePair::single(nearer));
    }
    picture_readable(a)?;
    picture_readable(b)?;
    Ok(pair)
}

/// What a draw of `pair` uploads beyond its first frame and holds for the frame: the second
/// frame's planes when the two are mixed.
pub(crate) fn upload_bytes(pair: &FramePair) -> u64 {
    if pair.blends() {
        picture_upload(pair.b.size())
    } else {
        0
    }
}

/// What a draw of `pair` needs beyond its levels for the moment: the mix's two ingested frames
/// ([`blend_bytes`]).
pub(crate) fn transient_bytes(pair: &FramePair) -> u64 {
    if pair.blends() {
        blend_bytes(pair.a.size())
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::{Picture, RgbaColour, RgbaPicture};
    use fin_media::Size;

    fn raster(size: Size, data: &[u8]) -> Picture<'_> {
        Picture::Rgba(RgbaPicture {
            size,
            data,
            colour: RgbaColour::Rec709Encoded,
            display: size,
        })
    }

    /// `w = 0` is `a`, `w = 1` would be `b`, bit for bit; between, the crossfade's mix.
    #[test]
    fn mix_ends_are_exact() {
        let (a, b) = ([0.1, 0.2, 0.3, 0.4], [0.9, 0.7, 0.5, 1.0]);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, a, 0.37), a, "identical frames mix to themselves");
        assert_eq!(mix(a, b, 0.5), mix_encoded(a, b, 0.5));
    }

    /// Weights outside `(0, 1)` and mismatched frames settle to one frame; an unreadable
    /// frame that is drawn is reported, one that is not is not read.
    #[test]
    fn settle_rules() {
        let small = Size::new(2, 1);
        let (pa, pb) = ([1u8; 8], [2u8; 8]);
        let a = raster(small, &pa);
        let b = raster(small, &pb);
        let first = |p: &FramePair| match p.a {
            Picture::Rgba(r) => r.data[0],
            Picture::Yuv(_) => unreachable!(),
        };
        for (w, want, blends) in [
            (0.0, 1, false),
            (f32::NAN, 1, false),
            (-0.5, 1, false),
            (0.3, 1, true),
            (1.0, 2, false),
            (7.0, 2, false),
        ] {
            let s = settle(FramePair { a, b, w }).unwrap();
            assert_eq!((first(&s), s.blends()), (want, blends), "w {w}");
        }
        let other = [3u8; 16];
        let big = raster(Size::new(2, 2), &other);
        for (w, want) in [(0.25, 1), (0.5, 1), (0.75, 3)] {
            let s = settle(FramePair { a, b: big, w }).unwrap();
            assert_eq!((first(&s), s.blends()), (want, false), "w {w}");
        }
        let empty = raster(small, &[]);
        assert!(
            settle(FramePair {
                a,
                b: empty,
                w: 0.0
            })
            .is_ok()
        );
        assert!(
            settle(FramePair {
                a,
                b: empty,
                w: 0.5
            })
            .is_err()
        );
        assert!(
            settle(FramePair {
                a: empty,
                b,
                w: 0.0
            })
            .is_err()
        );
        let p = settle(FramePair { a, b, w: 0.5 }).unwrap();
        assert_eq!(upload_bytes(&p), picture_upload(small));
        assert_eq!(transient_bytes(&p), blend_bytes(small));
        let one = FramePair::single(a);
        assert_eq!((upload_bytes(&one), transient_bytes(&one)), (0, 0));
    }
}
