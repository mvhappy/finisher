//! Stage-chain cases (6D Task 3) both compositors' tests render: the no-op stage on every
//! layer, layers at every kind of sampling level (down to `ℓ` clamped at 1 × 1), the stage
//! inputs (a LUT and a matte) and passes of other sizes.

use std::collections::BTreeMap;
use std::sync::Arc;

use fin_compositor::stages::testing::{IDENTITY, INPUTS};
use fin_compositor::{FramePair, LayerIssue, Lut3d, MattePicture, Picture, PictureProvider};
use fin_core::BlendMode;
use fin_core::eval::{EffectPlan, FramePlan, Layer, MaskPlan, PlanValue};
use fin_media::{Range, Size};
use serde_json::json;

use super::pictures::{Raster, Rasters, gradient, image_layer, plan};

pub fn effect(id: &str, kind: &str) -> EffectPlan {
    EffectPlan {
        id: id.into(),
        kind: kind.into(),
        params: BTreeMap::new(),
    }
}

/// `plan` with the identity stage after every layer's effects.
pub fn with_identity(plan: &FramePlan) -> FramePlan {
    let mut p = plan.clone();
    for l in &mut p.layers {
        l.effects.push(effect("fxId", IDENTITY));
    }
    p
}

/// Scale and rotation cases for the identity check: magnified, `L` in 0…1, `L` = 1 exactly,
/// fractional `L` above 1, `L` past the chain's end (`ℓ` clamped at the 1 × 1 level at scale
/// 0.003), rotated and non-uniform.
pub fn identity_cases() -> Vec<(String, FramePlan, Rasters, Size)> {
    let raster = gradient(61, 37, 5);
    let rasters = Rasters(BTreeMap::from([("g".into(), raster)]));
    let mut out = Vec::new();
    for (k, scale) in [2.3, 0.8, 0.5, 0.3, 0.13, 0.01, 0.003]
        .into_iter()
        .enumerate()
    {
        let mut l = image_layer("i1", "g", BlendMode::Normal, 0.9, scale, [1.7, -2.2]);
        if k % 2 == 1 {
            l.transform.rotation = 23.0;
            l.transform.scale = [scale, scale * 0.6];
        }
        let p = plan(64, 40, vec![l]);
        out.push((
            format!("scale-{scale}"),
            p,
            rasters.clone(),
            Size::new(96, 60),
        ));
    }
    let mut multiply = image_layer("i2", "g", BlendMode::Multiply, 1.0, 0.4, [0.0, 0.0]);
    multiply.transform.rotation = -41.0;
    let base = image_layer("i1", "g", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    out.push((
        "multiply-over".into(),
        plan(64, 40, vec![base, multiply]),
        rasters,
        Size::new(64, 40),
    ));
    out
}

/// An effect of `kind` naming the `lut` asset `asset` (its `asset` param).
pub fn asset_effect(id: &str, kind: &str, asset: &str) -> EffectPlan {
    EffectPlan {
        params: BTreeMap::from([(
            "asset".into(),
            PlanValue::Asset {
                asset: asset.into(),
            },
        )]),
        ..effect(id, kind)
    }
}

/// A mask of `matte` with no choke, feather or invert.
pub fn mask(matte: &str) -> MaskPlan {
    MaskPlan {
        matte: matte.into(),
        feather: 0.0,
        choke: 0.0,
        invert: false,
        time: fin_core::Rational::zero(),
    }
}

/// A 3³ test LUT whose every entry differs (`k / 32`, exact in `f16`), red fastest.
pub fn test_lut() -> Lut3d {
    let table = (0..27u32)
        .map(|i| {
            [
                i as f32 / 32.0,
                (26 - i) as f32 / 32.0,
                ((i * 7) % 27) as f32 / 32.0,
            ]
        })
        .collect();
    Lut3d {
        size: 3,
        domain: [[0.0; 3], [1.0; 3]],
        table,
    }
}

/// A 5 × 3 full-range test matte, every texel different.
pub fn test_matte() -> MattePicture {
    let (w, h) = (5u32, 3u32);
    MattePicture {
        size: Size::new(w, h),
        luma: (0..w * h).map(|i| (i * 17 + 3) as u8).collect(),
        range: Range::Full,
    }
}

/// Rasters, plus one LUT (`lut1`) and one matte for every mask; a blended clip (6D Decision
/// 26) whose asset has a raster in `second` too blends the two at `w = 0.4`.
#[derive(Clone)]
pub struct Staged {
    pub rasters: Rasters,
    pub lut: Arc<Lut3d>,
    pub matte: Arc<MattePicture>,
    pub second: Rasters,
}

impl Staged {
    pub fn new(rasters: Rasters) -> Staged {
        Staged {
            rasters,
            lut: Arc::new(test_lut()),
            matte: Arc::new(test_matte()),
            second: Rasters::default(),
        }
    }
}

impl PictureProvider for Staged {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        self.rasters.picture(l)
    }

    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        let a = self.rasters.picture(l)?;
        let asset = &l.source.as_ref().expect("a clip's source").asset;
        if !self.second.0.contains_key(asset) {
            return Ok(FramePair::single(a));
        }
        let b = self.second.picture(l)?;
        Ok(FramePair { a, b, w: 0.4 })
    }

    fn matte(&mut self, _: &Layer, _: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        Ok(self.matte.clone())
    }

    fn lut(&mut self, asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        if asset != "lut1" {
            return Err(LayerIssue {
                code: "LUT_INVALID".into(),
                details: json!({ "reason": "missing" }),
            });
        }
        Ok(self.lut.clone())
    }
}

/// `q` with every texel repeated 2 × 2: its exact box is `q`.
pub fn blocks(q: &Raster) -> Raster {
    let (w, h) = (q.size.width as usize, q.size.height as usize);
    let mut data = Vec::with_capacity(w * h * 16);
    for y in 0..2 * h {
        for x in 0..2 * w {
            let i = ((y / 2) * w + x / 2) * 4;
            data.extend_from_slice(&q.data[i..i + 4]);
        }
    }
    Raster {
        size: Size::new(2 * w as u32, 2 * h as u32),
        data,
        colour: q.colour,
    }
}

/// The multi-size cases: a rotated layer of the 2 × 2-block picture `P` (asset `p`) with
/// `kinds` as its effects, and the same layer of `P`'s box `Q` (asset `q`) without effects, at
/// `scale`: 1.3 magnifies both, 0.35 samples `P` at `L` ≈ 0.5 (`ℓ` = 0, so a chain one level
/// down is sampled at `L − 1` < 0, its own level 0) and magnifies `Q`.
pub fn multi_size_case(kinds: &[&str], scale: f64) -> (FramePlan, FramePlan, Rasters, Size) {
    let q = gradient(16, 10, 3);
    let p = blocks(&q);
    let rasters = Rasters(BTreeMap::from([("q".into(), q), ("p".into(), p)]));
    let layer = |asset: &str| {
        let mut l = image_layer("i1", asset, BlendMode::Normal, 0.9, scale, [2.5, -1.5]);
        l.transform.rotation = 17.0;
        l
    };
    let mut staged = layer("p");
    staged.effects = kinds
        .iter()
        .enumerate()
        .map(|(i, k)| effect(&format!("fx{i}"), k))
        .collect();
    (
        plan(64, 40, vec![staged]),
        plan(64, 40, vec![layer("q")]),
        rasters,
        Size::new(64, 40),
    )
}

/// The inputs case: an opaque white 10 × 6 picture filling a 10 × 6 frame at `L` = 0 with the
/// inputs stage (LUT `lut1`, the mask's matte), and the output each pixel should have:
/// `lut[x mod 3, y mod 3, (x + y) mod 3] × m` over black, `m` the matte texel at
/// `(⌊x·5/10⌋, ⌊y·3/6⌋)` / 255.
pub fn inputs_case() -> (FramePlan, Staged, Size, Vec<[f32; 3]>) {
    let (w, h) = (10u32, 6u32);
    let white = super::pictures::solid(w, h, [255; 4], fin_compositor::RgbaColour::Rec709Encoded);
    let rasters = Rasters(BTreeMap::from([("w".into(), white)]));
    let mut l = image_layer("i1", "w", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    l.effects = vec![asset_effect("fx1", INPUTS, "lut1")];
    l.mask = Some(mask("m1"));
    let src = Staged::new(rasters);
    let (lut, matte) = (test_lut(), test_matte());
    let mut want = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = (x % 3) + (y % 3) * 3 + ((x + y) % 3) * 9;
            let mx = x * matte.size.width / w;
            let my = y * matte.size.height / h;
            let m = f32::from(matte.luma[(my * matte.size.width + mx) as usize]) / 255.0;
            want.push(lut.table[i as usize].map(|c| c * m));
        }
    }
    (plan(w, h, vec![l]), src, Size::new(w, h), want)
}
