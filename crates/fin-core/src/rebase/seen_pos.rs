//! The seen-rev judgment's address rule before the base, `(w, baseRev]` (`rebase::seen`, D41).
//! The ops are the ones sent, made at the base, so what is judged is what their author could
//! not have seen. Each op's addresses are read with the engine's own readers, in the op's own
//! frame: its positions (`Op::positions_mut`) read back to the base through the inverses of
//! our earlier ops (`engine::own_frame`), their anchors (`anchors`), its list slot (`places`).
//! Another author's record there is then a conflict when it:
//! - shifted a position (`MOVED_SINCE_SEEN`, `since.shifts`): the position is walked back
//!   through every record from the base, each shift at a time (a record of the same author only
//!   moves the frame). A position inside our own earlier insert names no place on the branch.
//!   An insert that ends where a track-end position is (an append) moved nothing: an append
//!   after another append passes;
//! - moved the item edge a position is anchored to (a trim of that edge, a slide or move of the
//!   item), or created or removed the anchor item (`CHANGED_SINCE_SEEN`). The last item of a
//!   track-end anchor may be new: the end is what the position names;
//! - could have moved, with no shift, the end a track-end position (or one on an empty track)
//!   names: a removal, move or end trim of an item on that track (`CHANGED_SINCE_SEEN`,
//!   `seen_end`);
//! - used the list a slot is in (`SAME_PARAM`, as the engine's slot rule).
//!
//! Without the frames between the records, a track-end position is known only at the base: an
//! append with no shift (an overwrite at the end) before a ripple append is read as a move of
//! the end, which refuses more, never less.
//!
//! Within each rule the earliest record is named.

use crate::apply::ApplyMode;
use crate::error::CoreError;
use crate::model::Project;
use crate::ops::Edge;
use crate::time::Rational;
use crate::tx::{CommittedTx, Shift, Tx};

use super::anchors::{Anchor, anchors};
use super::conflict::reasons;
use super::footprint::{Footprint, Touch};
use super::map::{Assoc, Mapping, StepMap, Unmapped};
use super::places::places;
use super::seen::{Hit, Theirs};
use super::seen_end::end_hit;

/// The parameter an item move or slide records (`item.move`, `item.slide`: its start).
const START: &str = "start";

/// The address findings of `tx` (made at `base`) against `before`, the records of `(w,
/// baseRev]` (`theirs`: their footprints, per record, when another author made it).
/// `mapping`: the inverses of our ops, last first ([`super::engine::own_frame`]).
pub(super) fn hits(
    base: &Project,
    tx: &Tx,
    mapping: &Mapping,
    before: &[CommittedTx],
    theirs: &Theirs,
) -> Result<Vec<Hit>, CoreError> {
    if theirs.iter().all(Option::is_none) {
        return Ok(Vec::new());
    }
    // A client write; a planned one (internal ops) is read as it was applied.
    let mode = if tx.ops.iter().any(crate::ops::Op::is_internal) {
        ApplyMode::Internal
    } else {
        ApplyMode::Client
    };
    let anchored = anchors(base, tx, mode)?;
    let slots = places(base, tx, mode)?;
    let n = tx.ops.len();
    let mut out = Vec::new();
    for (k, op) in tx.ops.iter().enumerate() {
        let mut op = op.clone();
        for (j, (track, p)) in op.positions_mut().into_iter().enumerate() {
            // A track our own transaction made: nobody else's record is on it.
            if track.starts_with('$') {
                continue;
            }
            let a = anchored
                .get(k)
                .and_then(|v| v.get(j))
                .and_then(Option::as_ref);
            if let Some(a) = a {
                out.extend(anchor_hit(k, a, before, theirs));
                // The end as resolved here; an end our own earlier op made is ours.
                let end = a.track_end && !a.end.as_deref().is_some_and(|x| x.starts_with('$'));
                if end || a.empty.is_some() {
                    out.extend(end_hit(k, base, &track, before, theirs));
                }
            }
            // Inside a range our own earlier op removed: no place on the branch to judge.
            let at = match mapping.map_from(n - k, &track, *p, Assoc::After) {
                Ok(at) => at,
                Err(Unmapped::Deleted { .. }) => continue,
                Err(Unmapped::Overflow) => return Err(super::engine::overflow()),
            };
            let at_end = a.is_some_and(|a| a.track_end);
            out.extend(walk(k, &track, at, at_end, before, theirs)?);
        }
        if let Some(Some(slot)) = slots.get(k) {
            out.extend(slot_hit(k, slot.list(), before, theirs));
        }
    }
    Ok(out)
}

/// Position `at` (in the base frame) of op `k` walked back through `before`, latest first: the
/// earliest record of another author that shifted it, with the shifts that did.
fn walk(
    k: usize,
    track: &str,
    at: Rational,
    at_end: bool,
    before: &[CommittedTx],
    theirs: &Theirs,
) -> Result<Option<Hit>, CoreError> {
    let mut pos = at;
    let mut hit = None;
    for (i, c) in before.iter().enumerate().rev() {
        let mut met = Vec::new();
        for s in c.diff.shifts.iter().rev().filter(|s| s.track == track) {
            let end = s.from.checked_add(s.by)?;
            let inverse = Shift {
                track: s.track.clone(),
                from: end,
                by: s.by.checked_neg()?,
                op: s.op,
            };
            let r = StepMap::from_shifts(vec![inverse]).map(track, pos, Assoc::After)?;
            let append = at_end && s.by.is_positive() && end == pos;
            if r.pos != pos && !append {
                met.push(s.clone());
            }
            pos = r.pos;
        }
        if theirs[i].is_some() && !met.is_empty() {
            met.reverse();
            hit = Some(Hit {
                op: k,
                reason: reasons::MOVED_SINCE_SEEN,
                rec: i,
                changes: Vec::new(),
                shifts: met,
            });
        }
    }
    Ok(hit)
}

/// The earliest record of another author that changed an item anchor `a` names (module docs).
fn anchor_hit(k: usize, a: &Anchor, before: &[CommittedTx], theirs: &Theirs) -> Option<Hit> {
    let named = [
        (a.start.as_deref(), Edge::Start),
        (a.end.as_deref(), Edge::End),
    ];
    before
        .iter()
        .zip(theirs)
        .enumerate()
        .find_map(|(i, (c, f))| {
            let fs = f.as_ref()?;
            let changed: Vec<&str> = named
                .iter()
                .filter_map(|(x, edge)| {
                    let x = (*x).filter(|x| !x.starts_with('$'))?;
                    let new_end_ok = a.track_end && a.end.as_deref() == Some(x);
                    fs.iter()
                        .any(|f| moved(f, x, *edge, new_end_ok))
                        .then_some(x)
                })
                .collect();
            (!changed.is_empty()).then(|| Hit {
                op: k,
                reason: reasons::CHANGED_SINCE_SEEN,
                rec: i,
                changes: c
                    .diff
                    .changes
                    .iter()
                    .filter(|ch| changed.contains(&ch.id.as_str()))
                    .cloned()
                    .collect(),
                shifts: Vec::new(),
            })
        })
}

/// Whether `f` moved `edge` of item `x` (or the whole item), or created or removed it; a
/// creation counts only without `new_ok`.
fn moved(f: &Footprint, x: &str, edge: Edge, new_ok: bool) -> bool {
    f.removes.iter().any(|y| y == x)
        || (!new_ok && f.creates.iter().any(|y| y == x))
        || f.touches.iter().any(|(y, t)| {
            y == x
                && match t {
                    Touch::Edge(e) => *e == edge,
                    Touch::Param(p) => p == START,
                    Touch::Exists => true,
                }
        })
}

/// The earliest record of another author that used `list` (an op's slot's list), with the
/// changes of its ops that did.
fn slot_hit(k: usize, list: &str, before: &[CommittedTx], theirs: &Theirs) -> Option<Hit> {
    if list.starts_with('$') {
        return None;
    }
    before
        .iter()
        .zip(theirs)
        .enumerate()
        .find_map(|(i, (c, f))| {
            let ops: Vec<u32> = f
                .as_ref()?
                .iter()
                .enumerate()
                .filter(|(_, f)| f.uses.iter().any(|u| u == list))
                .map(|(o, _)| u32::try_from(o).unwrap_or(u32::MAX))
                .collect();
            (!ops.is_empty()).then(|| Hit {
                op: k,
                reason: reasons::SAME_PARAM,
                rec: i,
                changes: c
                    .diff
                    .changes
                    .iter()
                    .filter(|ch| ops.contains(&ch.op))
                    .cloned()
                    .collect(),
                shifts: Vec::new(),
            })
        })
}
