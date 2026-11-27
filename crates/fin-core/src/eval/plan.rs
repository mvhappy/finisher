//! The frame plan: what the compositor draws at one time (sub-project 4 spec §5.4, plan 4C
//! Decision 41). Every value is resolved at that time; times stay rational, parameters are
//! finite `f64`s.

use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use crate::eval::caption_paint::CaptionPaint;
use crate::eval::plan_mask::MaskLayerPlan;
use crate::layout::TextLayout;
use crate::model::{BlendMode, Curve, Fit, FrameBlend, ParamValue, Resolution, TransitionKindName};
use crate::time::Rational;

/// The layers of one timeline at `t`, bottom first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FramePlan {
    pub timeline: String,
    // The evaluated time on the timeline, in seconds.
    pub t: Rational,
    pub resolution: Resolution,
    /// Bottom first: tracks in compositing order, items in time order within a track (a
    /// transition's outgoing item before its incoming one).
    pub layers: Vec<Layer>,
    /// The text engine (`TextMeasurer::fingerprint`) that produced the plan's caption layouts;
    /// absent when no caption was measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub text_engine: Option<String>,
    /// The track mattes of the evaluated timeline (arch D47): per track a mask list reads,
    /// its layers at `t` over transparent (a hidden track's too), bottom first. A nested
    /// instance's are its [`NestedPlan::mattes`]. Absent when no layer reads one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mattes: BTreeMap<String, Vec<Layer>>,
}

/// The item kinds, as they appear in plans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    Clip,
    Caption,
    Graphic,
    Image,
    Adjustment,
    Nested,
    /// A generator item (schema 9, arch D47): a layer with no source until 8H draws it.
    Generator,
}

/// One item drawn at the plan's time. `local` is the time from the item's start: negative for
/// a transition's incoming item before its cut, past `duration` for the outgoing one after it.
/// An adjustment layer carries effects only (its transform and crop are the defaults); a
/// nested item is a group layer whose `children` are its timeline's layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    pub item: String,
    pub kind: ItemKind,
    pub track: String,
    // Seconds from the item's start.
    pub local: Rational,
    /// The asset and its time: a clip's source time (through speed), an image's 0, a
    /// graphic's template time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "SourceRef")]
    pub source: Option<SourceRef>,
    pub transform: PlanTransform,
    pub crop: PlanCrop,
    pub opacity: f64,
    pub blend: BlendMode,
    /// How the source's display size is fitted to the frame (the base box); absent (and read
    /// as `contain`) in plans of items without a fit, so their hashes keep their bytes.
    #[serde(default, skip_serializing_if = "Fit::is_contain")]
    pub fit: Fit,
    /// How a clip's source time is sampled (plan 6D Decision 26): `blend` mixes the two frames
    /// around it. Set for clips only; absent (and read as `none`) otherwise, so plans without
    /// it keep their bytes.
    #[serde(default, skip_serializing_if = "FrameBlend::is_none")]
    pub frame_blend: FrameBlend,
    /// Enabled effects, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<EffectPlan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "MaskPlan")]
    pub mask: Option<MaskPlan>,
    /// The enabled entries of the item's mask list, in order, folded after `mask` (arch D47);
    /// absent when there are none, so plans without them keep their bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<MaskLayerPlan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "TransitionState")]
    pub transition: Option<TransitionState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "CaptionPlan")]
    pub caption: Option<CaptionPlan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "GraphicPlan")]
    pub graphic: Option<GraphicPlan>,
    /// A nested item's timeline, time and frame size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "NestedPlan")]
    pub nested: Option<NestedPlan>,
    /// A nested item's layers, bottom first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<Layer>")]
    pub children: Option<Vec<Layer>>,
}

/// A layer's transform, resolved at the plan's time: every field is present (the model's
/// `Transform` leaves defaults out).
///
/// **The base box** (sub-project 6 spec §5.1): a source's display size (after its rotation and
/// pixel aspect; a proxy's is its original's) fitted to the timeline frame and centred, by the
/// layer's `fit` (`contain` by default; `cover`; `none` = 1 display px per frame px).
/// The item is that box with item-normalised coordinates 0…1; its `anchor` point is placed at
/// the frame centre plus `position`, and the item is scaled by `scale` and rotated `rotation`
/// degrees clockwise about it. The defaults leave the base box where it is. `crop` cuts
/// fractions of the base box from each side without moving the rest.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanTransform {
    /// Pixels from the frame centre.
    pub position: [f64; 2],
    pub scale: [f64; 2],
    /// Degrees.
    pub rotation: f64,
    /// Item-normalised.
    pub anchor: [f64; 2],
}

impl Default for PlanTransform {
    fn default() -> Self {
        let t = crate::model::Transform::default();
        PlanTransform {
            position: t.position,
            scale: t.scale,
            rotation: t.rotation,
            anchor: t.anchor,
        }
    }
}

/// A layer's crop, resolved at the plan's time: fractions of the item's size cut from each
/// side, each in `[0, 1]`, every field present.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanCrop {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

/// An asset and the time to read from it, in seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SourceRef {
    pub asset: String,
    pub time: Rational,
    /// A blended clip's source in-point, its `sourceIn` (plan 6D Decision 26, Owner question
    /// 14): with `out`, the source range `[in, out)` its pair of frames stays inside while
    /// `time` is in it. Written only when the layer's `frameBlend` is `blend`, so other plans
    /// keep their bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Rational")]
    pub r#in: Option<Rational>,
    /// A blended clip's source out-point, `sourceIn + duration × speed` (plan 6D Decision 26,
    /// owner amendment 2026-11-15): the end of the source range `in` starts. Written only
    /// when the layer's `frameBlend` is `blend`, so other plans keep their bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Rational")]
    pub out: Option<Rational>,
}

impl SourceRef {
    /// The clip's source range `in..out`, when the plan carries both (a blended clip).
    pub fn range(&self) -> Option<std::ops::Range<Rational>> {
        Some(self.r#in?..self.out?)
    }
}

/// One enabled effect with its parameters resolved at the plan's time. `params` holds the
/// effect's stored and keyframed parameters (the registry's defaults fill the rest).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EffectPlan {
    pub id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, PlanValue>,
}

/// A resolved value (plan 4C Decision 12): colours are sRGB `[r, g, b, a]` in 0…1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PlanValue {
    Bool(bool),
    Number(f64),
    Vec2([f64; 2]),
    Color([f64; 4]),
    Text(String),
    /// An asset reference (a `lut` effect's asset, an image slot), `{"asset": id}` as stored.
    Asset {
        asset: String,
    },
}

/// The mask with its values resolved and the time its matte is read at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskPlan {
    /// The `matte` asset whose luma is the mask's alpha (sub-project 6 spec §11.3).
    pub matte: String,
    /// The feather in timeline px, at least 0: a Gaussian of `σ = feather / 3` centred on the
    /// (choked) edge.
    pub feather: f64,
    /// The choke in timeline px, −1000…1000: a **positive** choke shrinks (erodes) the mask's
    /// edge by that much, a **negative** one grows (dilates) it by `|choke|` (owner,
    /// 2026-11-15, as After Effects' Mask Expansion and Resolve's Shrink/Grow). The edge is
    /// moved first, then feathered, then inverted.
    pub choke: f64,
    pub invert: bool,
    /// **The matte time** (plan 6D Decision 9): the time on the matte's own sample table its
    /// frame is read at, by the nearest-frame rule (`frame_at`). Per layer kind: a **`clip`**
    /// reads it at its source time (`source.time`: a producer writes one matte frame per
    /// source frame, so a speed change or a slip follows the source); **every other kind**
    /// (`image`, `caption`, `graphic`, `nested`, `adjustment`) at its `local` time (an image's
    /// source time is always 0 and a graphic's is its template time, neither of which a
    /// producer's frames follow). The engine reads it from the plan, never choosing itself.
    pub time: Rational,
}

/// Which side of a transition a layer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// The outgoing item (A).
    Out,
    /// The incoming item (B).
    In,
}

/// A layer inside a transition window `[cut − d/2, cut + d/2)`: `progress` runs 0 → 1 over it.
///
/// **Looks** (sub-project 6 spec §4.3, §5.1): a dissolve as professional editors draw it. Both
/// sides are composited over the same backdrop (the frame below the lower of the two), each as
/// it would be with no transition, and the two composites are mixed by `1 − s` (outgoing) and
/// `s` (incoming), which always sum to 1, so opaque clips never dip. `s` is the curve's ease of
/// `progress`: `linear` is `p`; `equalPower` is, for video, the smoothstep ease `3p² − 2p³`
/// (true equal power, `√p`, is audio's only). `crossfade` mixes display-encoded values,
/// `dissolve` linear light. A pack's kind (arch D47, #314) carries its parameters, omitted when
/// empty; until 8H draws it, a compositor cuts at the window's midpoint and reports the layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TransitionState {
    pub id: String,
    pub kind: TransitionKindName,
    pub curve: Curve,
    pub progress: f64,
    pub role: Role,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamValue>,
}

/// A caption's words at the plan's time, its paint, and its layout when it was measured.
/// `layout` is `null` when it was not, and `unmeasured` says why (plan 4C Decision 36).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptionPlan {
    /// Every word, in order (indices match the layout's word boxes).
    pub words: Vec<WordPlan>,
    pub style: String,
    /// Colours from the effective style and the layout's origin (plan 6D Decision 19).
    pub paint: CaptionPaint,
    #[schemars(required, schema_with = "nullable_layout")]
    pub layout: Option<TextLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Unmeasured")]
    pub unmeasured: Option<Unmeasured>,
}

/// `TextLayout | null`, required: the plan always says whether a caption was measured.
fn nullable_layout(generator: &mut SchemaGenerator) -> Schema {
    let layout = generator.subschema_for::<TextLayout>();
    json_schema!({ "anyOf": [layout, { "type": "null" }] })
}

/// One word: item-relative times clamped to the item, whether it is spoken at the plan's
/// time (`start ≤ local < end`), and its animation state (plan 6D Decision 19): `scale` about
/// its box's centre, `offset` in frame px, `opacity`, and `color` (absent: the paint's colour,
/// or its highlight while the word is active). Each is left out at its default (1, `[0, 0]`,
/// 1, absent), so a caption without animation has none of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WordPlan {
    pub text: String,
    pub start: Rational,
    pub end: Rational,
    pub active: bool,
    /// Scale about the word's box centre (absent = 1).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale: f64,
    /// Offset in frame px (absent = [0, 0]).
    #[serde(default, skip_serializing_if = "is_origin")]
    pub offset: [f64; 2],
    /// Opacity, 0…1 (absent = 1).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub opacity: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "[f64; 4]")]
    pub color: Option<[f64; 4]>,
}

impl WordPlan {
    /// A word with no animation.
    pub fn still(text: String, start: Rational, end: Rational, active: bool) -> WordPlan {
        WordPlan {
            text,
            start,
            end,
            active,
            scale: 1.0,
            offset: [0.0; 2],
            opacity: 1.0,
            color: None,
        }
    }
}

fn one() -> f64 {
    1.0
}

#[allow(clippy::float_cmp, clippy::trivially_copy_pass_by_ref)]
fn is_one(v: &f64) -> bool {
    *v == 1.0
}

#[allow(clippy::float_cmp, clippy::trivially_copy_pass_by_ref)]
fn is_origin(v: &[f64; 2]) -> bool {
    v[0] == 0.0 && v[1] == 0.0
}

/// Why a caption has no layout, and the font keys concerned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Unmeasured {
    pub reason: UnmeasuredReason,
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UnmeasuredReason {
    FontMissing,
    FontFetchFailed,
    FontUnpinned,
    NoMeasurer,
}

/// A graphic's template, its template time (`sourceIn` + the time from the item's start, held
/// at 0) and its slot values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphicPlan {
    pub asset: String,
    pub time: Rational,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub slots: BTreeMap<String, PlanValue>,
}

/// The nested timeline of a group layer, the time evaluated on it (`sourceIn + local`), its
/// frame size, and the track mattes of this instance (as [`FramePlan::mattes`], at this
/// instance's time and resolution: two instances of one timeline never share them).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NestedPlan {
    pub timeline: String,
    pub time: Rational,
    pub resolution: Resolution,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mattes: BTreeMap<String, Vec<Layer>>,
}
