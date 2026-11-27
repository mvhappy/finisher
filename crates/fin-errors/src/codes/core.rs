//! The core feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there. The kernel's details types live in fin-core beside what raises them
//! (`fin_core::details`, errors plan Task 4a); the rest are here.

use fin_core::details::{captions, conflict, edits, ids, ops, params, time};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

#[path = "core/io.rs"]
mod io;

const F: &str = "core";

pub const CODES: &[Entry] = &[
    Entry::typed::<time::InvalidTime>(F, Validation),
    Entry::typed::<time::TimeOverflow>(F, Validation),
    Entry::typed::<ids::NotFoundDetails>(F, Validation),
    // Open (#323 Task 4a): sites name keys at run time (fin-node's `parse_count` sends
    // `{<name>: n}`, the server's look `{<side>: v}`), and `min`/`max` are numbers at most sites
    // but rational strings at `item.split`'s (`min: "0"`, `max: <duration>`).
    Entry::open(F, "INVALID_RANGE", Validation),
    Entry::typed::<edits::InsertInsideClip>(F, Validation),
    Entry::typed::<edits::TrackKindMismatch>(F, Validation),
    Entry::typed::<ids::UnboundPlaceholder>(F, Validation),
    Entry::typed::<ids::DuplicatePlaceholder>(F, Validation),
    Entry::typed::<ops::InvalidOp>(F, Validation),
    Entry::typed::<ids::DuplicateId>(F, Validation),
    // A name the rules refuse: an empty or whitespace-only project name, or a branch or
    // checkpoint name outside `[A-Za-z0-9._-]{1,64}` (4B Decision 11).
    Entry::typed::<ids::InvalidName>(F, Validation),
    // A path the server got was relative or had `.`/`..` segments (`details.field`).
    Entry::typed::<io::InvalidPath>(F, Validation),
    Entry::typed::<edits::ClipOverlap>(F, Validation),
    Entry::typed::<edits::ClipEmpty>(F, Validation),
    Entry::typed::<edits::ClipNegative>(F, Validation),
    // Edits (sub-project 4C): an item op on a locked track (Decision 26); an overwrite
    // strictly inside one item (split it first); a roll with no touching neighbour; a link of
    // an item in a group already; a slide with no room; a ripple move inside the item itself;
    // a transition without the source it reads past the cut, at a cut that has one, or left
    // invalid (replay).
    Entry::typed::<edits::TrackLocked>(F, Validation),
    Entry::typed::<edits::OverwriteSplitsItem>(F, Validation),
    Entry::typed::<edits::NotAdjacent>(F, Validation),
    Entry::typed::<edits::AlreadyLinked>(F, Validation),
    Entry::typed::<edits::SlideBlocked>(F, Validation),
    Entry::typed::<edits::MoveIntoItself>(F, Validation),
    // A link group's moves meeting on one track (4C Tasks 9–10 review).
    Entry::typed::<edits::LinkLegsOverlap>(F, Validation),
    Entry::typed::<edits::TransitionNoHandles>(F, Validation),
    Entry::typed::<edits::TransitionExists>(F, Validation),
    Entry::typed::<edits::TransitionInvalid>(F, Validation),
    // Structure (sub-project 4C Task 12): a track removal of a track holding items without
    // `withItems`; a rate change of a timeline holding items; a removal of a timeline a nested
    // item shows. Settings: an unknown path; a value of the wrong shape.
    Entry::typed::<edits::TrackNotEmpty>(F, Validation),
    Entry::typed::<edits::TimelineNotEmpty>(F, Validation),
    Entry::typed::<edits::TimelineNested>(F, Validation),
    Entry::typed::<params::ParamUnknown>(F, Validation),
    Entry::typed::<params::ParamWrongType>(F, Validation),
    // Settings and animation (sub-project 4C Tasks 11 and 14): a graphic slot its template
    // lacks; a static set of a path keyframes animate; a keyframe on a path that cannot be
    // animated.
    Entry::typed::<params::SlotUnknown>(F, Validation),
    Entry::typed::<params::ParamAnimated>(F, Validation),
    Entry::typed::<params::ParamNotAnimatable>(F, Validation),
    // Stable keyframe ids (sub-project 4 §5.12): a key set or moved to a time another key of
    // the path holds.
    Entry::typed::<params::KeyframeExists>(F, Validation),
    // Library (sub-project 4C Task 13): a removal of a bin holding assets or bins; a bin
    // moved into itself or a bin inside it.
    Entry::typed::<edits::BinNotEmpty>(F, Validation),
    Entry::typed::<edits::BinCycle>(F, Validation),
    // Evaluation (sub-project 4C Tasks 15–16) and nested inserts and restores (6D Task 6): a
    // timeline nesting itself or nesting more than 16 deep (the root counted); nested items
    // holding more than 10,000 layers at once.
    Entry::typed::<edits::NestedCycle>(F, Validation),
    Entry::typed::<edits::NestedTooLarge>(F, Validation),
    Entry::typed::<ids::InvalidId>(F, Validation),
    Entry::typed::<ids::BindingsMismatch>(F, Validation),
    // Fonts (sub-project 4C): a file `fin_text::font_info` cannot read as a font; a SHA-256,
    // family or entry the font catalog does not list; a catalog breaking a gate rule
    // (`details.rule`, `details.path`).
    // Open: every site sends `{}` (the Effect generator has no form for an empty closed object).
    Entry::open(F, "FONT_INVALID", Validation),
    Entry::typed::<captions::FontNotInCatalog>(F, Validation),
    Entry::typed::<captions::FontCatalogInvalid>(F, Validation),
    // Captions (sub-project 4C Task 18): a removal of a style a caption uses; a pin of a face
    // already pinned to another file (`fix`: repin); an unpin of a face a style or caption
    // uses; an SRT file breaking the format (`details.line`).
    Entry::typed::<captions::StyleInUse>(F, Validation),
    Entry::typed::<captions::FontPinned>(F, Validation),
    Entry::typed::<captions::FontInUse>(F, Validation),
    Entry::typed::<captions::SrtInvalid>(F, Validation),
    // A caption laid out from its pinned fonts overflows its style's lines or safe zone
    // (sub-project 4C Tasks 19–20: checked once at the end of a transaction).
    Entry::typed::<captions::CaptionOverflow>(F, Validation),
    // A caption item would hold more than `fin_core::captions::MAX_CAPTION_WORDS` (5,000)
    // words (`details.item`, `words`, `max`, `opIndex`; review finding #14).
    Entry::typed::<captions::CaptionTooLong>(F, Validation),
    // Masks (arch D47, #314): track mattes that read each other; a removal of a matte track.
    Entry::typed::<MaskCycle>(F, Validation),
    Entry::typed::<MaskSourceInUse>(F, Validation),
    Entry::typed::<conflict::ConflictDetails>(F, Conflict),
    // An agent's undo, redo or copy whose item lost both neighbours (owner decision 2026-11-09,
    // SP4 §4.3): it arrives as `CONFLICT {reason: NEIGHBOURS_GONE}` (nothing changed; read the
    // head and place the item yourself); listed so the reason maps to exit 4 as a code too.
    // Open: never raised as a code (the conflict is `CONFLICT`'s, whose details it would take).
    Entry::open(F, "NEIGHBOURS_GONE", Conflict),
    // Anything a row does not name, and every bug (spec §19).
    // Open: the catch-all; a relay turns a failure it does not know (a Node or SQLite error, a
    // worker's, a mixer's, a panic) into `INTERNAL` with that failure's own details.
    Entry::open(F, "INTERNAL", Internal),
    // A file or folder the server or a crate reads or writes failed underneath (a staged asset,
    // a job directory, media I/O). Raised before the catalogue knew it; admitted untyped (#323).
    Entry::typed::<io::IoError>(F, Internal),
    Entry::typed::<PendingFull>(F, Unavailable),
    Entry::typed::<PendingDropped>(F, Conflict),
    Entry::typed::<TransientTooLarge>(F, Usage),
    Entry::typed::<RevGap>(F, Conflict),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::typed::<io::InvalidArgument>(F, Internal),
    Entry::typed::<ids::InvalidPatch>(F, Internal),
    // Open: its one site (a test hook) sends `{}`.
    Entry::open(F, "INVALID_TX", Internal),
    Entry::typed::<captions::SrtEmptyCue>(F, Internal),
    Entry::typed::<captions::SrtOverlapTrimmed>(F, Internal),
    Entry::typed::<captions::SrtShortCue>(F, Internal),
];

/// `PENDING_FULL` (arch D50, #321): the client's core refused a proposal because its queue of
/// pending transactions would pass a bound (`fin-wasm` `core::pending`: 64 transactions, 1 MiB
/// of op JSON). It drains as the server answers: propose again then. Also why a queued tx is
/// dropped behind a sent one held past 4,096 records (#586), and why a new drag overlay is
/// refused while 8 are set (`core::transient`; nothing changes): clear one, then set it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PendingFull {
    /// The bound.
    pub limit: u64,
    /// What the queue would hold with the proposal.
    pub have: u64,
    /// What is counted: `transactions`, `bytes` of op JSON as proposed, or `records` applied
    /// since the frame of a held queue, or drag `overlays` set.
    pub what: PendingFullWhat,
}

/// What [`PendingFull`] counts.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PendingFullWhat {
    Transactions,
    Bytes,
    Records,
    Overlays,
}

impl Details for PendingFull {
    const CODE: &'static str = "PENDING_FULL";
}

/// `PENDING_DROPPED` (arch D50, #321): a pending edit of the client's queue
/// (`@finisher/preview`'s `PendingQueue`) was dropped **before it was sent**, so the server never
/// saw it and proposing it again is safe: the branch was read again (`resync`; `cause` the code
/// that forced it), its history changed (`historyChanged`), or the user withdrew it
/// (`withdrawn`). Never a sent edit's: that one settles with the server's own answer. A reader
/// takes a `reason` it does not know as a drop of either kind.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PendingDropped {
    /// Why it was dropped.
    pub reason: PendingDroppedReason,
    /// The code that forced the new read (`REPLAY_FAILED`, `REV_GAP`, `HISTORY_REWOUND`,
    /// `REV_UNAVAILABLE`, …), when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

/// Why [`PendingDropped`] dropped an edit.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PendingDroppedReason {
    Resync,
    HistoryChanged,
    Withdrawn,
}

impl Details for PendingDropped {
    const CODE: &'static str = "PENDING_DROPPED";
}

/// `TRANSIENT_TOO_LARGE` (arch D50, #321): a drag's transient overlay (`fin-wasm`
/// `core::transient`) holds more than 16 ops or 16 KiB of op JSON. It never fits on a retry:
/// describe the drag with fewer ops. Nothing changed.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransientTooLarge {
    /// The bound.
    pub limit: u64,
    /// What the overlay holds.
    pub have: u64,
    /// What is counted: `ops`, or `bytes` of op JSON as passed.
    pub what: TransientTooLargeWhat,
}

/// What [`TransientTooLarge`] counts.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TransientTooLargeWhat {
    Ops,
    Bytes,
}

impl Details for TransientTooLarge {
    const CODE: &'static str = "TRANSIENT_TOO_LARGE";
}

/// `REV_GAP` (`fin-wasm` `core::session`): a subscribed item is not the session's next revision,
/// so nothing was applied. The client reads the branch again (`snapshot.get`) and subscribes from
/// its rev; `packages/preview` does that by itself.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevGap {
    /// The session's rev.
    pub have: u64,
    /// The item's rev.
    pub got: u64,
}

impl Details for RevGap {
    const CODE: &'static str = "REV_GAP";
}

/// `MASK_CYCLE` (arch D47, #314): on the graph after an op, the tracks of items with track masks
/// and the tracks those masks read close a loop (`mask.add`, `mask.update`, `item.move`,
/// `item.restore`, `track.restore`, `timeline.restore`). Nothing changed: drop one of the masks.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaskCycle {
    /// The loop, first track repeated last (`t1 → t2 → t1`).
    pub tracks: Vec<String>,
    /// The timeline the tracks are in.
    pub timeline: String,
    /// The op of the transaction that closed the loop (every op error carries it).
    #[serde(rename = "opIndex", default, skip_serializing_if = "Option::is_none")]
    pub op_index: Option<u64>,
    /// The stale-commit relays (fin-core `rebase/engine.rs` `at_base`, fin-store `commit.rs`
    /// `with_tx_id`): the transaction's `baseRev` and `txId`.
    #[serde(rename = "baseRev", default, skip_serializing_if = "Option::is_none")]
    pub base_rev: Option<u64>,
    #[serde(rename = "txId", default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    /// A job's relays (`job`, `asset`, `fix`): fin-core's ops link into the worker, so the code
    /// counts as one a job can end with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for MaskCycle {
    const CODE: &'static str = "MASK_CYCLE";
}

/// `MASK_SOURCE_IN_USE` (arch D47, #314): `track.remove` of a track another track's item reads
/// as a matte; the first such mask is named. Drop it (`fin mask drop`) first.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaskSourceInUse {
    /// The item holding the mask.
    pub item: String,
    /// The mask list entry (`mk<n>`).
    pub mask: String,
    /// The track asked to be removed.
    pub track: String,
    /// The `track.remove` op of the transaction (every op error carries it).
    #[serde(rename = "opIndex", default, skip_serializing_if = "Option::is_none")]
    pub op_index: Option<u64>,
    /// The stale-commit relays (fin-core `rebase/engine.rs` `at_base`, fin-store `commit.rs`
    /// `with_tx_id`): the transaction's `baseRev` and `txId`.
    #[serde(rename = "baseRev", default, skip_serializing_if = "Option::is_none")]
    pub base_rev: Option<u64>,
    #[serde(rename = "txId", default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    /// A job's relays (`job`, `asset`, `fix`): fin-core's ops link into the worker, so the code
    /// counts as one a job can end with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for MaskSourceInUse {
    const CODE: &'static str = "MASK_SOURCE_IN_USE";
}
