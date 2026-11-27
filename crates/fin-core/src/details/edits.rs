//! The details of the edit refusals (sub-project 4C): items, tracks, transitions, timelines,
//! bins and nesting. Times are exact rational seconds. Each takes the op relays' `opIndex` and
//! `line` and the job relays' `job`, `asset` and `fix` (module docs of [`super`]).

use crate::Rational;
use crate::details_type;

details_type! {
    /// `CLIP_OVERLAP` (`ops::util::check`): two items of a track overlap.
    "CLIP_OVERLAP" ClipOverlap {
        track: String,
        /// The two items, in track order.
        clips: Vec<String>,
        /// Where the first ends.
        end: Rational,
        /// Where the second starts.
        start: Rational,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `CLIP_EMPTY` (`ops::util::check`): an item with no positive duration (`clip` and `item`
    /// both name it).
    "CLIP_EMPTY" ClipEmpty {
        track: String,
        clip: String,
        item: String,
        duration: Rational,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `CLIP_NEGATIVE` (`ops::util::check`): an item starting, or reading its source, before 0.
    "CLIP_NEGATIVE" ClipNegative {
        track: String,
        clip: String,
        item: String,
        start: Rational,
        source_in: Rational,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `INSERT_INSIDE_CLIP` (`ops::util::ripple`): a ripple insert at a time inside an item
    /// (`clip` and `item` both name it), with its edges and the nearer one; a clip's audio names
    /// the audio `track` (`compose::audio`).
    "INSERT_INSIDE_CLIP" InsertInsideClip {
        clip: String,
        item: String,
        at: Rational,
        start: Rational,
        end: Rational,
        nearest: Rational,
    } ? {
        track: String, op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64,
        segment: String, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `TRACK_KIND_MISMATCH`: an item, effect, mask, transition or asset stream that does not fit
    /// the track's kind (`trackKind`); `kind` the item's, effect's or transition's kind;
    /// `reason: notYet` for a generator, whose track rule is the client's alone.
    "TRACK_KIND_MISMATCH" TrackKindMismatch {
        track: String,
        track_kind: String,
    } ? {
        item: String,
        kind: String,
        reason: String,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `TRACK_LOCKED` (`ops::util::lock`): an item op on a locked track (`item` the item it
    /// names, null for a track-wide op).
    "TRACK_LOCKED" TrackLocked {
        track: String,
    } ? {
        item: String, op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64,
        segment: String, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `OVERWRITE_SPLITS_ITEM` (`ops::util::carve`): an overwrite of `[from, to)` strictly inside
    /// item `[start, end)`.
    "OVERWRITE_SPLITS_ITEM" OverwriteSplitsItem {
        item: String,
        start: Rational,
        end: Rational,
        from: Rational,
        to: Rational,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `NOT_ADJACENT`: a slide against an item that does not touch it (`neighbour`), a roll with
    /// no item touching the `edge`, a transition `between` two items that do not touch, a caption
    /// merge `with` a caption that is not the next one.
    "NOT_ADJACENT" NotAdjacent {} ? {
        item: String,
        track: String,
        neighbour: String,
        edge: String,
        between: Vec<String>,
        with: String,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `ALREADY_LINKED` (`item.link`): an item in a link group already.
    "ALREADY_LINKED" AlreadyLinked {
        item: String,
        link: String,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `SLIDE_BLOCKED` (`item.slide`): no room to slide by `delta`.
    "SLIDE_BLOCKED" SlideBlocked {
        item: String,
        delta: Rational,
        track: String,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `MOVE_INTO_ITSELF` (`item.move`): a ripple move to a time `at` inside the item itself.
    "MOVE_INTO_ITSELF" MoveIntoItself {
        item: String,
        at: Rational,
        start: Rational,
        end: Rational,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `LINK_LEGS_OVERLAP` (`item.move`): two linked items that would land on one track.
    "LINK_LEGS_OVERLAP" LinkLegsOverlap {
        items: Vec<String>,
        track: String,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `TRANSITION_NO_HANDLES` (`transition.set`): the item on `side` (`out` or `in`) has `have`
    /// seconds of source past the cut; the transition reads `need`.
    "TRANSITION_NO_HANDLES" TransitionNoHandles {
        item: String,
        need: Rational,
        have: Rational,
        side: String,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `TRANSITION_EXISTS` (`transition.set`): the cut `between` holds `transition` already.
    "TRANSITION_EXISTS" TransitionExists {
        transition: String,
        between: Vec<String>,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `TRANSITION_INVALID` (`ops::util::prune`): a transition left invalid by the transaction.
    "TRANSITION_INVALID" TransitionInvalid {
        transition: String,
        track: String,
        between: Vec<String>,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `TRACK_NOT_EMPTY` (`track.remove` without `withItems`): the items it holds.
    "TRACK_NOT_EMPTY" TrackNotEmpty {
        track: String,
        items: Vec<String>,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `TIMELINE_NOT_EMPTY` (`timeline.set` of the rate): the items it holds.
    "TIMELINE_NOT_EMPTY" TimelineNotEmpty {
        timeline: String,
        items: Vec<String>,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `TIMELINE_NESTED` (`timeline.remove`): the nested items that show it.
    "TIMELINE_NESTED" TimelineNested {
        timeline: String,
        items: Vec<String>,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `BIN_NOT_EMPTY` (`bin.remove`): the assets and bins it holds.
    "BIN_NOT_EMPTY" BinNotEmpty {
        bin: String,
        assets: Vec<String>,
        bins: Vec<String>,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `BIN_CYCLE` (`bin.move`): `parent` is `bin` or inside it; `path` the walk up from
    /// `parent`.
    "BIN_CYCLE" BinCycle {
        bin: String,
        parent: String,
        path: Vec<String>,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `NESTED_CYCLE`: a timeline nesting itself or nesting more than `maxDepth` deep (the root
    /// counted): evaluation names the chain (`timelines`), a nested insert the host and target
    /// with the `depth`; the compositor's skip names the `timeline` it did not enter.
    "NESTED_CYCLE" NestedCycle {
        max_depth: u64,
    } ? {
        timelines: Vec<String>,
        depth: u64,
        timeline: String,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `NESTED_TOO_LARGE` (`eval`): nested items holding more than `max` layers at once, or a
    /// range meeting more than `max` items inside nested timelines; `timelines` the chain.
    "NESTED_TOO_LARGE" NestedTooLarge {
        timelines: Vec<String>,
        max: u64,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}
