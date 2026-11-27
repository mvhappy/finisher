//! A layer's picture (6D Decision 3): decoded video (`Yuv`, 6A's [`SourceFrame`]) or a
//! premultiplied RGBA8 raster (`Rgba`: images, SVG and Lottie frames, made once per layer and
//! handed to both compositors as inputs), or a raster covering part of its base box (`Part`:
//! a caption's block, placed at its origin in a base box that is the frame, and its word
//! quads, 6D Task 20), or a picture already on the GPU (`Texture`, 6F Task 9: a `VideoFrame`
//! copied by `copyExternalImageToTexture`, a Lottie frame written by `writeTexture`; the GPU
//! compositor only). Nested groups are not pictures a provider returns: the compositors make
//! them internally.
//!
//! Ingest of `Rgba` (both compositors): a texel whose alpha is 0 is transparent black, colour
//! above alpha (not valid premultiplied data) is clamped to alpha; Rec.709 pictures pass
//! through as they are, Display P3 ones are un-premultiplied (alpha > 0 here, so no division by
//! 0), converted to Rec.709 by `fin_media::colour` (the video path's matrix and edge-only
//! compression, spec §10.1) and re-premultiplied.

use std::sync::Arc;

use fin_core::eval::{ItemKind, Layer, MaskLayerPlan, MaskPlan, MaskSourcePlan};
use fin_core::{BlendMode, Resolution};
use fin_media::{Rotation, Size, display_size};
use serde_json::{Value, json};

use crate::geometry::RectF64;
use crate::source::{LayerIssue, SourceFrame, SourceProvider, readable};
use crate::stages::{Lut3d, MattePicture};

/// How an `Rgba` picture's colour is encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RgbaColour {
    /// Display-encoded Rec.709 (and sRGB, treated as Rec.709 as video is): the working space.
    Rec709Encoded,
    /// Display-encoded Display P3: converted to Rec.709 at ingest.
    DisplayP3Encoded,
}

/// A premultiplied RGBA8 raster, row-major, tight (`4 × width` bytes a row), in display
/// orientation.
#[derive(Debug, Clone, Copy)]
pub struct RgbaPicture<'a> {
    pub size: Size,
    /// Premultiplied RGBA8.
    pub data: &'a [u8],
    pub colour: RgbaColour,
    /// The size the base box is fitted from: `size`, except for SVG and Lottie rasters, whose
    /// display is the asset's intrinsic size.
    pub display: Size,
}

/// A raster covering part of its base box (6D Task 20: a caption's block or one of its word
/// quads): `raster.display` is the whole box's display size (a caption's: its frame, so the
/// base box is the frame itself), `rect` where the raster lies in it, in display px. The layer
/// is placed as if its picture were the whole box (its anchor, crop and transform are the
/// box's), and only `rect` of it is drawn.
#[derive(Debug, Clone, Copy)]
pub struct PartPicture<'a> {
    pub raster: RgbaPicture<'a>,
    pub rect: RectF64,
}

/// An RGBA8 picture already on the GPU (6F Decisions 4, 19): an `rgba8unorm` texture of `size`
/// with `TEXTURE_BINDING`, in display orientation, ingested as an [`RgbaPicture`] is, without the
/// upload. `premultiplied: false` (a Lottie frame's straight alpha) is premultiplied in the
/// shader, in float, where native premultiplies to 8 bits (`round(c·a/255)`): the two differ by
/// at most 0.5/255 a channel, inside T1. The CPU reference reads no GPU memory: give it the
/// picture's bytes as an `Rgba` picture.
#[cfg(not(target_os = "wasi"))]
#[derive(Debug, Clone, Copy)]
pub struct TexturePicture<'a> {
    pub texture: &'a wgpu::Texture,
    pub size: Size,
    /// The size the base box is fitted from (as [`RgbaPicture::display`]).
    pub display: Size,
    pub colour: RgbaColour,
    /// Whether the colour is premultiplied by alpha (an opaque frame's is either way).
    pub premultiplied: bool,
}

/// A layer's picture.
#[derive(Debug, Clone, Copy)]
pub enum Picture<'a> {
    Yuv(SourceFrame<'a>),
    Rgba(RgbaPicture<'a>),
    Part(PartPicture<'a>),
    #[cfg(not(target_os = "wasi"))]
    Texture(TexturePicture<'a>),
}

impl Picture<'_> {
    /// The picture's texel size (coded orientation for video).
    pub fn size(&self) -> Size {
        match self {
            Picture::Yuv(f) => f.size,
            Picture::Rgba(r) | Picture::Part(PartPicture { raster: r, .. }) => r.size,
            #[cfg(not(target_os = "wasi"))]
            Picture::Texture(t) => t.size,
        }
    }

    /// Where a `Part` picture lies in its base box (display px).
    pub fn part(&self) -> Option<RectF64> {
        match self {
            Picture::Part(p) => Some(p.rect),
            _ => None,
        }
    }

    /// The size the base box is fitted from (rotation and pixel aspect applied): a frame's
    /// own `display` when it carries one (a proxy: its original's), so every `fit` and crop
    /// lands the same from a proxy as from the original; [`size`](Self::size) is what is
    /// sampled.
    pub fn display(&self) -> Size {
        match self {
            Picture::Yuv(f) => f
                .display
                .unwrap_or_else(|| display_size(f.size, f.rotation, f.pixel_aspect)),
            Picture::Rgba(r) | Picture::Part(PartPicture { raster: r, .. }) => r.display,
            #[cfg(not(target_os = "wasi"))]
            Picture::Texture(t) => t.display,
        }
    }

    /// The display rotation the layer matrix applies (rasters are display-oriented).
    pub fn rotation(&self) -> Rotation {
        match self {
            Picture::Yuv(f) => f.rotation,
            _ => Rotation::R0,
        }
    }
}

/// A clip's two source frames around its source time and `b`'s weight `w` (6D Decision 26,
/// `frameBlend: blend`): the compositors mix them as `(1 − w)·a + w·b` on display-encoded
/// premultiplied values after ingest, before the stage chain. `w = 0` is `a` alone, bit for bit
/// ([`FramePair::single`]). Two frames of different sizes, display sizes or rotations are not
/// mixed: the nearer one is drawn (`b` when `w > 1/2`, `frame_at`'s tie rule).
#[derive(Debug, Clone, Copy)]
pub struct FramePair<'a> {
    pub a: Picture<'a>,
    pub b: Picture<'a>,
    /// `b`'s weight, in `[0, 1)` (`fin_media::FramePairAt::weight`).
    pub w: f32,
}

impl<'a> FramePair<'a> {
    /// One picture, unblended (`w = 0`).
    pub fn single(p: Picture<'a>) -> FramePair<'a> {
        FramePair { a: p, b: p, w: 0.0 }
    }

    /// Whether the two frames are mixed (`w > 0`; [`crate::blend_frames::settle`] leaves no
    /// other pair with a weight).
    pub fn blends(&self) -> bool {
        self.w > 0.0
    }
}

/// Gives each drawable layer its picture: clip layers their decoded source frame at the source
/// time (the nearest frame), image layers (and, as 6D grows, graphic and caption layers) their
/// raster.
pub trait PictureProvider {
    fn picture(&mut self, layer: &Layer) -> Result<Picture<'_>, LayerIssue>;

    /// The two frames around a clip's source time (6D Decision 26), asked instead of
    /// [`picture`](Self::picture) for a clip layer whose `frame_blend` is `Blend`. The default
    /// answers the nearest frame alone (`w = 0`), so a provider without blending draws such a
    /// clip as if unblended.
    fn frame_pair(&mut self, layer: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        self.picture(layer).map(FramePair::single)
    }

    /// The matte of `layer`'s `mask` at the matte time (`MaskPlan.time`, 6D Decision 9;
    /// `MATTE_MISSING {item, matte}` when there is none), as owned data: it is fetched before
    /// the layer's picture and held beside it. Asked once for every masked layer that is drawn
    /// (an adjustment layer's too). A provider without mattes (6A's) keeps the default,
    /// `LAYER_UNAVAILABLE {reason: notYet}`: the layer draws unmasked, its mask reported.
    fn matte(&mut self, _layer: &Layer, _mask: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        Err(not_yet())
    }

    /// The matte of `layer`'s mask list entry `entry` (a `matte` source, at its matte time; arch
    /// D47), as [`matte`](Self::matte) gives the legacy mask's. The default asks
    /// [`matte`](Self::matte) for the same asset and time, the entry's id added to its issue's
    /// details as `mask`.
    fn mask_matte(
        &mut self,
        layer: &Layer,
        entry: &MaskLayerPlan,
    ) -> Result<Arc<MattePicture>, LayerIssue> {
        let MaskSourcePlan::Matte { matte, time } = &entry.source else {
            return Err(not_yet());
        };
        let plan = MaskPlan {
            matte: matte.clone(),
            feather: entry.feather,
            choke: entry.choke,
            invert: entry.invert,
            time: *time,
        };
        self.matte(layer, &plan).map_err(|mut e| {
            if e.details.is_object() {
                e.details["mask"] = json!(entry.id);
            }
            e
        })
    }

    /// The parsed `.cube` table of the `lut` asset `asset` (6D Decision 7; `LUT_INVALID`). No
    /// stage reads one before `lut` renders: `LAYER_UNAVAILABLE {reason: notYet}`.
    fn lut(&mut self, _asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        Err(not_yet())
    }

    /// Caption layer `layer`'s word quads (6D Task 20), asked after its picture is drawn: the
    /// `index`-th, `None` past the last (the default: none). Each is drawn like the picture,
    /// with the layer's placement, opacity, blend and stages, over it. A provider gives quads
    /// only to layers for which drawing them one over another is the same as drawing them as
    /// one picture ([`caption_quads`]); for others it draws scaled words into the picture.
    fn quad(&mut self, _layer: &Layer, _index: usize) -> Option<Picture<'_>> {
        None
    }

    /// The layers that follow are drawn in a frame of `frame` (timeline) resolution at `out`
    /// pixels: a nested group's timeline and target (6D Decision 11) on entering it, the
    /// parent's again after its last child.
    fn nest(&mut self, _frame: Resolution, _out: Size) {}

    /// What the picture of `layer` it last gave leaves out (an SVG's text in a family the
    /// project does not pin: `FONT_UNPINNED`), asked once the layer is drawn: each is reported
    /// as a part skip of the drawn layer (`drawn: true`). The default: nothing.
    fn notes(&mut self, _layer: &Layer) -> Vec<LayerIssue> {
        Vec::new()
    }
}

/// Whether caption layer `l` may take word quads ([`PictureProvider::quad`]): drawn one over
/// another, the picture and its quads must composite as one picture would, which holds for
/// `normal` blending at full opacity without effects or a mask (source-over is associative on
/// premultiplied colour); under any other blend, opacity, effect or mask (a mask list's
/// included, arch D47) the quads would each be blended, faded or processed apart, so the
/// provider draws scaled words into the picture.
pub fn caption_quads(l: &Layer) -> bool {
    l.blend == BlendMode::Normal
        && l.opacity >= 1.0
        && l.effects.is_empty()
        && l.mask.is_none()
        && l.masks.is_empty()
}

/// `LAYER_UNAVAILABLE {reason: notYet}`: a kind this build does not draw yet.
pub(crate) fn not_yet() -> LayerIssue {
    LayerIssue {
        code: "LAYER_UNAVAILABLE".into(),
        details: json!({ "reason": "notYet" }),
    }
}

/// 6A's providers keep working: a [`SourceProvider`] gives clip layers their frames and has no
/// picture for any other kind (`LAYER_UNAVAILABLE {reason: notYet}`).
impl<T: SourceProvider + ?Sized> PictureProvider for T {
    fn picture(&mut self, layer: &Layer) -> Result<Picture<'_>, LayerIssue> {
        if layer.kind != ItemKind::Clip {
            return Err(not_yet());
        }
        self.frame(layer).map(Picture::Yuv)
    }
}

/// The byte length of a tight RGBA8 raster of `size` (`4 × width × height`, in `usize`), or
/// `None` when it does not fit.
pub(crate) fn rgba_len(size: Size) -> Option<usize> {
    (size.width as usize)
        .checked_mul(size.height as usize)
        .and_then(|n| n.checked_mul(4))
}

/// Whether a compositor can read `pic` (see [`readable`] for video; a raster must be non-empty
/// and hold `4 × width × height` bytes). Otherwise the details of `UNSUPPORTED_PIXEL_FORMAT`.
pub(crate) fn picture_readable(pic: &Picture) -> Result<(), Value> {
    if let Picture::Part(p) = pic {
        let r = p.rect;
        let finite = [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite());
        if !finite || r.width <= 0.0 || r.height <= 0.0 {
            return Err(json!({ "format": "rgba8", "reason": "the part's rectangle is empty" }));
        }
    }
    match pic {
        Picture::Yuv(f) => readable(f),
        Picture::Rgba(r) | Picture::Part(PartPicture { raster: r, .. }) => {
            let bytes = rgba_len(r.size);
            if r.size.width == 0 || r.size.height == 0 || bytes.is_none_or(|n| r.data.len() < n) {
                return Err(json!({
                    "format": "rgba8",
                    "reason": "the raster is empty or smaller than its size"
                }));
            }
            if r.display.width == 0 || r.display.height == 0 {
                return Err(json!({ "format": "rgba8", "reason": "the display size is empty" }));
            }
            Ok(())
        }
        #[cfg(not(target_os = "wasi"))]
        Picture::Texture(t) => texture_readable(t),
    }
}

/// A texture picture is an `rgba8unorm` 2D texture of its `size` that can be sampled, and its
/// display size is not empty.
#[cfg(not(target_os = "wasi"))]
fn texture_readable(t: &TexturePicture) -> Result<(), Value> {
    let x = t.texture;
    let reason = if t.size.width == 0 || t.size.height == 0 {
        Some("the texture is empty")
    } else if (x.width(), x.height()) != (t.size.width, t.size.height) {
        Some("the texture is not of the picture's size")
    } else if x.format() != wgpu::TextureFormat::Rgba8Unorm
        || x.dimension() != wgpu::TextureDimension::D2
    {
        Some("the texture is not a 2D rgba8unorm texture")
    } else if !x.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING) {
        Some("the texture cannot be sampled (no TEXTURE_BINDING)")
    } else if t.display.width == 0 || t.display.height == 0 {
        Some("the display size is empty")
    } else {
        None
    };
    reason.map_or(Ok(()), |r| Err(json!({ "format": "texture", "reason": r })))
}

#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::*;

    /// A raster's byte length is computed in `usize`, checked: a size whose `4 × w × h`
    /// overflows `u32` is not truncated.
    #[test]
    fn rgba_len_does_not_wrap() {
        assert_eq!(rgba_len(Size::new(3, 2)), Some(24));
        assert_eq!(rgba_len(Size::new(0, 5)), Some(0));
        // 4 × 32768 × 32768 = 2^32: 0 in `u32`.
        assert_eq!(rgba_len(Size::new(32768, 32768)), Some(1 << 32));
        assert_eq!(
            rgba_len(Size::new(u32::MAX, u32::MAX)),
            (u32::MAX as usize)
                .checked_mul(u32::MAX as usize)
                .and_then(|n| n.checked_mul(4))
        );
    }
}
