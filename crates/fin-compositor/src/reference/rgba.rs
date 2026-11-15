//! Ingest of a premultiplied RGBA8 picture (6D Decision 3, [`crate::picture`]): alpha-0 texels
//! are transparent black and colour is clamped to alpha (in code values); Rec.709 passes
//! through; Display P3 is un-premultiplied (alpha > 0 here), converted to Rec.709 by
//! `fin_media::colour` (the video path's matrix and compression) and re-premultiplied.

use fin_media::Primaries;
use fin_media::colour::convert::{convert_gamut, gamut_to_709};

use super::mipchain::Image;
use crate::accum::unpremultiply;
use crate::picture::{RgbaColour, RgbaPicture};

/// The raster as premultiplied R′G′B′A `f32`; `picture_readable` has checked its size.
pub(crate) fn ingest(pic: &RgbaPicture) -> Image {
    let (w, h) = (pic.size.width as usize, pic.size.height as usize);
    let gamut = match pic.colour {
        RgbaColour::Rec709Encoded => None,
        RgbaColour::DisplayP3Encoded => gamut_to_709(Primaries::DisplayP3),
    };
    let px = pic.data[..w * h * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|t| {
            if t[3] == 0 {
                return [0.0; 4];
            }
            let a = f32::from(t[3]) / 255.0;
            let c = [0, 1, 2].map(|k| f32::from(t[k].min(t[3])) / 255.0);
            match &gamut {
                None => [c[0], c[1], c[2], a],
                Some(g) => {
                    let s = convert_gamut(c.map(|v| unpremultiply(v, a)), g);
                    [s[0] * a, s[1] * a, s[2] * a, a]
                }
            }
        })
        .collect();
    Image {
        width: w,
        height: h,
        px,
    }
}
