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
//!   values into [`StagePass`]es (a WGSL fragment entry and its `f32` uniforms); the GPU runs
//!   the passes ([`crate::scratch`]), the reference (`reference::stages`) applies the same
//!   stage from the same uniforms.
//!
//! The stage table has a row per built-in kind (`colorAdjust`, `lut`, `blur`) and the mask's
//! `matte` stage; a row whose task has not landed answers `LAYER_UNAVAILABLE {reason:
//! notYet}`, as does a kind no row knows (a plugin kind before 8H), and the walk reports it on
//! the drawn layer.
//!
//! **Stage ABI** (pl §10.4, as the built-ins share it): a pass is a fragment entry of a module
//! that `common.wgsl` is prepended to; binding 0 is its uniform block (absent when it has no
//! uniforms), binding 1 the picture it reads (`texture_2d<f32>`, premultiplied, the processed
//! size); it writes the processed size, premultiplied `rgba16float`.

pub mod blur;
pub mod colour_adjust;
pub mod lut;
pub mod matte;

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use fin_core::eval::{EffectPlan, Layer};
use fin_media::Size;

pub use lut::Lut3d;

use crate::picture::{PictureProvider, not_yet};
use crate::source::LayerIssue;

/// The effect kind of the no-op stage tests use (feature `testing`): qualified, so it can never
/// name a built-in (pl §10.4 reserves bare kinds).
#[cfg(feature = "testing")]
pub const IDENTITY: &str = "@finisher/testing:identity";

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

/// One full-picture pass of a stage: its shader and uniforms.
#[derive(Debug, Clone, PartialEq)]
pub struct StagePass {
    pub shader: StageShader,
    pub uniforms: Vec<f32>,
}

/// Which stage: the reference dispatches on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StageKind {
    /// The no-op stage (tests only).
    #[cfg(feature = "testing")]
    Identity,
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

/// What a stage is built for: the processed picture's level and size, and timeline pixels
/// per processed pixel along its axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageContext {
    /// `ℓ`: the ingested picture's mip level the chain processes.
    pub level: u32,
    pub processed: Size,
    pub axis_scale: [f64; 2],
}

/// What a layer's stages read from the provider, fetched before its picture (which holds the
/// provider borrowed): each `lut` effect's table, by asset id.
#[derive(Debug, Clone, Default)]
pub struct Resources {
    pub luts: BTreeMap<String, Result<Arc<Lut3d>, LayerIssue>>,
}

impl Resources {
    pub(crate) fn fetch(l: &Layer, src: &mut dyn PictureProvider) -> Resources {
        let mut luts = BTreeMap::new();
        for asset in lut::assets(l) {
            if let std::collections::btree_map::Entry::Vacant(v) = luts.entry(asset) {
                let got = src.lut(v.key());
                v.insert(got);
            }
        }
        Resources { luts }
    }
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
    (IDENTITY, identity),
];

#[cfg(feature = "testing")]
const IDENTITY_SHADER: StageShader = StageShader {
    module: "stage identity",
    source: include_str!("../shaders/stage_identity.wgsl"),
    entry: "fs_identity",
};

#[cfg(feature = "testing")]
fn identity(_: &EffectPlan, _: &StageContext, _: &Resources) -> Result<Stage, LayerIssue> {
    Ok(Stage {
        kind: StageKind::Identity,
        passes: vec![StagePass {
            shader: IDENTITY_SHADER,
            uniforms: Vec::new(),
        }],
    })
}

/// A layer's ordered stages (`effects → mask`) and what they are built for.
#[derive(Debug, Clone, PartialEq)]
pub struct StageChain {
    pub stages: Vec<Stage>,
    pub context: StageContext,
}

impl StageChain {
    /// The chain of `l` for `context`, and the parts it left out, in plan order.
    pub fn build(
        l: &Layer,
        context: StageContext,
        res: &Resources,
    ) -> (StageChain, Vec<ChainIssue>) {
        let mut stages = Vec::new();
        let mut issues = Vec::new();
        for e in &l.effects {
            let built = TABLE
                .iter()
                .find(|(kind, _)| *kind == e.kind)
                .map_or_else(|| Err(not_yet()), |(_, build)| build(e, &context, res));
            match built {
                Ok(s) => stages.push(s),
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
            match matte::build(l, m, &context) {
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
