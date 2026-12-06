//! The canonical project model (spec §6.2; sub-project 4 spec §5.1, schema version 2).
//! Rational positions, short readable ids. Fields at their defaults are omitted from the JSON
//! (plan 4C Decision 11); the collections 4B already had (`assets`, `tracks`, `items`) are
//! always written.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::time::{Rational, frame_duration};

mod asset;
mod asset_location;
mod caption;
mod common_parts;
mod fonts;
mod item;
mod kind_name;
mod mask;
mod timeline;
mod transition_kind;

pub use asset::{
    Asset, AssetKind, AudioInfo, DisplaySize, FontFace, FontFile, ImageInfo, LottieInfo, LutInfo,
    MAX_IMAGE_DIMENSION, Rotation, SlotSpec, VideoInfo, asset_hash_missing, assets_without_hash,
    check_content_hash, check_fingerprint_from_client,
};
pub use asset_location::{AssetLocation, AssetRoot, MAX_LOCATION_PATH_BYTES, check_location_path};
pub use caption::{
    Anchor, BoundsError, CaptionAnimation, CaptionBlock, CaptionBox, CaptionPosition,
    CaptionSource, CaptionStyle, MAX_SAFE_AREA_PX, MAX_SAFE_AREA_ZONE_BYTES,
    MAX_STYLE_ORIGIN_BYTES, SafeArea, Stroke, Word, check_style_origin,
};
pub use fonts::{FontFormat, FontPin, FontSource, Fonts, font_key};
pub use item::{
    AudioParams, BlendMode, Common, Crop, Effect, Fit, FrameBlend, Interp, Item, ItemBody,
    Keyframe, Mask, ParamValue, Transform,
};
pub use kind_name::{
    KindName, KindNameParts, MAX_KIND_NAME_BYTES, kind_name_ok, kind_name_pattern,
    kind_name_strict, parse_kind_name,
};
pub use mask::{
    MASK_ENTRY_PARAMS, MASK_SHAPE_PARAMS, MASK_SOURCE_KINDS, MaskEntry, MaskMode, MaskSource,
    MaskSpec, MatteChannel, ShapeKind, ShapeMask, mask_path, mask_prefix,
};
pub use timeline::{
    Bin, Curve, Marker, Resolution, Timeline, Track, TrackKind, Transition, TransitionKind,
};
pub use transition_kind::{
    MAX_TRANSITION_PARAMS, MAX_TRANSITION_PARAMS_STRUCTURAL, TransitionKindName,
};

/// Version of the serialized model and op format. 3: stable keyframe ids (spec §5.12). 4: a
/// graphic's `sourceIn` and the audio fade offsets (spec §5.13, review #54 and #55). 5:
/// `VideoInfo` display, rotation and pixel aspect, and `asset.reprobe` (sub-project 6 §6.3). 6:
/// the audio effect kinds `eq`, `compressor`, `gate` and `deEsser` (sub-project 6 §8.4, plan 6C
/// Decision 13). 7: `matte` assets (a mask's matte is an asset id), the `fit` item parameter and
/// `CaptionStyle.animation` (sub-project 6 §4.4, plan 6D Decision 2). 8: the `asset.update` op
/// (plan 7G Task 9, Decision 11). 9: an asset's `location` (a root and a relative path) in
/// place of its `path`, the sampled `fp2` fingerprint, `contentHash` and `asset.hash` (arch
/// D40; a breaking step, arch D39), the `generator` item kind, and a transition's open `kind`
/// name and `params` (arch D47, #314). 10: a caption style's copied `safeArea` and its
/// `origin`, `style.add`'s `safeArea` and `origin`, and the `style.setSafeArea` op (arch D48,
/// #316; an additive step, arch D39). 11: the `track.closeRange` op and its internal inverse
/// `track.openRange` (#724; a breaking step, arch D39: the op moves and trims items older
/// readers know). 12: an item's mask list `masks` (matte, shape and track-matte sources) and
/// the ops `mask.add`, `mask.update`, `mask.move` and `mask.drop` (arch D47, #314; an additive
/// step: the ops write only the list and its keyframes). 13: a merged caption has no source,
/// and `caption.merge`'s internal `keepSource` for merges stored before (#728; a breaking step:
/// an existing op changes meaning). 14: the op `item.relink` (6E Task 28, OD2d; a breaking step:
/// it changes the asset of an item older readers know). 15: the project's `contentLanguage`,
/// the op `project.setContentLanguage` and the entity kind `project` in a record's diff
/// (sub-project 9 O19, arch §17.1; an additive step: the op writes only that member, and an
/// older reader leaves a diff entry of the kind it does not know out).
#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
pub const SCHEMA_VERSION: u32 = REAL_SCHEMA_VERSION;
/// Version of the serialized model and op format: under the test-only skew features (#317),
/// one synthetic step past the real one (`skew.probe` and `skewProbe`, [`SkewProbe`]).
#[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
pub const SCHEMA_VERSION: u32 = REAL_SCHEMA_VERSION + 1;

/// The schema of the real model steps: [`SCHEMA_VERSION`] in every build but the test-only
/// skew ones (#317), whose synthetic step goes from here. A real bump changes this one.
pub const REAL_SCHEMA_VERSION: u32 = 15;

/// The oldest model schema that reads every value this code writes (arch D39): one above the
/// last breaking step of the upgrade tables.
pub use crate::upgrade::MIN_READER_SCHEMA;

/// The resolution of a new project's timeline, and of a pre-4C project's (owner decision,
/// plan 4C Decision 9): vertical 1080×1920.
pub const DEFAULT_RESOLUTION: Resolution = Resolution {
    width: 1080,
    height: 1920,
};

/// The name of a new project's timeline, and of a pre-4C project's.
pub const DEFAULT_TIMELINE_NAME: &str = "Timeline 1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub schema_version: u32,
    // The genesis frame rate in frames per second, and the default for new timelines (a doc
    // comment here would flatten the Rational $ref to a plain string in the generated TS).
    pub rate: Rational,
    /// The first is the main timeline.
    pub timelines: Vec<Timeline>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bins: BTreeMap<String, Bin>,
    pub assets: BTreeMap<String, Asset>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub styles: BTreeMap<String, CaptionStyle>,
    #[serde(default, skip_serializing_if = "Fonts::is_empty")]
    pub fonts: Fonts,
    /// The language of the project's speech and captions (not of the interface), a canonical
    /// BCP 47 tag; absent while none is set (schema 15, `project.setContentLanguage`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_language: Option<String>,
    /// The synthetic step's member (test-only, #317), absent at its default.
    #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skew_probe: Option<SkewProbe>,
}

/// The value of [`Project::skew_probe`] (test-only, #317): `skew.probe` writes it; nothing
/// writes `other` by default.
#[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SkewProbe {
    Seen,
    Other,
}

impl Project {
    /// Every id the project holds: timelines and their markers, tracks and their
    /// transitions, items, their effects and link groups, bins, assets and styles (font pins
    /// are keyed by face, not by id). In that order; a link group shared by several items is
    /// listed once per item.
    pub fn entity_ids(&self) -> Vec<&str> {
        let mut out = Vec::new();
        for timeline in &self.timelines {
            out.push(timeline.id.as_str());
            out.extend(timeline.markers.iter().map(|m| m.id.as_str()));
            for track in &timeline.tracks {
                out.push(track.id.as_str());
                out.extend(track.transitions.iter().map(|t| t.id.as_str()));
                for item in &track.items {
                    out.push(item.id.as_str());
                    out.extend(item.common.effects.iter().map(|e| e.id.as_str()));
                    out.extend(item.common.masks.iter().map(|m| m.id.as_str()));
                    out.extend(item.common.link.as_deref());
                    out.extend(
                        item.common
                            .keyframes
                            .values()
                            .flatten()
                            .map(|k| k.id.as_str()),
                    );
                }
            }
        }
        out.extend(self.bins.keys().map(String::as_str));
        out.extend(self.assets.keys().map(String::as_str));
        out.extend(self.styles.keys().map(String::as_str));
        out
    }
}

/// A new project (plan 4C Decision 9): timeline `tl1` "Timeline 1" at `rate` and
/// [`DEFAULT_RESOLUTION`], with video track `t1` "V1" and audio track `t2` "A1"; no bins,
/// assets, styles or font pins. It equals the upcast of 4B's rev-0 project. Fails with
/// `INVALID_RANGE` when `rate` is not positive.
pub fn new_project(id: String, name: String, rate: Rational) -> Result<Project, CoreError> {
    frame_duration(rate)?;
    Ok(Project {
        id,
        name,
        schema_version: SCHEMA_VERSION,
        rate,
        timelines: vec![Timeline {
            id: "tl1".to_string(),
            name: DEFAULT_TIMELINE_NAME.to_string(),
            rate,
            resolution: DEFAULT_RESOLUTION,
            markers: Vec::new(),
            tracks: vec![
                Track::new("t1", TrackKind::Video, "V1"),
                Track::new("t2", TrackKind::Audio, "A1"),
            ],
        }],
        bins: BTreeMap::new(),
        assets: BTreeMap::new(),
        styles: BTreeMap::new(),
        fonts: Fonts::default(),
        content_language: None,
        #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
        skew_probe: None,
    })
}

// Default tests for `skip_serializing_if`. Floats compare bit for bit: `-0.0` is not the
// default `0.0`, so it is written and reads back as itself.

pub(crate) fn is_false(b: &bool) -> bool {
    !*b
}

pub(crate) fn is_true(b: &bool) -> bool {
    *b
}

pub(crate) fn is_zero(x: &f64) -> bool {
    x.to_bits() == 0
}

pub(crate) fn is_one(x: &f64) -> bool {
    x.to_bits() == 1f64.to_bits()
}

pub(crate) fn is_zero_time(r: &Rational) -> bool {
    r.is_zero()
}

pub(crate) fn is_one_time(r: &Rational) -> bool {
    *r == Rational::from_int(1)
}

pub(crate) fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}
