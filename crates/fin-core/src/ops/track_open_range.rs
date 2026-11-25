//! `track.openRange` (internal, schema 11, #724): the inverse of `track.closeRange`. Every item
//! on the track starting at or after `at` moves by `+duration`, recorded as one
//! `Shift {from: at, by: duration}`; nothing is placed in the gap it opens (the close's other
//! inverses put back what was there). The shift is exactly the inverse of the close's, so a
//! mapping pairs the two as mirrors and positions inside the range come back by offset.
//!
//! A non-positive `duration` is `INVALID_RANGE` in every mode; a negative `at` is too (policy,
//! as its inverse's `from`). An item strictly containing `at` is `INSERT_INSIDE_CLIP` (policy:
//! replay's track check finds the overlap a stale one makes). A locked track is `TRACK_LOCKED` (policy). The inverse is `track.closeRange` on the
//! range it opened, which holds nothing.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::Project;
use crate::ops::track_close_range::check_range;
use crate::ops::util::{
    OpDiff, check_unlocked, clip_containing, insert_inside, invalid_range, ripple, track_index,
    wrong_op,
};
use crate::ops::{Bindings, Op, TrackCloseRange};
use crate::rebase::Footprint;
use crate::time::Rational;
use crate::tx::Diff;

/// `track.openRange`: opens `duration` seconds of empty time on `track` at `at`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrackOpenRange {
    pub track: String,
    // Timeline position in seconds: a cut, a gap, or at/after the track end.
    pub at: Rational,
    // Seconds of empty time to open; positive.
    pub duration: Rational,
}

impl From<TrackOpenRange> for Op {
    fn from(op: TrackOpenRange) -> Op {
        Op::TrackOpenRange(op)
    }
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let Op::TrackOpenRange(o) = op else {
        return Err(wrong_op(op));
    };
    let ti = track_index(project, &bindings.resolve(&o.track)?)?;
    let track = ti.get(project);
    check_unlocked(track, None, bindings)?;
    let to = o.at.checked_add(o.duration)?;
    check_range(o.at, to)?;
    if bindings.policy() {
        if o.at.is_negative() {
            return Err(invalid_range(
                "the range must not start before 0",
                json!({ "at": o.at, "min": Rational::zero() }),
                "open a range at 0 or later",
            ));
        }
        if let Some(other) = clip_containing(track, o.at)? {
            return Err(insert_inside(other, o.at)?);
        }
    }
    let track = ti.get_mut(project);
    ripple(track, o.at, o.duration)?;
    diff.shift(&track.id, o.at, o.duration);
    Ok(vec![
        TrackCloseRange {
            track: track.id.clone(),
            from: o.at,
            to,
        }
        .into(),
    ])
}

/// On its track, using it.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let Op::TrackOpenRange(o) = op else {
        return Footprint::on(None, op_diff);
    };
    let mut f = Footprint::on(Some(&o.track), op_diff);
    f.uses.push(o.track.clone());
    f
}

/// `at`, on its track.
pub(crate) fn positions_mut(op: &mut Op) -> Vec<(String, &mut Rational)> {
    match op {
        Op::TrackOpenRange(o) => vec![(o.track.clone(), &mut o.at)],
        _ => Vec::new(),
    }
}

/// No item-relative values.
pub(crate) fn offsets_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// The inverse is one `track.closeRange`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "track.openRange";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = true;

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::TrackOpenRange(o) => vec![&mut o.track],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::TrackOpenRange(o) => vec![&o.track],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
