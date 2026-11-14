//! The layer stage chain (spec §5.1 steps 3–5, 6D Decision 5): a layer's effects in plan order,
//! then its mask, run in the layer's **source space** before the layer pass.
//!
//! - **Where:** the chain processes the ingested picture's mip level `ℓ = ⌊L⌋` (level 0 when
//!   `L < 1`; the chain's last level when it reaches 1 × 1 first), [`StageChain::processed_size`].
//!   A 4K source on a 1080p output is processed at 1920 × 1080, not 4K.
//! - **Then:** the processed picture gets its own box chain, and the layer pass samples it at
//!   the explicit level `L − ℓ` (levels 0 and 1 of that chain mixed by the fraction), so
//!   geometry, coverage and sampling are 6A's exactly. With an empty chain the compositors take
//!   6A's path unchanged; a chain of no-op stages renders the same bytes.
//! - **Lengths** in timeline pixels convert to processed pixels by
//!   [`crate::placement::axis_scale`] ([`StageContext::axis_scale`]).
//! - **One definition, two compositors:** each stage is built here, in Rust, from its plan
//!   values into [`StagePass`]es (a WGSL fragment entry, its `f32` uniforms, the picture it
//!   reads, its [`StageInput`]s and the size it writes, [`pass`]); the GPU runs the passes
//!   ([`crate::scratch`]), the reference (`reference::stages`) runs each pass's twin from the
//!   same pass, both through one walk of the chain ([`pass`]'s `execute`).
//! - **Inputs:** what a stage reads besides its picture (a LUT's table, the mask's matte) is
//!   fetched from the provider before the picture as owned data ([`Resources`]) and carried in
//!   the pass, so both compositors read the same values.
//!
//! The stage table has a row per built-in kind (`colorAdjust`, `lut`, `blur`) and the mask's
//! `matte` stage; a row whose task has not landed answers `LAYER_UNAVAILABLE {reason:
//! notYet}`, as does a kind no row knows (a plugin kind before 8H), and the walk reports it on
//! the drawn layer.
//!
//! **Stage ABI** (pl §10.4, as the built-ins share it): a pass is a fragment entry of a module
//! that `common.wgsl` is prepended to; binding 0 is its uniform block (absent when it has no
//! uniforms), binding 1 the picture it reads ([`PassInput`]: `texture_2d<f32>`, premultiplied),
//! bindings 2, 3, … its [`StageInput`]s in order (a LUT as `texture_3d<f32>`, a matte or
//! another picture as `texture_2d<f32>`, all read with `textureLoad`); it writes premultiplied
//! `rgba16float` at its [`PassSize`]. A [`PassOp::BoxDown`] pass is the mip chain's box. A
//! chain may end below `ℓ` ([`StageChain::level_delta`]): the layer pass samples it at
//! `L − ℓ − level_delta`.

pub mod blur;
pub mod colour_adjust;
pub mod lut;
pub mod matte;
pub mod pass;
#[cfg(feature = "testing")]
pub mod testing;

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use fin_core::eval::{EffectPlan, Layer, PlanValue};
use fin_media::Size;

pub use lut::Lut3d;
pub use matte::MattePicture;
pub use pass::{PassInput, PassOp, PassSize, StageInput, StagePass, level_size};

use crate::picture::{PictureProvider, not_yet};
use crate::source::LayerIssue;

/// The effect kind of the no-op stage tests use (feature `testing`).
#[cfg(feature = "testing")]
pub use testing::IDENTITY;

/// A WGSL fragment entry a pass runs. Pipelines are keyed by `(module, entry)`; `source` is the
/// module's body (after `common.wgsl`).
#[derive(Debug, Clone, Copy)]
pub struct StageShader {
    pub module: &'static str,
    pub source: &'static str,
    pub entry: &'static str,
}

impl PartialEq for StageShader {
    fn eq(&self, other: &Self) -> bool {
        (self.module, self.entry) == (other.module, other.entry)
    }
}

impl Eq for StageShader {}

impl Hash for StageShader {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.module, self.entry).hash(state);
    }
}

/// Which stage: the reference dispatches on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StageKind {
    /// The stages tests use ([`testing`]; the reference picks each pass's twin by its entry).
    #[cfg(feature = "testing")]
    Testing,
    ColourAdjust,
    Lut,
    Blur,
    Matte,
}

/// One stage of a layer's chain.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    pub kind: StageKind,
    pub passes: Vec<StagePass>,
}

impl Stage {
    /// Every pass's uniforms, in pass order.
    pub fn uniforms(&self) -> Vec<f32> {
        self.passes
            .iter()
            .flat_map(|p| p.uniforms.iter().copied())
            .collect()
    }
}

/// What a stage is built for: the processed picture's level and size, timeline pixels per
/// processed pixel along its axes, and how far below `ℓ` the stage's input is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageContext {
    /// `ℓ`: the ingested picture's mip level the chain processes.
    pub level: u32,
    /// The picture's size at `ℓ`.
    pub processed: Size,
    /// At `ℓ`; a texel `input_level` levels below spans `2^input_level` times as much.
    pub axis_scale: [f64; 2],
    /// The levels below `ℓ` the stage's input lies (the earlier stages' level delta), so it
    /// is [`level_size`]`(processed, input_level)` texels.
    pub input_level: u32,
}

/// The effect kinds whose `asset` param names a `lut` asset the provider is asked for.
const LUT_KINDS: &[&str] = &[
    "lut",
    #[cfg(feature = "testing")]
    testing::INPUTS,
];

/// What a layer's stages read from the provider, fetched before its picture (which holds the
/// provider borrowed), as owned data: each LUT-reading effect's table by asset id, and the
/// mask's matte.
#[derive(Debug, Clone, Default)]
pub struct Resources {
    pub luts: BTreeMap<String, Result<Arc<Lut3d>, LayerIssue>>,
    /// `None` without a mask.
    pub matte: Option<Result<Arc<MattePicture>, LayerIssue>>,
}

impl Resources {
    pub(crate) fn fetch(l: &Layer, src: &mut dyn PictureProvider) -> Resources {
        let mut luts = BTreeMap::new();
        for e in l
            .effects
            .iter()
            .filter(|e| LUT_KINDS.contains(&e.kind.as_str()))
        {
            let Some(PlanValue::Asset { asset }) = e.params.get("asset") else {
                continue;
            };
            if let std::collections::btree_map::Entry::Vacant(v) = luts.entry(asset.clone()) {
                let got = src.lut(v.key()).and_then(lut_checked);
                v.insert(got);
            }
        }
        let matte = l
            .mask
            .as_ref()
            .map(|m| src.matte(l, m).and_then(matte_checked));
        Resources { luts, matte }
    }

    /// The table of the `lut` asset `asset` (`LUT_INVALID {reason: missing}` when no effect
    /// asked for it).
    pub fn lut(&self, asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        self.luts.get(asset).cloned().unwrap_or_else(|| {
            Err(LayerIssue {
                code: "LUT_INVALID".into(),
                details: serde_json::json!({ "reason": "missing" }),
            })
        })
    }

    /// The mask's matte (`LAYER_UNAVAILABLE {reason: notYet}` without a mask).
    pub fn matte(&self) -> Result<Arc<MattePicture>, LayerIssue> {
        self.matte.clone().unwrap_or_else(|| Err(not_yet()))
    }
}

/// A provider's table holds `size³` entries, `size` ≥ 2 (`.cube`'s bounds; else
/// `LUT_INVALID {reason: table}`), so both compositors can read every corner.
fn lut_checked(l: Arc<Lut3d>) -> Result<Arc<Lut3d>, LayerIssue> {
    let n = l.size as usize;
    if (2..=256).contains(&n) && l.table.len() == n * n * n {
        return Ok(l);
    }
    Err(LayerIssue {
        code: "LUT_INVALID".into(),
        details: serde_json::json!({ "reason": "table" }),
    })
}

/// A provider's matte holds `width × height` luma bytes, neither 0 (else
/// `UNSUPPORTED_PIXEL_FORMAT`).
fn matte_checked(m: Arc<MattePicture>) -> Result<Arc<MattePicture>, LayerIssue> {
    let (w, h) = (m.size.width as usize, m.size.height as usize);
    if w > 0 && h > 0 && w.checked_mul(h) == Some(m.luma.len()) {
        return Ok(m);
    }
    Err(LayerIssue {
        code: "UNSUPPORTED_PIXEL_FORMAT".into(),
        details: serde_json::json!({
            "format": "gray8",
            "reason": "the matte's luma is not width × height bytes"
        }),
    })
}

/// The part of a layer a chain issue is about.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Effect { id: String, kind: String },
    Mask { matte: String },
}

/// A stage the chain could not build, and why (`LAYER_UNAVAILABLE {reason: notYet}`,
/// `LUT_INVALID`, `MATTE_MISSING`): the layer is drawn without it.
#[derive(Debug, Clone, PartialEq)]
pub struct ChainIssue {
    pub part: Part,
    pub issue: LayerIssue,
}

type Build = fn(&EffectPlan, &StageContext, &Resources) -> Result<Stage, LayerIssue>;

/// The stage table: one row per effect kind with a stage.
const TABLE: &[(&str, Build)] = &[
    ("colorAdjust", colour_adjust::build),
    ("lut", lut::build),
    ("blur", blur::build),
    #[cfg(feature = "testing")]
    (testing::IDENTITY, testing::identity),
    #[cfg(feature = "testing")]
    (testing::INPUTS, testing::inputs),
    #[cfg(feature = "testing")]
    (testing::BOXED, testing::boxed),
    #[cfg(feature = "testing")]
    (testing::NEAREST, testing::nearest),
    #[cfg(feature = "testing")]
    (testing::ORIGINAL, testing::original),
];

/// A layer's ordered stages (`effects → mask`) and what they are built for.
#[derive(Debug, Clone, PartialEq)]
pub struct StageChain {
    pub stages: Vec<Stage>,
    pub context: StageContext,
}

impl StageChain {
    /// The chain of `l` for `context`, and the parts it left out, in plan order. Each stage
    /// is built with `context.input_level` at the stages before it.
    pub fn build(
        l: &Layer,
        context: StageContext,
        res: &Resources,
    ) -> (StageChain, Vec<ChainIssue>) {
        let mut stages = Vec::new();
        let mut issues = Vec::new();
        let mut at = context;
        for e in &l.effects {
            let built = TABLE
                .iter()
                .find(|(kind, _)| *kind == e.kind)
                .map_or_else(|| Err(not_yet()), |(_, build)| build(e, &at, res));
            match built {
                Ok(s) => {
                    stages.push(s);
                    at.input_level = delta(&stages, context.processed);
                }
                Err(issue) => issues.push(ChainIssue {
                    part: Part::Effect {
                        id: e.id.clone(),
                        kind: e.kind.clone(),
                    },
                    issue,
                }),
            }
        }
        if let Some(m) = &l.mask {
            match matte::build(l, m, &at, res) {
                Ok(s) => stages.push(s),
                Err(issue) => issues.push(ChainIssue {
                    part: Part::Mask {
                        matte: m.matte.clone(),
                    },
                    issue,
                }),
            }
        }
        (StageChain { stages, context }, issues)
    }

    /// No stage: the layer takes 6A's path.
    pub fn is_empty(&self) -> bool {
        self.stages.is_empty()
    }

    /// How many levels below `ℓ` the chain's last picture lies: the layer pass samples it at
    /// `L − ℓ − level_delta` ([`pass`]).
    pub fn level_delta(&self) -> u32 {
        delta(&self.stages, self.context.processed)
    }

    /// The level `ℓ` a picture of `coded` texels sampled at explicit level `level` is processed
    /// at, and its size there: `ℓ = ⌊level⌋` (0 below 1), each level `⌈w/2⌉ × ⌈h/2⌉` as the
    /// mip chain builds it, stopping at 1 × 1 (then `ℓ` is that level's).
    pub fn processed_size(coded: Size, level: f64) -> (u32, Size) {
        let want = if level >= 1.0 { level.floor() } else { 0.0 };
        let (mut w, mut h) = (coded.width.max(1), coded.height.max(1));
        let mut at = 0u32;
        while f64::from(at) < want && (w > 1 || h > 1) {
            w = w.div_ceil(2);
            h = h.div_ceil(2);
            at += 1;
        }
        (at, Size::new(w, h))
    }
}

/// The level below `ℓ` the last picture of `stages` lies at.
fn delta(stages: &[Stage], processed: Size) -> u32 {
    pass::execute(stages, processed, processed, |s| *s, |step| step.size).1
}
