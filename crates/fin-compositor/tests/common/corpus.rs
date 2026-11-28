//! A deterministic [`PictureProvider`] for eval-corpus projects (6D Task 3), so the reference
//! and the GPU can render any corpus project (Tasks 12, 15, 16 and 25). Each asset gets a
//! picture from its id and kind alone:
//!
//! - `media` and `matte`: `fin-media::testing`'s frame-id pattern (I420, BT.709, limited
//!   range) at the coded size the asset's video info gives, halved until it fits 320 px (else
//!   160 × 90), the frame chosen by
//!   `frame_at` at the layer's source time (the matte: at the mask's matte time, `MaskPlan.time`)
//!   on a CFR table at the asset's rate (else 30 fps);
//! - `image`, `svg`, `lottieTemplate`: a premultiplied RGBA gradient with an alpha ramp at the
//!   size the asset's image or Lottie info gives, halved likewise (else 48 × 32);
//! - `lut`: a 5³ identity LUT with a red tint (`r + 1/16`, clamped to 1); every value is exact
//!   in `f16`. A LUT that is not a `lut` asset is `LUT_INVALID {reason: missing}`;
//! - the matte: the pattern's luma (tight: the pattern's width is its stride), limited range;
//! - a blended media clip's pair (6D Decision 26): `frame_pair_at` on the same CFR table.
//!
//! Seeds are FNV-1a of the asset id, so the same project gives the same bytes on every
//! machine.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use fin_compositor::{
    FramePair, LayerIssue, Lut3d, MattePicture, Picture, PictureProvider, RgbaColour, RgbaPicture,
    SourceFrame,
};
use fin_core::eval::{Layer, MaskPlan};
use fin_core::{AssetKind, Project, Rational};
use fin_media::testing::{Yuv420, pattern};
use fin_media::{ColourTags, PixelFormat, Rotation, Size, frame_at, frame_pair_at};
use serde_json::json;

use super::pictures::{Raster, gradient};
use super::table;

/// What the provider knows of one asset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorpusAsset {
    pub kind: AssetKind,
    pub size: Size,
    pub rate: Rational,
}

/// The corpus provider.
#[derive(Debug, Default)]
pub struct Corpus {
    pub assets: BTreeMap<String, CorpusAsset>,
    frames: HashMap<(String, u32), Yuv420>,
    rasters: HashMap<String, Raster>,
    luts: HashMap<String, Arc<Lut3d>>,
}

/// FNV-1a (64-bit) of `s`.
pub fn seed(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn missing(asset: &str) -> LayerIssue {
    LayerIssue {
        code: "ORIGINALS_MISSING".into(),
        details: json!({ "asset": asset }),
    }
}

/// The corpus LUT: identity on a 5³ grid, red raised by 1/16 (clamped to 1).
pub fn tint_lut() -> Lut3d {
    let n = 5u32;
    let mut table = Vec::with_capacity((n * n * n) as usize);
    // Red varies fastest (`.cube` order).
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let v = |i: u32| i as f32 / (n - 1) as f32;
                table.push([(v(r) + 0.0625).min(1.0), v(g), v(b)]);
            }
        }
    }
    Lut3d {
        size: n,
        domain: [[0.0; 3], [1.0; 3]],
        table,
    }
}

/// `size` halved (rounding up) until it fits 320 px, at least 160 × 90 for patterns (the
/// frame-id code's room) and 16 × 16 for rasters.
fn small(size: Size, pattern: bool) -> Size {
    let (mut w, mut h) = (size.width.max(1), size.height.max(1));
    while w > 320 || h > 320 {
        w = w.div_ceil(2);
        h = h.div_ceil(2);
    }
    let (mw, mh) = if pattern { (160, 90) } else { (16, 16) };
    Size::new(w.max(mw), h.max(mh))
}

impl Corpus {
    pub fn new(project: &Project) -> Corpus {
        let assets = project
            .assets
            .iter()
            .map(|(id, a)| {
                let (size, rate) = match (a.kind, &a.video, &a.image, &a.lottie) {
                    (_, Some(v), _, _) => (Size::new(v.width, v.height), v.rate),
                    (_, _, Some(i), _) => (Size::new(i.width, i.height), Rational::from_int(30)),
                    (_, _, _, Some(l)) => (Size::new(l.width, l.height), l.rate),
                    (AssetKind::Media | AssetKind::Matte, ..) => {
                        (Size::new(160, 90), Rational::from_int(30))
                    }
                    _ => (Size::new(48, 32), Rational::from_int(30)),
                };
                let size = small(size, matches!(a.kind, AssetKind::Media | AssetKind::Matte));
                (
                    id.clone(),
                    CorpusAsset {
                        kind: a.kind,
                        size,
                        rate,
                    },
                )
            })
            .collect();
        Corpus {
            assets,
            ..Corpus::default()
        }
    }

    /// The frame-id pattern of `asset` at `time`.
    fn pattern(&mut self, asset: &str, time: Rational) -> Result<SourceFrame<'_>, LayerIssue> {
        let a = *self.assets.get(asset).ok_or_else(|| missing(asset))?;
        let index = frame_at(&table(a.rate), time).index as u32;
        self.ensure(asset, a, index);
        Ok(self.frame(asset, a, index))
    }

    fn ensure(&mut self, asset: &str, a: CorpusAsset, index: u32) {
        let (w, h) = (a.size.width, a.size.height);
        self.frames
            .entry((asset.to_string(), index))
            .or_insert_with(|| pattern(index, w, h, seed(asset)));
    }

    /// Frame `index` of `asset` ([`Corpus::ensure`]d).
    fn frame(&self, asset: &str, a: CorpusAsset, index: u32) -> SourceFrame<'_> {
        let (w, h) = (a.size.width, a.size.height);
        let p = &self.frames[&(asset.to_string(), index)];
        SourceFrame {
            format: PixelFormat::I420,
            size: a.size,
            planes: [&p.y, &p.u, &p.v],
            strides: [w as usize, w.div_ceil(2) as usize, w.div_ceil(2) as usize],
            colour: ColourTags::BT709.resolve_defaults(h),
            hdr: None,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            display: None,
        }
    }
}

impl PictureProvider for Corpus {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let asset = l
            .source
            .as_ref()
            .map(|s| s.asset.clone())
            .or_else(|| l.graphic.as_ref().map(|g| g.asset.clone()))
            .ok_or_else(|| missing(&l.item))?;
        let a = *self.assets.get(&asset).ok_or_else(|| missing(&asset))?;
        match a.kind {
            AssetKind::Media => {
                let time = l.source.as_ref().map_or(l.local, |s| s.time);
                self.pattern(&asset, time).map(Picture::Yuv)
            }
            AssetKind::Image | AssetKind::Svg | AssetKind::LottieTemplate => {
                let r = self.rasters.entry(asset.clone()).or_insert_with(|| {
                    gradient(a.size.width, a.size.height, (seed(&asset) % 1000) as u32)
                });
                Ok(Picture::Rgba(RgbaPicture {
                    size: r.size,
                    data: &r.data,
                    colour: RgbaColour::Rec709Encoded,
                    display: r.size,
                }))
            }
            _ => Err(missing(&asset)),
        }
    }

    /// A media clip's two frames around its source time (6D Decision 26) on the same CFR
    /// table; any other picture alone.
    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        let media = l.source.as_ref().and_then(|s| {
            let a = *self.assets.get(&s.asset)?;
            (a.kind == AssetKind::Media).then(|| (s.asset.clone(), s.time, s.range(), a))
        });
        let Some((asset, time, range, a)) = media else {
            return self.picture(l).map(FramePair::single);
        };
        let p = frame_pair_at(&table(a.rate), time, range);
        self.ensure(&asset, a, p.a as u32);
        self.ensure(&asset, a, p.b as u32);
        Ok(FramePair {
            a: Picture::Yuv(self.frame(&asset, a, p.a as u32)),
            b: Picture::Yuv(self.frame(&asset, a, p.b as u32)),
            w: p.weight(),
        })
    }

    fn matte(&mut self, l: &Layer, mask: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        let kind = self.assets.get(&mask.matte).map(|a| a.kind);
        if kind != Some(AssetKind::Matte) {
            return Err(LayerIssue {
                code: "MATTE_MISSING".into(),
                details: json!({ "item": l.item, "matte": mask.matte, "reason": "notAMatte" }),
            });
        }
        let f = self.pattern(&mask.matte, mask.time)?;
        Ok(Arc::new(MattePicture {
            size: f.size,
            luma: f.planes[0].to_vec(),
            range: f.colour.range,
        }))
    }

    fn lut(&mut self, asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        if self.assets.get(asset).map(|a| a.kind) != Some(AssetKind::Lut) {
            return Err(LayerIssue {
                code: "LUT_INVALID".into(),
                details: json!({ "reason": "missing" }),
            });
        }
        Ok(self
            .luts
            .entry(asset.to_string())
            .or_insert_with(|| Arc::new(tint_lut()))
            .clone())
    }
}

macro_rules! corpus {
    ($($name:literal),* $(,)?) => {
        [$(($name, include_str!(concat!("../../../fin-core/tests/eval_corpus/projects/", $name)))),*]
    };
}

/// The eval corpus, by file name (included, so the tests also run on WASI): `corpus_layers.rs`
/// renders it and checks it is the whole directory (`corpus_list_is_the_directory`), and the
/// `corpus_json` example exports it, so neither list can fall behind the other.
pub const PROJECTS: [(&str, &str); 25] = corpus![
    "01-bezier-transform.json",
    "02-bezier-crop-opacity.json",
    "03-bezier-mask.json",
    "04-bezier-color-adjust.json",
    "05-bezier-lut-blur.json",
    "06-graphic-slots.json",
    "07-colour-keyframes.json",
    "08-audio-params-keyed.json",
    "09-transition-linear.json",
    "10-transition-equal-power.json",
    "11-speed-half.json",
    "12-speed-three-halves.json",
    "13-speed-ntsc.json",
    "14-nested-two-deep.json",
    "15-adjustment-layer.json",
    "16-blend-stack.json",
    "17-captions.json",
    "18-audio-fades-crossfades.json",
    "19-audio-mute-solo-nested.json",
    "20-mixed-reel.json",
    "21-audio-effects.json",
    "22-caption-animation.json",
    "23-fit.json",
    "24-frame-blend.json",
    "25-mask-list.json",
];
