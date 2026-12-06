//! The `fin-core` types a plugin uses, named one by one (arch D45, plugins §7.1; #311): the
//! model a snapshot hands a plugin (`Project` and what it is built of), the ops it hands back
//! (`Op` and every op's payload and mode types), time, and the error type. No glob and no
//! whole-crate re-export: this list is the plugin API's view of the model, recorded in
//! `public-api.json` and checked by `tests/public_api.rs`; a change of it needs a recorded
//! host-API change. There is no second copy of the model: these are `fin-core`'s own types.

// The project and the model it is built of.
pub use fin_core::{
    Anchor, Asset, AssetKind, AssetLocation, AssetRoot, AudioInfo, AudioParams, Bin, BlendMode,
    CaptionAnimation, CaptionBlock, CaptionBox, CaptionPosition, CaptionSource, CaptionStyle,
    Common, Crop, Curve, DEFAULT_RESOLUTION, DEFAULT_TIMELINE_NAME, DisplaySize, Effect, Fit,
    FontFace, FontFile, FontFormat, FontPin, FontSource, Fonts, FrameBlend, ImageInfo, Interp,
    Item, ItemBody, Keyframe, KindName, LottieInfo, LutInfo, MAX_IMAGE_DIMENSION, Marker, Mask,
    MaskEntry, MaskMode, MaskSource, MaskSpec, MatteChannel, ParamValue, Project, Resolution,
    Rotation, SCHEMA_VERSION, SafeArea, ShapeKind, ShapeMask, SlotSpec, Stroke, Timeline, Track,
    TrackKind, Transform, Transition, TransitionKind, TransitionKindName, VideoInfo, Word,
    new_project,
};
// The ops a plugin proposes, with their payload and mode types.
pub use fin_core::{
    AssetAdd, AssetHash, AssetMove, AssetReprobe, BinAdd, BinMove, BinRemove, CaptionMerge,
    CaptionSetStyle, CaptionSetText, CaptionSetWords, CaptionSplit, DeleteMode, Edge, EffectAdd,
    EffectMove, EffectRemove, EffectRestore, FontPinOp, FontRepin, FontUnpin, InsertMode,
    ItemDelete, ItemInsert, ItemLink, ItemMove, ItemRelink, ItemRemove, ItemRestore, ItemSlide,
    ItemSlip, ItemSplit, ItemTrim, ItemUnlink, KeyframeRemove, KeyframeRestore, KeyframeSet,
    MarkerAdd, MarkerRemove, MarkerSet, MaskAdd, MaskDrop, MaskMove, MaskRemove, MaskSet,
    MaskUpdate, Op, ParamSet, ProjectSetContentLanguage, SlideSides, StyleAdd, StyleRemove,
    StyleSet, StyleSetSafeArea, TimelineAdd, TimelineRemove, TimelineRestore, TimelineSet,
    TrackAdd, TrackCloseRange, TrackMove, TrackOpenRange, TrackRemove, TrackRestore, TrackSet,
    TransitionRemove, TransitionSet, TrimMode,
};
// A caption style's text (`CaptionStyle.text`).
pub use fin_core::layout::{Align, TextStyle};
// Time and errors.
pub use fin_core::{CoreError, Rational, frame_duration, ntsc_rate, parse_time};
