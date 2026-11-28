//! The item ops' payload and helper types (`item.*`, `transition.*`), re-exported by
//! [`super::defs`].

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Curve, Item, ItemBody, ParamValue, TransitionKindName};
use crate::ops::Op;
use crate::time::Rational;

/// Which edge of an item a trim moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Start,
    End,
}

/// How an insert makes room (plan 4C Decision 18): `ripple` moves every later item on the
/// track by the item's duration; `overwrite` takes the range over, removing the items inside it
/// and trimming the ones overlapping its ends (an item strictly containing it is
/// `OVERWRITE_SPLITS_ITEM`: split it first, `compose::overwrite`), and moves nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum InsertMode {
    Ripple,
    Overwrite,
}

/// How a delete leaves its range: `ripple` closes the gap, `lift` leaves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum DeleteMode {
    Ripple,
    Lift,
}

/// How a trim treats the rest of the track: `ripple` moves every later item by the change;
/// `roll` moves the cut between the item and the neighbour touching that edge (both change,
/// nothing else moves; `NOT_ADJACENT` without one); `overwrite` moves the edge itself, carving
/// whatever it extends over and leaving a gap when it shrinks; `strict` (internal: the inverse
/// of carving edits) moves the edge only, and an overlap it would make is `CLIP_OVERLAP` in
/// every apply mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TrimMode {
    Ripple,
    Roll,
    Overwrite,
    Strict,
}

/// `item.insert`: an item of any kind (the flattened `body`, tagged by `kind`) at `at` on
/// `track`, `duration` long, with default common fields. `id` is a `$name` placeholder bound
/// to a new id of the item's kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemInsert {
    pub id: String,
    pub track: String,
    // Timeline position in seconds: an item boundary, a gap, or at/after the track end.
    pub at: Rational,
    // Length on the timeline in seconds; at least one frame.
    pub duration: Rational,
    pub mode: InsertMode,
    #[serde(flatten)]
    pub body: ItemBody,
}

/// `item.delete`: takes `item` off its track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemDelete {
    pub item: String,
    pub mode: DeleteMode,
}

/// `item.trim`: moves one edge of `item` by `delta` seconds (positive moves it later).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemTrim {
    pub item: String,
    pub edge: Edge,
    pub delta: Rational,
    pub mode: TrimMode,
    /// Internal (every trim's inverse): this item alone, not its link group (plan 4C
    /// Decision 19). A `strict` trim is always alone.
    #[serde(default, skip_serializing_if = "is_false")]
    pub alone: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// `item.move`: moves `item` to `track` at `at` (a position in the frame before the op, plan
/// 4C Decision 15), and every member of its link group by the same time on its own track
/// (only the named item changes track). `ripple` closes the gap it leaves and opens room at
/// the target on each track; `overwrite` lifts it and carves the target range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemMove {
    pub item: String,
    pub track: String,
    pub at: Rational,
    pub mode: InsertMode,
}

/// `item.slide`: moves `item` (alone) by `delta` seconds on its track, trimming the
/// neighbour touching each side so nothing else moves: the one before it at its end, the one
/// after it at its start. A side with no touching neighbour needs room in the gap
/// (`SLIDE_BLOCKED`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemSlide {
    pub item: String,
    pub delta: Rational,
    // Internal (a slide's inverse): the neighbours to trim, named instead of found by touch,
    // so an undo trims exactly what the slide trimmed. Not a doc comment: a `$ref` with a
    // sibling description would be inlined in the generated TypeScript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "SlideSides")]
    pub sides: Option<SlideSides>,
}

/// The neighbours an internal `item.slide` trims; a side without one trims nothing there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SlideSides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub after: Option<String>,
}

/// `item.link`: makes `items` (at least two, on one timeline, none linked yet) one link group
/// named `id` (a `$name` placeholder). Internal applies (inverses) may name a literal id: a new
/// group (the inverse of `item.unlink`, one member included), or an existing one the items
/// join (the undo of a removal that left a member alone, 4C Tasks 9–10 review).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemLink {
    pub items: Vec<String>,
    pub id: String,
}

/// `transition.set`: the transition at the cut between `between[0]` (outgoing) and
/// `between[1]` (incoming), touching items of `track`, centred on the cut. `id` is a `$name`
/// placeholder to create one, or the literal id of the one to update (a literal id naming no
/// transition restores it: internal only). `kind` and `params` as the transition's (schema 9,
/// arch D47): an update sets them whole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TransitionSet {
    pub id: String,
    pub track: String,
    pub between: [String; 2],
    pub kind: TransitionKindName,
    // Seconds, centred on the cut.
    pub duration: Rational,
    #[serde(default, skip_serializing_if = "is_linear")]
    pub curve: Curve,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamValue>,
}

fn is_linear(c: &Curve) -> bool {
    *c == Curve::Linear
}

/// `transition.remove`: takes transition `transition` off its track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TransitionRemove {
    pub transition: String,
}

/// `item.unlink`: dissolves link group `group` (internal, with `items`: only those members
/// leave it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemUnlink {
    pub group: String,
    // Internal (the inverse of an `item.link` that joined items to an existing group): these
    // members only leave it. Not a doc comment: a `$ref`-free sibling keeps the TS plain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<String>")]
    pub items: Option<Vec<String>>,
}

/// `item.slip`: moves the source of `item` (a clip or nested item) under it by `delta`
/// source seconds (`sourceIn += delta`); its place on the timeline and its item-relative times
/// stay. The source range is policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemSlip {
    pub item: String,
    pub delta: Rational,
}

/// `item.relink`: points `item` (a clip or an image item) at `asset`, another asset of the
/// kind it shows; its id, place, source range, effects and keyframes stay. The source range
/// fitting the new asset is policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemRelink {
    pub item: String,
    pub asset: String,
}

/// `item.split`: cuts `item` at `offset` (item-relative seconds, strictly inside it). The left
/// part keeps the id and ends at `offset`; the right part is a copy (effects keep their ids,
/// item-relative times move by `−offset`, no link group) named by `id`, a `$name` placeholder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemSplit {
    pub item: String,
    pub offset: Rational,
    pub id: String,
}

/// `item.remove` (internal): takes item `id` off its track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemRemove {
    pub id: String,
    pub mode: DeleteMode,
}

/// `item.restore` (internal): puts `item` back on `track` at its `start`. Its id may be a
/// `$placeholder` (spec §4.3): the item then gets a newly allocated id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemRestore {
    pub item: Item,
    pub track: String,
    pub mode: DeleteMode,
}

impl From<ItemInsert> for Op {
    fn from(op: ItemInsert) -> Op {
        Op::ItemInsert(Box::new(op))
    }
}

impl From<ItemTrim> for Op {
    fn from(op: ItemTrim) -> Op {
        Op::ItemTrim(op)
    }
}

impl From<ItemDelete> for Op {
    fn from(op: ItemDelete) -> Op {
        Op::ItemDelete(op)
    }
}

impl From<ItemSlip> for Op {
    fn from(op: ItemSlip) -> Op {
        Op::ItemSlip(op)
    }
}

impl From<ItemRelink> for Op {
    fn from(op: ItemRelink) -> Op {
        Op::ItemRelink(op)
    }
}

impl From<ItemSplit> for Op {
    fn from(op: ItemSplit) -> Op {
        Op::ItemSplit(op)
    }
}

impl From<ItemRemove> for Op {
    fn from(op: ItemRemove) -> Op {
        Op::ItemRemove(op)
    }
}

impl From<ItemRestore> for Op {
    fn from(op: ItemRestore) -> Op {
        Op::ItemRestore(Box::new(op))
    }
}

impl From<ItemMove> for Op {
    fn from(op: ItemMove) -> Op {
        Op::ItemMove(op)
    }
}

impl From<ItemSlide> for Op {
    fn from(op: ItemSlide) -> Op {
        Op::ItemSlide(op)
    }
}

impl From<ItemLink> for Op {
    fn from(op: ItemLink) -> Op {
        Op::ItemLink(op)
    }
}

impl From<ItemUnlink> for Op {
    fn from(op: ItemUnlink) -> Op {
        Op::ItemUnlink(op)
    }
}

impl From<TransitionSet> for Op {
    fn from(op: TransitionSet) -> Op {
        Op::TransitionSet(op)
    }
}

impl From<TransitionRemove> for Op {
    fn from(op: TransitionRemove) -> Op {
        Op::TransitionRemove(op)
    }
}
