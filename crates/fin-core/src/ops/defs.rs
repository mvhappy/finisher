//! The `Op` enum and its payload and helper types.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{
    AssetKind, AssetLocation, AudioInfo, FontFile, ImageInfo, LottieInfo, LutInfo, VideoInfo,
};
use crate::ops::bin_add::BinAdd;
use crate::ops::bin_move::BinMove;
use crate::ops::bin_remove::BinRemove;
use crate::ops::caption_split::CaptionSplit;
use crate::ops::effect_add::EffectAdd;
use crate::ops::effect_move::EffectMove;
use crate::ops::effect_remove::EffectRemove;
use crate::ops::effect_restore::EffectRestore;
use crate::ops::keyframe_remove::KeyframeRemove;
use crate::ops::keyframe_restore::KeyframeRestore;
use crate::ops::keyframe_set::KeyframeSet;
use crate::ops::marker_add::MarkerAdd;
use crate::ops::marker_remove::MarkerRemove;
use crate::ops::marker_set::MarkerSet;
use crate::ops::mask_add::MaskAdd;
use crate::ops::mask_drop::MaskDrop;
use crate::ops::mask_move::MaskMove;
use crate::ops::mask_remove::MaskRemove;
use crate::ops::mask_set::MaskSet;
use crate::ops::mask_update::MaskUpdate;
use crate::ops::param_set::ParamSet;
use crate::ops::project_set_content_language::ProjectSetContentLanguage;
use crate::ops::style_set_safe_area::StyleSetSafeArea;
use crate::ops::timeline_add::TimelineAdd;
use crate::ops::timeline_remove::TimelineRemove;
use crate::ops::timeline_restore::TimelineRestore;
use crate::ops::timeline_set::TimelineSet;
use crate::ops::track_add::TrackAdd;
use crate::ops::track_close_range::TrackCloseRange;
use crate::ops::track_move::TrackMove;
use crate::ops::track_open_range::TrackOpenRange;
use crate::ops::track_remove::TrackRemove;
use crate::ops::track_restore::TrackRestore;
use crate::ops::track_set::TrackSet;
use crate::ops::{asset_hash::AssetHash, asset_move::AssetMove};
use crate::ops::{asset_reprobe::AssetReprobe, asset_update::AssetUpdate};
use crate::ops::{caption_merge::CaptionMerge, caption_set_style::CaptionSetStyle};
use crate::ops::{caption_set_text::CaptionSetText, caption_set_words::CaptionSetWords};
use crate::ops::{font_pin::FontPinOp, font_repin::FontRepin, font_unpin::FontUnpin};
use crate::ops::{style_add::StyleAdd, style_remove::StyleRemove, style_set::StyleSet};
use crate::time::Rational;

pub use crate::ops::defs_items::{
    DeleteMode, Edge, InsertMode, ItemDelete, ItemInsert, ItemLink, ItemMove, ItemRelink,
    ItemRemove, ItemRestore, ItemSlide, ItemSlip, ItemSplit, ItemTrim, ItemUnlink, SlideSides,
    TransitionRemove, TransitionSet, TrimMode,
};

/// A primitive edit operation, tagged by `op`.
///
/// `clip.insert`, `clip.trim` and `clip.delete` are client aliases of the `item.*` ops (plan 4C
/// Decision 6): [`crate::normalize`] rewrites them before a commit, so a stored transaction
/// never holds one, and internal and replay applies refuse them (`INVALID_OP`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all_fields = "camelCase")]
pub enum Op {
    /// Adds an asset. `id` is a `$name` placeholder bound to a new `a<n>` id.
    #[serde(rename = "asset.add")]
    AssetAdd(Box<AssetAdd>),
    /// Places an item on a track at `at`.
    #[serde(rename = "item.insert")]
    ItemInsert(Box<ItemInsert>),
    /// Moves one edge of an item by `delta` seconds.
    #[serde(rename = "item.trim")]
    ItemTrim(ItemTrim),
    /// Takes an item off its track.
    #[serde(rename = "item.delete")]
    ItemDelete(ItemDelete),
    /// Moves an item's source under it (`sourceIn`), keeping its timeline place.
    #[serde(rename = "item.slip")]
    ItemSlip(ItemSlip),
    /// Cuts an item in two at `offset`; the right part gets a new id.
    #[serde(rename = "item.split")]
    ItemSplit(ItemSplit),
    /// Moves an item (and its link group) to a track and position.
    #[serde(rename = "item.move")]
    ItemMove(ItemMove),
    /// Moves an item between its neighbours, trimming them.
    #[serde(rename = "item.slide")]
    ItemSlide(ItemSlide),
    /// Makes items one link group.
    #[serde(rename = "item.link")]
    ItemLink(ItemLink),
    /// Dissolves a link group.
    #[serde(rename = "item.unlink")]
    ItemUnlink(ItemUnlink),
    /// Creates or updates the transition at a cut.
    #[serde(rename = "transition.set")]
    TransitionSet(TransitionSet),
    /// Takes a transition off its track.
    #[serde(rename = "transition.remove")]
    TransitionRemove(TransitionRemove),
    /// Adds an empty track to a timeline.
    #[serde(rename = "track.add")]
    TrackAdd(TrackAdd),
    /// Takes a track off its timeline (with its items when `withItems`).
    #[serde(rename = "track.remove")]
    TrackRemove(TrackRemove),
    /// Moves a track to another place in its timeline's compositing order.
    #[serde(rename = "track.move")]
    TrackMove(TrackMove),
    /// Sets (or, with no `value`, resets) one setting of a track.
    #[serde(rename = "track.set")]
    TrackSet(TrackSet),
    /// Adds an empty timeline.
    #[serde(rename = "timeline.add")]
    TimelineAdd(TimelineAdd),
    /// Sets (or, with no `value`, resets) one setting of a timeline.
    #[serde(rename = "timeline.set")]
    TimelineSet(TimelineSet),
    /// Takes a timeline off the project with everything on it.
    #[serde(rename = "timeline.remove")]
    TimelineRemove(TimelineRemove),
    /// Adds a marker to a timeline.
    #[serde(rename = "marker.add")]
    MarkerAdd(MarkerAdd),
    /// Sets (or, with no `value`, clears) one field of a marker.
    #[serde(rename = "marker.set")]
    MarkerSet(MarkerSet),
    /// Takes a marker off its timeline.
    #[serde(rename = "marker.remove")]
    MarkerRemove(MarkerRemove),
    /// Adds a bin.
    #[serde(rename = "bin.add")]
    BinAdd(BinAdd),
    /// Puts a bin inside another one, or at the top.
    #[serde(rename = "bin.move")]
    BinMove(BinMove),
    /// Takes an empty bin off the project.
    #[serde(rename = "bin.remove")]
    BinRemove(BinRemove),
    /// Puts an asset in a bin, or at the top.
    #[serde(rename = "asset.move")]
    AssetMove(AssetMove),
    /// Replaces a media asset's video and audio with a fresh probe's (schema 5).
    #[serde(rename = "asset.reprobe")]
    AssetReprobe(Box<AssetReprobe>),
    /// Replaces an asset's file in place: same id, new location, fingerprint and probe fields
    /// (schema 8).
    #[serde(rename = "asset.update")]
    AssetUpdate(Box<AssetUpdate>),
    /// Sets an asset's whole-file hash, for the file its fingerprint names (schema 9).
    #[serde(rename = "asset.hash")]
    AssetHash(AssetHash),
    /// Internal (inverse of `track.remove`): puts a whole track back.
    #[serde(rename = "track.restore")]
    TrackRestore(Box<TrackRestore>),
    /// Internal (inverse of `timeline.remove`): puts a whole timeline back.
    #[serde(rename = "timeline.restore")]
    TimelineRestore(Box<TimelineRestore>),
    /// Removes an unused asset (also the inverse of `asset.add`).
    #[serde(rename = "asset.remove")]
    AssetRemove { id: String },
    /// Internal (inverse of `item.insert`): removes an item.
    #[serde(rename = "item.remove")]
    ItemRemove(ItemRemove),
    /// Internal (inverse of `item.delete`/`item.remove`): puts an item back at its `start`.
    #[serde(rename = "item.restore")]
    ItemRestore(Box<ItemRestore>),
    /// Sets (or, with no `value`, resets) one registry parameter of an item.
    #[serde(rename = "param.set")]
    ParamSet(ParamSet),
    /// Adds an effect to an item; `id` is a `$name` placeholder bound to a new `fx<n>` id.
    #[serde(rename = "effect.add")]
    EffectAdd(EffectAdd),
    /// Takes an effect (and the keyframes of its params) off an item.
    #[serde(rename = "effect.remove")]
    EffectRemove(EffectRemove),
    /// Moves an effect to another index of its item's effect list.
    #[serde(rename = "effect.move")]
    EffectMove(EffectMove),
    /// Sets a keyframe of an item's parameter, by key id (or, from clients, by time): edits,
    /// moves or inserts it.
    #[serde(rename = "keyframe.set")]
    KeyframeSet(Box<KeyframeSet>),
    /// Removes a keyframe of an item's parameter, by key id (or, from clients, by time).
    #[serde(rename = "keyframe.remove")]
    KeyframeRemove(KeyframeRemove),
    /// Internal (inverse of `keyframe.remove`): puts a keyframe back under its id.
    #[serde(rename = "keyframe.restore")]
    KeyframeRestore(Box<KeyframeRestore>),
    /// Internal (inverse of `effect.remove`): puts an effect and its keyframes back.
    #[serde(rename = "effect.restore")]
    EffectRestore(Box<EffectRestore>),
    /// Adds a project caption style; `id` is a `$name` placeholder bound to a new `st<n>` id.
    #[serde(rename = "style.add")]
    StyleAdd(StyleAdd),
    /// Sets (or, with no `value`, resets) one path of a project caption style.
    #[serde(rename = "style.set")]
    StyleSet(StyleSet),
    /// Takes an unused project caption style off the project.
    #[serde(rename = "style.remove")]
    StyleRemove(StyleRemove),
    /// Sets (or, with no `area`, clears) a project caption style's copied safe area.
    #[serde(rename = "style.setSafeArea")]
    StyleSetSafeArea(StyleSetSafeArea),
    /// Pins a font face to an exact file by SHA-256.
    #[serde(rename = "font.pin")]
    FontPin(FontPinOp),
    /// Drops an unused font pin.
    #[serde(rename = "font.unpin")]
    FontUnpin(FontUnpin),
    /// Points a pinned font face at another file.
    #[serde(rename = "font.repin")]
    FontRepin(FontRepin),
    /// Gives a caption new text, keeping the times of the words that match.
    #[serde(rename = "caption.setText")]
    CaptionSetText(CaptionSetText),
    /// Internal (inverse of the caption edits): sets a caption's words exactly.
    #[serde(rename = "caption.setWords")]
    CaptionSetWords(CaptionSetWords),
    /// Cuts a caption in two before a word; the right part gets a new id.
    #[serde(rename = "caption.split")]
    CaptionSplit(CaptionSplit),
    /// Joins a caption with the next caption on its track.
    #[serde(rename = "caption.merge")]
    CaptionMerge(CaptionMerge),
    /// Gives a caption another style, and optionally new overrides.
    #[serde(rename = "caption.setStyle")]
    CaptionSetStyle(CaptionSetStyle),
    /// Sets or replaces an item's whole mask (its matte, feather, choke and invert).
    #[serde(rename = "mask.set")]
    MaskSet(MaskSet),
    /// Takes an item's mask (and the keyframes of its params) off.
    #[serde(rename = "mask.remove")]
    MaskRemove(MaskRemove),
    /// Takes the time `[from, to)` out of a track, closing the gap (schema 11).
    #[serde(rename = "track.closeRange")]
    TrackCloseRange(TrackCloseRange),
    /// Internal (inverse of `track.closeRange`): opens empty time on a track at `at`.
    #[serde(rename = "track.openRange")]
    TrackOpenRange(TrackOpenRange),
    /// Adds an entry to an item's mask list (schema 12): a matte, a shape or a track matte.
    #[serde(rename = "mask.add")]
    MaskAdd(Box<MaskAdd>),
    /// Replaces the source of an entry of an item's mask list.
    #[serde(rename = "mask.update")]
    MaskUpdate(Box<MaskUpdate>),
    /// Moves an entry of an item's mask list to another index.
    #[serde(rename = "mask.move")]
    MaskMove(MaskMove),
    /// Takes an entry (and the keyframes of its params) off an item's mask list.
    #[serde(rename = "mask.drop")]
    MaskDrop(MaskDrop),
    /// Points a clip or image item at another asset of the same kind, keeping everything else.
    #[serde(rename = "item.relink")]
    ItemRelink(ItemRelink),
    /// Sets the project's content language, or returns it to unset (schema 15).
    #[serde(rename = "project.setContentLanguage")]
    ProjectSetContentLanguage(ProjectSetContentLanguage),
    /// Client alias of `item.insert` of a clip in ripple mode.
    #[serde(rename = "clip.insert")]
    ClipInsert {
        id: String,
        track: String,
        // Timeline position in seconds: a clip boundary, a gap, or at/after the track end.
        at: Rational,
        asset: String,
        // Offset into the asset, in seconds.
        source_in: Rational,
        // Clip length in seconds; at least one frame.
        duration: Rational,
    },
    /// Client alias of `item.trim` in ripple mode.
    #[serde(rename = "clip.trim")]
    ClipTrim {
        clip: String,
        edge: Edge,
        // Seconds; positive moves the edge later.
        delta: Rational,
    },
    /// Client alias of `item.delete` in ripple mode.
    #[serde(rename = "clip.delete")]
    ClipDelete { clip: String },
    /// Sets the project's `skewProbe` (test-only, #317: the synthetic model step).
    #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
    #[serde(rename = "skew.probe")]
    SkewProbe(crate::ops::skew_probe::SkewProbeOp),
}

/// `asset.add`: what probing found, by kind (plan 4C Task 7). Each kind carries its own
/// fields and none of the others': `media` a positive `duration` and its `video`/`audio`
/// streams; `image` and `svg` an `image`; `lottieTemplate` a positive `duration` and `lottie`;
/// `font` a `font` (with its whole-file SHA-256); `lut` a `lut`. The file is named by
/// `location`, `fingerprint` and, when hashed at probe, `contentHash` (schema 9, arch D40).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetAdd {
    pub id: String,
    /// `media` when absent: a sub-project 4B (schema 1) `asset.add` names no kind.
    #[serde(default = "media")]
    pub kind: AssetKind,
    // No doc comment: a `$ref` with a sibling `description` is inlined.
    pub location: AssetLocation,
    /// From a client `fp2:` or `blake3:` and 64 lowercase hex; `fp1:` from replay and
    /// internal applies only.
    pub fingerprint: String,
    /// The whole file's BLAKE3, `blake3:` and 64 lowercase hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub content_hash: Option<String>,
    // Length in seconds (media, animated templates).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Rational")]
    pub duration: Option<Rational>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "VideoInfo")]
    pub video: Option<VideoInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "AudioInfo")]
    pub audio: Option<AudioInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ImageInfo")]
    pub image: Option<ImageInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "LottieInfo")]
    pub lottie: Option<LottieInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "FontFile")]
    pub font: Option<FontFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "LutInfo")]
    pub lut: Option<LutInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub bin: Option<String>,
}

fn media() -> AssetKind {
    AssetKind::Media
}

impl AssetAdd {
    /// A media asset with the given streams and nothing else.
    pub fn media(
        id: impl Into<String>,
        location: AssetLocation,
        duration: Rational,
        video: Option<VideoInfo>,
        audio: Option<AudioInfo>,
        fingerprint: impl Into<String>,
    ) -> AssetAdd {
        AssetAdd {
            id: id.into(),
            kind: AssetKind::Media,
            location,
            fingerprint: fingerprint.into(),
            content_hash: None,
            duration: Some(duration),
            video,
            audio,
            image: None,
            lottie: None,
            font: None,
            lut: None,
            bin: None,
        }
    }
}

impl From<AssetAdd> for Op {
    fn from(op: AssetAdd) -> Op {
        Op::AssetAdd(Box::new(op))
    }
}
