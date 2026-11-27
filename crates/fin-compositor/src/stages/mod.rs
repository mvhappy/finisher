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
//! The stage table has a row per built-in kind (`colorAdjust`, `lut`, `blur`); the mask is the
//! chain's last stage ([`matte`], 6D Task 16). A kind no row knows (a plugin kind before 8H)
//! answers `LAYER_UNAVAILABLE {reason: notYet}`, a stage whose input the provider could not
//! give its issue (`LUT_INVALID`, `MATTE_MISSING`), and the walk reports it on the drawn
//! layer.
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
pub(crate) mod mask_combine;
pub(crate) mod mask_shape;
pub mod matte;
pub mod pass;
#[cfg(feature = "testing")]
pub mod testing;

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use fin_core::eval::{EffectPlan, Layer, MaskSourcePlan, PlanValue};
use fin_media::{Rotation, Size};

pub use lut::Lut3d;
pub use matte::{MattePicture, choke_radius};
pub use pass::{PassFormat, PassInput, PassOp, PassSize, StageInput, StagePass, level_size};

use crate::f16::f16_round;
use crate::matte_track::MatteKey;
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
    /// The mask list (arch D47, [`mask_combine`]): its entries' coverage passes, each folded
    /// into one value, then the fold applied.
    MaskList,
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
    /// The picture's display rotation (it is processed in its coded orientation): the matte
    /// stage samples its display-oriented matte through it ([`crate::placement::matte_mapping`]).
    /// `R0` for rasters, groups and adjustment layers.
    pub rotation: Rotation,
    /// Where the picture lies in its display box when it is a part of it (a
    /// [`crate::PartPicture`]'s `rect` over its display size, [`crate::placement::part_in_display`]:
    /// normalised `[x, y, width, height]`), so the matte stage maps the matte onto the display
    /// box and not the part; `None`: the picture is the whole box.
    pub part: Option<[f64; 4]>,
    /// Where the picture lands (arch D47: a shape mask's box, a track matte's frame position):
    /// `None` in frame space (an adjustment layer's) and where no stage needs it.
    pub frame: Option<FrameMap>,
}

/// A layer's placement as its mask list reads it: the first two rows of its frame matrix
/// (coded-normalised picture coordinates to timeline px, [`crate::placement::Placement`]) and
/// timeline px to its accumulation's px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameMap {
    pub matrix: [f64; 6],
    pub out: [f64; 2],
}

/// What the walk made of a track matte a mask list reads: its composite's key and what of it
/// was left out (the issues of its layers, each naming its source), or why it was not made.
pub type TrackMatte = Result<(MatteKey, Vec<LayerIssue>), LayerIssue>;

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
    /// The mask list's mattes by entry id (arch D47).
    pub entries: BTreeMap<String, Result<Arc<MattePicture>, LayerIssue>>,
    /// The track mattes its mask list reads, by track (the walk fills them, [`TrackMatte`]).
    pub tracks: BTreeMap<String, TrackMatte>,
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
        // A layer's matte multiplies its picture; an adjustment layer's weights its mix.
        let matte = l
            .mask
            .as_ref()
            .map(|m| src.matte(l, m).and_then(matte_checked));
        let mut entries = BTreeMap::new();
        if l.masks.len() <= mask_combine::MAX_MASKS {
            for e in &l.masks {
                if let MaskSourcePlan::Matte { .. } = e.source {
                    let got = src.mask_matte(l, e).and_then(matte_checked);
                    entries.insert(e.id.clone(), got);
                }
            }
        }
        Resources {
            luts,
            matte,
            entries,
            tracks: BTreeMap::new(),
        }
    }

    /// The matte of mask list entry `id` (`LAYER_UNAVAILABLE {reason: notYet}` when none was
    /// fetched).
    pub fn entry_matte(&self, id: &str) -> Result<Arc<MattePicture>, LayerIssue> {
        self.entries
            .get(id)
            .cloned()
            .unwrap_or_else(|| Err(not_yet()))
    }

    /// The track matte of `track` (`LAYER_UNAVAILABLE {reason: noSource, track}` when the walk
    /// made none).
    pub fn track(&self, track: &str) -> TrackMatte {
        self.tracks.get(track).cloned().unwrap_or_else(|| {
            Err(LayerIssue {
                code: "LAYER_UNAVAILABLE".into(),
                details: serde_json::json!({ "reason": "noSource", "track": track }),
            })
        })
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

/// A provider's LUT as both compositors read it (Decision 7; else `LUT_INVALID {reason}`):
/// `size` 2…65 (`.cube`'s `LUT_3D_SIZE` bounds) with `size³` entries (`table`); a domain
/// finite with `min < max` on every channel and `(size − 1) / (max − min)` finite in `f32`
/// (`domain`); every value rounded through `f16`, so
/// the GPU's `rgba16float` texture and the reference read identical values whatever the
/// provider did, and finite after rounding (`table`). A table already rounded keeps its `Arc`
/// (the GPU uploads it once); otherwise the rounded copy is new each fetch.
fn lut_checked(l: Arc<Lut3d>) -> Result<Arc<Lut3d>, LayerIssue> {
    let refused = |reason: &str| LayerIssue {
        code: "LUT_INVALID".into(),
        details: serde_json::json!({ "reason": reason }),
    };
    let n = l.size as usize;
    if !(2..=65).contains(&n) || l.table.len() != n * n * n {
        return Err(refused("table"));
    }
    let [lo, hi] = l.domain;
    let top = (n - 1) as f32;
    if !(0..3).all(|c| {
        lo[c].is_finite()
            && hi[c].is_finite()
            && lo[c] < hi[c]
            && (top / (hi[c] - lo[c])).is_finite()
    }) {
        return Err(refused("domain"));
    }
    if l.table.iter().flatten().any(|&v| !f16_round(v).is_finite()) {
        return Err(refused("table"));
    }
    if l.table
        .iter()
        .flatten()
        .all(|&v| f16_round(v).to_bits() == v.to_bits())
    {
        return Ok(l);
    }
    Ok(Arc::new(Lut3d {
        size: l.size,
        domain: l.domain,
        table: l.table.iter().map(|e| e.map(f16_round)).collect(),
    }))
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
    Effect {
        id: String,
        kind: String,
    },
    Mask {
        matte: String,
    },
    /// An entry of the mask list (with a source kind this build does not know, its name).
    MaskEntry {
        id: String,
        kind: Option<String>,
    },
    /// The whole mask list (`MEDIA_LIMIT {limit: masks}`).
    MaskList,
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
        let (mut chain, mut issues) = StageChain::effects(l, context, res);
        let at = StageContext {
            input_level: if chain.is_empty() {
                context.input_level
            } else {
                chain.level_delta()
            },
            ..context
        };
        if let Some(list) = mask_combine::list(l, &mut issues) {
            // The legacy mask is the list's first coverage (Task 6 point 3).
            let (stage, more) = mask_combine::build(l, list, &at, res, mask_combine::Space::Layer);
            chain.stages.extend(stage);
            issues.extend(more);
            return (chain, issues);
        }
        if let Some(m) = &l.mask {
            match matte::build(l, m, &at, res) {
                Ok(s) => chain.stages.push(s),
                Err(issue) => issues.push(ChainIssue {
                    part: Part::Mask {
                        matte: m.matte.clone(),
                    },
                    issue,
                }),
            }
        }
        (chain, issues)
    }

    /// The chain of `l`'s effects alone (no mask stage: an adjustment layer's mask weights its
    /// mix in frame space instead, 6D Decision 10), and the effects it left out.
    pub fn effects(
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

#[cfg(test)]
mod tests {
    use super::*;

    fn lut(size: u32, value: f32) -> Lut3d {
        Lut3d {
            size,
            domain: [[0.0; 3], [1.0; 3]],
            table: vec![[value; 3]; (size * size * size) as usize],
        }
    }

    fn reason(got: Result<Arc<Lut3d>, LayerIssue>) -> String {
        let e = got.expect_err("refused");
        assert_eq!(e.code, "LUT_INVALID");
        e.details["reason"].as_str().unwrap().to_string()
    }

    /// `LUT_3D_SIZE` 2…65 (Decision 7) with `size³` entries.
    #[test]
    fn lut_size_two_to_sixty_five() {
        for n in [2, 3, 65] {
            assert!(lut_checked(Arc::new(lut(n, 0.5))).is_ok(), "{n}");
        }
        for n in [0, 1, 66, 256] {
            assert_eq!(reason(lut_checked(Arc::new(lut(n, 0.5)))), "table", "{n}");
        }
        let mut short = lut(3, 0.5);
        short.table.pop();
        assert_eq!(reason(lut_checked(Arc::new(short))), "table");
    }

    /// The domain is finite with `min < max` on every channel.
    #[test]
    fn lut_domain_finite_and_ordered() {
        let mut wide = lut(2, 0.5);
        wide.domain = [[-0.5, 0.0, 0.1], [1.5, 1.0, 0.2]];
        assert!(lut_checked(Arc::new(wide)).is_ok());
        for (k, v) in [(0, f32::NAN), (1, f32::INFINITY), (0, 1.0), (0, 2.0)] {
            for c in 0..3 {
                let mut l = lut(2, 0.5);
                if k == 0 {
                    l.domain[0][c] = v;
                } else {
                    l.domain[1][c] = v;
                }
                assert_eq!(reason(lut_checked(Arc::new(l))), "domain", "{k} {c} {v}");
            }
        }
        let mut neg = lut(2, 0.5);
        neg.domain[1][2] = f32::NEG_INFINITY;
        assert_eq!(reason(lut_checked(Arc::new(neg))), "domain");
    }

    /// `(size − 1) / (max − min)` must be finite in `f32` on every channel, else a pixel at
    /// `min` is 0 · inf = NaN.
    #[test]
    fn lut_domain_span_must_not_overflow_scale() {
        let mut l = lut(65, 0.5);
        l.domain = [[0.0; 3], [1.0, 1.0, 1e-38]];
        assert_eq!(reason(lut_checked(Arc::new(l))), "domain");
        let mut l = lut(2, 0.5);
        l.domain[1][0] = 1e-40;
        assert_eq!(reason(lut_checked(Arc::new(l))), "domain");
        let mut l = lut(65, 0.5);
        l.domain = [[0.0; 3], [1e-3; 3]];
        assert!(lut_checked(Arc::new(l)).is_ok());
    }

    /// Every value is rounded through `f16` (whatever the provider gave), so both compositors
    /// read the same table; a table already rounded keeps its `Arc` (one GPU upload); a value
    /// that is not finite in `f16` is refused.
    #[test]
    fn lut_table_rounded_through_f16() {
        let got = lut_checked(Arc::new(lut(2, 0.1))).unwrap();
        assert!(got.table.iter().flatten().all(|&v| v == f16_round(0.1)));
        assert_ne!(f16_round(0.1), 0.1);
        let exact = Arc::new(lut(2, 0.5));
        assert!(Arc::ptr_eq(&lut_checked(exact.clone()).unwrap(), &exact));
        for v in [f32::NAN, f32::INFINITY, 1e6] {
            assert_eq!(reason(lut_checked(Arc::new(lut(2, v)))), "table", "{v}");
        }
    }

    struct Luts(Arc<Lut3d>);

    impl PictureProvider for Luts {
        fn picture(&mut self, _: &Layer) -> Result<crate::Picture<'_>, LayerIssue> {
            Err(not_yet())
        }

        fn lut(&mut self, _: &str) -> Result<Arc<Lut3d>, LayerIssue> {
            Ok(self.0.clone())
        }
    }

    /// `fetch` checks and rounds what the provider gives.
    #[test]
    fn fetch_rounds_the_provider_table() {
        let l: Layer = serde_json::from_value(serde_json::json!({
            "item": "i1", "kind": "image", "track": "V1", "local": "0",
            "source": { "asset": "x", "time": "0" },
            "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
            "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
            "opacity": 1, "blend": "normal",
            "effects": [{ "id": "fx1", "kind": "lut", "params": { "asset": { "asset": "l1" } } }]
        }))
        .unwrap();
        let res = Resources::fetch(&l, &mut Luts(Arc::new(lut(2, 0.1))));
        assert_eq!(res.lut("l1").unwrap().table[0], [f16_round(0.1); 3]);
    }
}
