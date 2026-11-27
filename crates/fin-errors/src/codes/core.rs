//! The core feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "core";

pub const CODES: &[Entry] = &[
    Entry::open(F, "INVALID_TIME", Validation),
    Entry::open(F, "TIME_OVERFLOW", Validation),
    Entry::open(F, "NOT_FOUND", Validation),
    Entry::open(F, "INVALID_RANGE", Validation),
    Entry::open(F, "INSERT_INSIDE_CLIP", Validation),
    Entry::open(F, "TRACK_KIND_MISMATCH", Validation),
    Entry::open(F, "UNBOUND_PLACEHOLDER", Validation),
    Entry::open(F, "DUPLICATE_PLACEHOLDER", Validation),
    Entry::open(F, "INVALID_OP", Validation),
    Entry::open(F, "DUPLICATE_ID", Validation),
    // A name the rules refuse: an empty or whitespace-only project name, or a branch or
    // checkpoint name outside `[A-Za-z0-9._-]{1,64}` (4B Decision 11).
    Entry::open(F, "INVALID_NAME", Validation),
    // A path the server got was relative or had `.`/`..` segments (`details.field`).
    Entry::open(F, "INVALID_PATH", Validation),
    Entry::open(F, "CLIP_OVERLAP", Validation),
    Entry::open(F, "CLIP_EMPTY", Validation),
    Entry::open(F, "CLIP_NEGATIVE", Validation),
    // Edits (sub-project 4C): an item op on a locked track (Decision 26); an overwrite
    // strictly inside one item (split it first); a roll with no touching neighbour; a link of
    // an item in a group already; a slide with no room; a ripple move inside the item itself;
    // a transition without the source it reads past the cut, at a cut that has one, or left
    // invalid (replay).
    Entry::open(F, "TRACK_LOCKED", Validation),
    Entry::open(F, "OVERWRITE_SPLITS_ITEM", Validation),
    Entry::open(F, "NOT_ADJACENT", Validation),
    Entry::open(F, "ALREADY_LINKED", Validation),
    Entry::open(F, "SLIDE_BLOCKED", Validation),
    Entry::open(F, "MOVE_INTO_ITSELF", Validation),
    // A link group's moves meeting on one track (4C Tasks 9–10 review).
    Entry::open(F, "LINK_LEGS_OVERLAP", Validation),
    Entry::open(F, "TRANSITION_NO_HANDLES", Validation),
    Entry::open(F, "TRANSITION_EXISTS", Validation),
    Entry::open(F, "TRANSITION_INVALID", Validation),
    // Structure (sub-project 4C Task 12): a track removal of a track holding items without
    // `withItems`; a rate change of a timeline holding items; a removal of a timeline a nested
    // item shows. Settings: an unknown path; a value of the wrong shape.
    Entry::open(F, "TRACK_NOT_EMPTY", Validation),
    Entry::open(F, "TIMELINE_NOT_EMPTY", Validation),
    Entry::open(F, "TIMELINE_NESTED", Validation),
    Entry::open(F, "PARAM_UNKNOWN", Validation),
    Entry::open(F, "PARAM_TYPE", Validation),
    // Settings and animation (sub-project 4C Tasks 11 and 14): a graphic slot its template
    // lacks; a static set of a path keyframes animate; a keyframe on a path that cannot be
    // animated.
    Entry::open(F, "SLOT_UNKNOWN", Validation),
    Entry::open(F, "PARAM_ANIMATED", Validation),
    Entry::open(F, "PARAM_NOT_ANIMATABLE", Validation),
    // Stable keyframe ids (sub-project 4 §5.12): a key set or moved to a time another key of
    // the path holds.
    Entry::open(F, "KEYFRAME_EXISTS", Validation),
    // Library (sub-project 4C Task 13): a removal of a bin holding assets or bins; a bin
    // moved into itself or a bin inside it.
    Entry::open(F, "BIN_NOT_EMPTY", Validation),
    Entry::open(F, "BIN_CYCLE", Validation),
    // Evaluation (sub-project 4C Tasks 15–16) and nested inserts and restores (6D Task 6): a
    // timeline nesting itself or nesting more than 16 deep (the root counted); nested items
    // holding more than 10,000 layers at once.
    Entry::open(F, "NESTED_CYCLE", Validation),
    Entry::open(F, "NESTED_TOO_LARGE", Validation),
    Entry::open(F, "INVALID_ID", Validation),
    Entry::open(F, "BINDINGS_MISMATCH", Validation),
    // Fonts (sub-project 4C): a file `fin_text::font_info` cannot read as a font; a SHA-256,
    // family or entry the font catalog does not list; a catalog breaking a gate rule
    // (`details.rule`, `details.path`).
    Entry::open(F, "FONT_INVALID", Validation),
    Entry::open(F, "FONT_NOT_IN_CATALOG", Validation),
    Entry::open(F, "FONT_CATALOG_INVALID", Validation),
    // Captions (sub-project 4C Task 18): a removal of a style a caption uses; a pin of a face
    // already pinned to another file (`fix`: repin); an unpin of a face a style or caption
    // uses; an SRT file breaking the format (`details.line`).
    Entry::open(F, "STYLE_IN_USE", Validation),
    Entry::open(F, "FONT_PINNED", Validation),
    Entry::open(F, "FONT_IN_USE", Validation),
    Entry::open(F, "SRT_INVALID", Validation),
    // A caption laid out from its pinned fonts overflows its style's lines or safe zone
    // (sub-project 4C Tasks 19–20: checked once at the end of a transaction).
    Entry::open(F, "CAPTION_OVERFLOW", Validation),
    // A caption item would hold more than `fin_core::captions::MAX_CAPTION_WORDS` (5,000)
    // words (`details.item`, `words`, `max`, `opIndex`; review finding #14).
    Entry::open(F, "CAPTION_TOO_LONG", Validation),
    // Masks (arch D47, #314): track mattes that read each other; a removal of a matte track.
    Entry::typed::<MaskCycle>(F, Validation),
    Entry::typed::<MaskSourceInUse>(F, Validation),
    Entry::open(F, "CONFLICT", Conflict),
    // An agent's undo, redo or copy whose item lost both neighbours (owner decision 2026-11-09,
    // SP4 §4.3): it arrives as `CONFLICT {reason: NEIGHBOURS_GONE}` (nothing changed; read the
    // head and place the item yourself); listed so the reason maps to exit 4 as a code too.
    Entry::open(F, "NEIGHBOURS_GONE", Conflict),
    // Anything a row does not name, and every bug (spec §19).
    Entry::open(F, "INTERNAL", Internal),
    // A file or folder the server or a crate reads or writes failed underneath (a staged asset,
    // a job directory, media I/O). Raised before the catalogue knew it; admitted untyped (#323).
    Entry::open(F, "IO_ERROR", Internal),
    Entry::typed::<PendingFull>(F, Unavailable),
    Entry::typed::<TransientTooLarge>(F, Usage),
    Entry::typed::<RevGap>(F, Conflict),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::open(F, "INVALID_ARGUMENT", Internal),
    Entry::open(F, "INVALID_PATCH", Internal),
    Entry::open(F, "INVALID_TX", Internal),
    Entry::open(F, "SRT_EMPTY_CUE", Internal),
    Entry::open(F, "SRT_OVERLAP_TRIMMED", Internal),
    Entry::open(F, "SRT_SHORT_CUE", Internal),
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
