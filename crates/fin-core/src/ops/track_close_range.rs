//! `track.closeRange` (schema 11, #724): takes the time `[from, to)` out of one track. The range
//! is carved ([`crate::ops::util::carve`]: items wholly inside it removed, one overlapping
//! `from` trimmed at its end, one overlapping `to` at its start, its content staying where it
//! was), then every item at or after `to` moves by `−(to − from)`, recorded as one
//! `Shift {from: to, by: −(to − from)}`, the shape a ripple delete records, so maps, mirrors
//! and the seen-rev read-back need no new case.
//!
//! - An item strictly containing the range is `OVERWRITE_SPLITS_ITEM` in every mode: an op
//!   allocates at most one id (Decision 17), so a builder splits it first (`item.split` at
//!   `from`, as `compose::paper_cut` does).
//! - An empty or inverted range is `INVALID_RANGE` in every mode, never a silent no-op, so a
//!   rebase that collapses it conflicts. Policy: `from ≥ 0`, `to − from` at least one frame,
//!   a trimmed item keeps at least one frame (`check_carve`).
//! - A range in a gap or past the track's end is allowed: it records the shift and no change.
//! - One track per op: linked members on other tracks do not follow (the builder decides which
//!   tracks follow); a member it removes leaves its group through the link pass.
//! - Captions are carved by their edges; no word is rewritten. Generators are trimmed or
//!   removed as any item (nothing is created).
//! - A locked track is `TRACK_LOCKED`, checked first (#706).
//!
//! The post-op transition pass prunes each transition whose items no longer touch. The inverse
//! is `track.openRange {track, at: from, duration}`, then the carve's inverses (`strict` trims
//! back, `item.restore`s in `lift` mode with whole bodies and literal ids), then the prune
//! pass's restores.
//!
//! A breaking op (arch D39): it writes members older readers know (an item's start, duration
//! and existence), so a reader that skipped it would show an unrippled track.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::Project;
use crate::ops::util::{
    OpDiff, TrackAt, carve, check_carve, check_frame, check_unlocked, invalid_range, policy_frame,
    ripple, track_index, wrong_op,
};
use crate::ops::{Bindings, Op, TrackOpenRange};
use crate::rebase::Footprint;
use crate::time::Rational;
use crate::tx::Diff;

/// `track.closeRange`: removes `[from, to)` from `track`, closing the gap (module docs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrackCloseRange {
    pub track: String,
    // Timeline position in seconds where the range starts.
    pub from: Rational,
    // Timeline position in seconds where the range ends (after `from`).
    pub to: Rational,
}

impl From<TrackCloseRange> for Op {
    fn from(op: TrackCloseRange) -> Op {
        Op::TrackCloseRange(op)
    }
}

fn payload(op: &Op) -> Result<&TrackCloseRange, CoreError> {
    match op {
        Op::TrackCloseRange(c) => Ok(c),
        _ => Err(wrong_op(op)),
    }
}

/// `INVALID_RANGE` for an empty or inverted range (every mode).
pub(crate) fn check_range(from: Rational, to: Rational) -> Result<(), CoreError> {
    if from < to {
        return Ok(());
    }
    Err(invalid_range(
        format!("the range [{from}, {to}) is empty"),
        json!({ "from": from, "to": to }),
        "use a range whose end is after its start",
    ))
}

fn validate(
    project: &Project,
    c: &TrackCloseRange,
    bindings: &Bindings,
) -> Result<TrackAt, CoreError> {
    let ti = track_index(project, &bindings.resolve(&c.track)?)?;
    let track = ti.get(project);
    check_unlocked(track, None, bindings)?;
    check_range(c.from, c.to)?;
    let frame = policy_frame(project, ti, bindings)?;
    if let Some(frame) = frame {
        if c.from.is_negative() {
            return Err(invalid_range(
                "the range must not start before 0",
                json!({ "from": c.from, "min": Rational::zero() }),
                "close a range that starts at 0 or later",
            ));
        }
        check_frame(frame, c.to.checked_sub(c.from)?)?;
    }
    check_carve(track, c.from, c.to, frame)?;
    Ok(ti)
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let c = payload(op)?;
    let ti = validate(project, c, bindings)?;
    let frame = policy_frame(project, ti, bindings)?;
    let track = ti.get_mut(project);
    let carved = carve(track, c.from, c.to, frame, diff)?;
    let len = c.to.checked_sub(c.from)?;
    let by = len.checked_neg()?;
    ripple(track, c.to, by)?;
    diff.shift(&track.id, c.to, by);
    let mut inverse: Vec<Op> = vec![
        TrackOpenRange {
            track: track.id.clone(),
            at: c.from,
            duration: len,
        }
        .into(),
    ];
    inverse.extend(carved);
    Ok(inverse)
}

/// On its track, using it; the items it removes or trims come from its diff.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let Op::TrackCloseRange(c) = op else {
        return Footprint::on(None, op_diff);
    };
    let mut f = Footprint::on(Some(&c.track), op_diff);
    f.uses.push(c.track.clone());
    f
}

/// `from`, then `to`, on its track.
pub(crate) fn positions_mut(op: &mut Op) -> Vec<(String, &mut Rational)> {
    match op {
        Op::TrackCloseRange(c) => {
            let TrackCloseRange { track, from, to } = c;
            vec![(track.clone(), from), (track.clone(), to)]
        }
        _ => Vec::new(),
    }
}

/// No item-relative values.
pub(crate) fn offsets_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// One `track.openRange`, then one op per item the carve removed or trimmed (each records one
/// change).
pub(crate) fn inverse_len(_op: &Op, own: &Diff) -> usize {
    1 + own.changes.len()
}

/// The wire name.
pub(crate) const NAME: &str = "track.closeRange";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::TrackCloseRange(c) => vec![&mut c.track],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::TrackCloseRange(c) => vec![&c.track],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
