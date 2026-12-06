//! The writes' answers (arch D54 outputs, #325 Task 4b). Every composable write answers the
//! same delta, [`WriteOutput`], tagged by `kind` (`committed` or `planned`, #571): the commit's
//! `rev` (or `dryRun` for a plan), its `txId`,
//! `bindings` and `diff`, and `resolved`, the command's own part (`item::out`,
//! `caption::out`). `batch` and `apply` answer [`StepsOutput`]: `steps` lists each step's
//! part under its command name ([`BatchLine`], [`ApplyEdit`]), and a caption's font pins go on
//! the document. A step's part is `null` when a retry could neither plan it nor find the op it
//! made (`echo.rs`). `asset reprobe`, which the server commits, answers [`ReprobeOutput`];
//! `asset hash` and `asset relink` (arch D40), which the server commits as its system author,
//! answer [`HashOutput`] and [`RelinkOutput`].

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::caption::out as s;
use super::super::item::out as i;
use super::super::item::out::resolved;
use super::super::transcript::out as t;
use crate::registry_output::Deprecated;

/// What a write changed (`fin_core`'s `Diff`): its changes and shifts, op by op (`fin_core`'s
/// `Change` and `Shift`, stored types: the stored boundary, #740).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Diff {
    #[schemars(extend("x-stored" = true))]
    pub changes: Vec<fin_core::Change>,
    #[schemars(extend("x-stored" = true))]
    pub shifts: Vec<fin_core::Shift>,
}

/// One write command's answer: the commit, or with `--dry-run` the plan.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WriteOutput<R> {
    Committed(Committed<R>),
    Planned(Planned<R>),
}

/// A committed write: `rev` the record's. `bindings` maps each placeholder (`$clip`) to the
/// id the commit minted.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    rename_all = "camelCase",
    deny_unknown_fields,
    bound(deserialize = "R: Deserialize<'de>")
)]
pub struct Committed<R> {
    pub rev: u64,
    pub tx_id: String,
    pub bindings: BTreeMap<String, String>,
    pub diff: Diff,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub resolved: Option<R>,
}

/// A planned write (`--dry-run`, or offline): the ids a commit would mint.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    rename_all = "camelCase",
    deny_unknown_fields,
    bound(deserialize = "R: Deserialize<'de>")
)]
pub struct Planned<R> {
    pub dry_run: bool,
    pub tx_id: String,
    pub bindings: BTreeMap<String, String>,
    pub diff: Diff,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub resolved: Option<R>,
}

/// `batch`'s or `apply`'s answer: the commit, or with `--dry-run` the plan, of all its steps,
/// tagged by `kind` as [`WriteOutput`].
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StepsOutput<L> {
    Committed(CommittedSteps<L>),
    /// Every step a transcript builder that changes nothing (plan 8C owner question 8 (a)):
    /// nothing committed, `rev` the head as read.
    Noop(NoopSteps<L>),
    Planned(PlannedSteps<L>),
}

/// The steps of a `batch` or `apply` none of which changes anything.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoopSteps<L> {
    pub rev: u64,
    /// Each step's part, in order.
    pub steps: Vec<L>,
}

/// The steps' commit; `fonts`, the pins planned for their captions and styles.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommittedSteps<L> {
    pub rev: u64,
    pub tx_id: String,
    pub bindings: BTreeMap<String, String>,
    pub diff: Diff,
    /// Each step's part, in order.
    pub steps: Vec<L>,
    #[serde(default)]
    pub fonts: Option<s::FontsEcho>,
}

/// The steps' plan.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlannedSteps<L> {
    pub dry_run: bool,
    pub tx_id: String,
    pub bindings: BTreeMap<String, String>,
    pub diff: Diff,
    /// Each step's part, in order.
    pub steps: Vec<L>,
    #[serde(default)]
    pub fonts: Option<s::FontsEcho>,
}

/// `fin batch`.
pub type BatchOutput = StepsOutput<BatchLine>;
/// `fin apply`.
pub type ApplyOutput = StepsOutput<ApplyEdit>;

/// A `batch` line's result: its number, its command's current name and its part;
/// `deprecated` when the line named the command by a live alias.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "C: Deserialize<'de>, R: Deserialize<'de>")
)]
#[schemars(rename = "Line_{C}")]
pub struct Line<C, R> {
    pub line: usize,
    pub cmd: C,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub resolved: Option<R>,
    #[serde(default)]
    pub deprecated: Option<Deprecated>,
}

/// An `apply` edit's result: [`Line`] numbered by the edit's `index`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "C: Deserialize<'de>, R: Deserialize<'de>")
)]
#[schemars(rename = "Edit_{C}")]
pub struct Edit<C, R> {
    pub index: usize,
    pub cmd: C,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub resolved: Option<R>,
    #[serde(default)]
    pub deprecated: Option<Deprecated>,
}

/// An `apply` paper edit's `cmd`: `paper` (plan 7G Decision 8; not a `batch` line).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub enum PaperCmd {
    #[serde(rename = "paper")]
    Is,
}

/// Each composable command: its step's `cmd` (a one-value type) and its part.
macro_rules! steps {
    ($($variant:ident $marker:ident $cmd:literal => $ty:ty,)*) => {
        $(
            #[doc = concat!("A step's `cmd`: `", $cmd, "`.")]
            #[derive(Debug, Serialize, Deserialize, JsonSchema)]
            pub enum $marker {
                #[serde(rename = $cmd)]
                Is,
            }
        )*

        /// One `batch` line's result, by its command.
        #[derive(Debug, Serialize, Deserialize, JsonSchema)]
        #[serde(untagged)]
        pub enum BatchLine {
            $($variant(Line<$marker, $ty>),)*
        }

        /// One `apply` edit's result, by its command.
        #[derive(Debug, Serialize, Deserialize, JsonSchema)]
        #[serde(untagged)]
        pub enum ApplyEdit {
            $($variant(Edit<$marker, $ty>),)*
            /// A paper edit (plan 7G Decision 8): `transcript.cut|keep`'s part.
            Paper(Edit<PaperCmd, t::PaperEdit>),
        }

        /// The commands a step is typed for: exactly the composable rows
        /// (`registry_rows_tests.rs`).
        #[cfg(test)]
        pub const STEP_CMDS: &[&str] = &[$($cmd,)*];
    };
}

steps! {
    AssetAdd AssetAddCmd "asset.add" => i::AssetAdd,
    AssetUpdate AssetUpdateCmd "asset.update" => i::AssetUpdate,
    AssetMove AssetMoveCmd "asset.move" => i::AssetMove,
    AssetRemove AssetRemoveCmd "asset.remove" => i::AssetRemove,
    ClipInsert ClipInsertCmd "clip.insert" => i::ClipInsert,
    ClipTrim ClipTrimCmd "clip.trim" => i::ClipTrim,
    ClipDelete ClipDeleteCmd "clip.delete" => i::ClipDelete,
    ImageInsert ImageInsertCmd "image.insert" => i::ImageInsert,
    GraphicInsert GraphicInsertCmd "graphic.insert" => i::GraphicInsert,
    ItemInsert ItemInsertCmd "item.insert" => i::ItemInsert,
    ItemMove ItemMoveCmd "item.move" => i::ItemMove,
    ItemSplit ItemSplitCmd "item.split" => i::ItemSplit,
    ItemDelete ItemDeleteCmd "item.delete" => i::ItemDelete,
    ItemTrim ItemTrimCmd "item.trim" => i::ItemTrim,
    ItemSlip ItemSlipCmd "item.slip" => i::ItemSlip,
    ItemSlide ItemSlideCmd "item.slide" => i::ItemSlide,
    ItemLink ItemLinkCmd "item.link" => i::ItemLink,
    ItemUnlink ItemUnlinkCmd "item.unlink" => i::ItemUnlink,
    TransitionSet TransitionSetCmd "transition.set" => i::TransitionSet,
    TransitionRemove TransitionRemoveCmd "transition.remove" => i::TransitionRemove,
    TrackAdd TrackAddCmd "track.add" => i::TrackAdd,
    TrackRemove TrackRemoveCmd "track.remove" => i::TrackRemove,
    TrackMove TrackMoveCmd "track.move" => i::TrackMove,
    TrackSet TrackSetCmd "track.set" => i::TrackSet,
    TimelineAdd TimelineAddCmd "timeline.add" => i::TimelineAdd,
    TimelineSet TimelineSetCmd "timeline.set" => i::TimelineSet,
    TimelineRemove TimelineRemoveCmd "timeline.remove" => i::TimelineRemove,
    ProjectSet ProjectSetCmd "project.set" => i::ProjectSet,
    MarkerAdd MarkerAddCmd "marker.add" => i::MarkerAdd,
    MarkerSet MarkerSetCmd "marker.set" => i::MarkerSet,
    MarkerRemove MarkerRemoveCmd "marker.remove" => i::MarkerRemove,
    BinAdd BinAddCmd "bin.add" => i::BinAdd,
    BinMove BinMoveCmd "bin.move" => i::BinMove,
    BinRemove BinRemoveCmd "bin.remove" => i::BinRemove,
    ParamSet ParamSetCmd "param.set" => s::ParamSet,
    KeyframeSet KeyframeSetCmd "keyframe.set" => s::KeyframeSet,
    KeyframeRemove KeyframeRemoveCmd "keyframe.remove" => s::KeyframeRemove,
    EffectAdd EffectAddCmd "effect.add" => s::EffectAdd,
    EffectRemove EffectRemoveCmd "effect.remove" => s::EffectRemove,
    EffectMove EffectMoveCmd "effect.move" => s::EffectMove,
    MaskSet MaskSetCmd "mask.set" => s::MaskSet,
    MaskRemove MaskRemoveCmd "mask.remove" => s::MaskRemove,
    MaskAdd MaskAddCmd "mask.add" => s::MaskAdd,
    MaskUpdate MaskUpdateCmd "mask.update" => s::MaskUpdate,
    MaskMove MaskMoveCmd "mask.move" => s::MaskMove,
    MaskDrop MaskDropCmd "mask.drop" => s::MaskDrop,
    CaptionImport CaptionImportCmd "caption.import" => s::CaptionImport,
    CaptionSetText CaptionSetTextCmd "caption.set-text" => s::CaptionSetText,
    CaptionSplit CaptionSplitCmd "caption.split" => s::CaptionSplit,
    CaptionMerge CaptionMergeCmd "caption.merge" => s::CaptionMerge,
    CaptionStyle CaptionStyleCmd "caption.style" => s::CaptionStyle,
    CaptionResync CaptionResyncCmd "caption.resync" => t::CaptionResync,
    TranscriptCut TranscriptCutCmd "transcript.cut" => t::PaperEdit,
    TranscriptKeep TranscriptKeepCmd "transcript.keep" => t::PaperEdit,
    StyleAdd StyleAddCmd "style.add" => s::StyleAdd,
    StyleSet StyleSetCmd "style.set" => s::StyleSet,
    StyleRemove StyleRemoveCmd "style.remove" => s::StyleRemove,
    FontsPin FontsPinCmd "fonts.pin" => super::super::fonts::out::FontsPin,
    FontsRepin FontsRepinCmd "fonts.repin" => super::super::fonts::out::FontsRepin,
    FontsUnpin FontsUnpinCmd "fonts.unpin" => super::super::fonts::out::FontsUnpin,
}

/// `fin asset reprobe`: the server's probe of the asset's file (`video` and `audio`,
/// `fin_core`'s stream info; `deep`, the worker's decode probe with `--deep`), and its
/// commit, the head it left `unchanged`, or the plan; `kind` says which (#571).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ReprobeOutput {
    Committed(ReprobeCommitted),
    Unchanged(ReprobeUnchanged),
    Planned(ReprobePlanned),
}

/// The probe's fields, then the outcome's.
macro_rules! reprobe {
    ($($(#[$doc:meta])* $name:ident { $($body:tt)* })*) => {
        resolved! {$(
            $(#[$doc])*
            $name {
                pub asset: String,
                /// The model's stored stream info (its `display` keeps its stored name): the
                /// stored boundary (#740).
                #[serde(default)]
                #[schemars(extend("x-stored" = true))]
                pub video: Option<fin_core::VideoInfo>,
                #[serde(default)]
                pub audio: Option<fin_core::AudioInfo>,
                /// `media.probeDeep`'s answer, as `fin media probe` prints it.
                #[serde(default)]
                pub deep: Option<crate::commands::media_caps::out::ProbeOutput>,
                $($body)*
            }
        )*}
    };
}

reprobe! {
    /// The streams recorded: the commit (or the earlier one its key names).
    ReprobeCommitted {
        pub rev: u64,
        pub tx_id: String,
    }

    /// The streams the model holds already: nothing committed, `rev` the head's.
    ReprobeUnchanged {
        pub unchanged: bool,
        pub rev: u64,
    }

    /// `--dry-run`: nothing committed.
    ReprobePlanned {
        pub dry_run: bool,
    }
}

/// `fin asset hash` (arch D40): `{asset, job}` (the job hashing it), `{asset, contentHash,
/// unchanged: true}` when the record already holds the hash, or with `--wait` `{asset,
/// contentHash, job?}` once the server recorded it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HashOutput {
    pub asset: String,
    #[serde(default)]
    pub content_hash: Option<String>,
    #[serde(default)]
    pub unchanged: Option<bool>,
    #[serde(default)]
    pub job: Option<String>,
}

/// `fin asset relink` (arch D40): `{asset, relinked: true, location, fingerprint, rev, txId}`,
/// or `{asset, unchanged: true}` for an asset that is not `legacy`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RelinkOutput {
    pub asset: String,
    #[serde(default)]
    pub relinked: Option<bool>,
    #[serde(default)]
    pub unchanged: Option<bool>,
    #[serde(default)]
    pub location: Option<fin_core::AssetLocation>,
    #[serde(default)]
    pub fingerprint: Option<String>,
    #[serde(default)]
    pub rev: Option<u64>,
    #[serde(default)]
    pub tx_id: Option<String>,
}
