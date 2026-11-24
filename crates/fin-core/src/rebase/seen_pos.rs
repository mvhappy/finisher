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
use crate::ops::util::tracks;
use crate::time::Rational;
use crate::tx::{Change, ChangeKind, CommittedTx, EntityKind, Shift, Tx};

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
    mode: ApplyMode,
    mapping: &Mapping,
    before: &[CommittedTx],
    theirs: &Theirs,
) -> Result<Vec<Hit>, CoreError> {
    if theirs.iter().all(Option::is_none) {
        return Ok(Vec::new());
    }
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
            let end = at_end.then_some(Ends {
                base,
                track: &track,
            });
            out.extend(walk(k, &track, at, end, before, theirs)?);
        }
        if let Some(Some(slot)) = slots.get(k) {
            out.extend(slot_hit(k, slot.list(), before, theirs));
        }
    }
    Ok(out)
}

/// A track-end position's track at the base, to walk its end back through the window.
#[derive(Clone, Copy)]
struct Ends<'a> {
    base: &'a Project,
    track: &'a str,
}

impl Ends<'_> {
    /// Whether shift `s` of record `c` is an append at `pos`, the end walked back so far: it
    /// ends there and its op added an item on the track (a trim that grew the last item is
    /// no append).
    fn append(&self, c: &CommittedTx, s: &Shift, pos: Rational) -> Result<bool, CoreError> {
        Ok(s.by.is_positive()
            && s.from.checked_add(s.by)? == pos
            && c.diff.changes.iter().any(|ch| {
                ch.op == s.op
                    && ch.kind == EntityKind::Item
                    && ch.change == ChangeKind::Added
                    && ch.track.as_deref() == Some(self.track)
            }))
    }

    /// The end before record `before[i]` when it appended with no shift (an overwrite at the
    /// end): the start of the item it added that ends at `pos` at the base, unchanged by the
    /// later records. `pos` otherwise.
    fn before_overwrite(&self, before: &[CommittedTx], i: usize, pos: Rational) -> Rational {
        let Some(t) = tracks(self.base).find(|t| t.id == self.track) else {
            return pos;
        };
        let later = |id: &str| {
            before[i + 1..]
                .iter()
                .any(|c| c.diff.changes.iter().any(|x| x.id == id))
        };
        before[i]
            .diff
            .changes
            .iter()
            .filter(|ch| ch.kind == EntityKind::Item && ch.change == ChangeKind::Added)
            .filter_map(|ch| t.items.iter().find(|x| x.id == ch.id))
            .find(|x| x.end().is_ok_and(|e| e == pos) && !later(&x.id))
            .map_or(pos, |x| x.start)
    }
}

/// Position `at` (in the base frame) of op `k` walked back through `before`, latest first: the
/// earliest record of another author that shifted it, with the shifts that did. A position
/// a shift deleted (inside a range a record inserted) moved too, though its time may not have.
/// `end`: the position is a track end, so an append there (a shift that ends at it and added
/// an item, or an item added with no shift that ends at it) moves the end, not the position.
fn walk(
    k: usize,
    track: &str,
    at: Rational,
    end: Option<Ends<'_>>,
    before: &[CommittedTx],
    theirs: &Theirs,
) -> Result<Option<Hit>, CoreError> {
    let mut pos = at;
    let mut hit = None;
    for (i, c) in before.iter().enumerate().rev() {
        let mut met = Vec::new();
        let mut shifted = false;
        for s in c.diff.shifts.iter().rev().filter(|s| s.track == track) {
            shifted = true;
            let inverse = Shift {
                track: s.track.clone(),
                from: s.from.checked_add(s.by)?,
                by: s.by.checked_neg()?,
                op: s.op,
            };
            let r = StepMap::from_shifts(vec![inverse]).map(track, pos, Assoc::After)?;
            let append = match end {
                Some(e) => e.append(c, s, pos)?,
                None => false,
            };
            if (r.pos != pos || r.deleted.is_some()) && !append {
                met.push(s.clone());
            }
            pos = r.pos;
        }
        if let (Some(e), false) = (end, shifted) {
            pos = e.before_overwrite(before, i, pos);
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
                    moved(c, fs, x, *edge, new_end_ok).then_some(x)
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

/// Whether record `c` (`fs`: its ops' footprints) moved `edge` of item `x` (or the whole
/// item), or created or removed it; a creation counts only without `new_ok`. A move is the
/// geometry it recorded: that edge, `start` (a move or a slide), or a change of the item in
/// more than one way. A bare [`Touch::Exists`] (an effect added, the item a split keeps) is
/// the entity rule's, not a move.
fn moved(c: &CommittedTx, fs: &[Footprint], x: &str, edge: Edge, new_ok: bool) -> bool {
    let changed = c.diff.changes.iter().any(|ch| {
        ch.id == x
            && match ch.change {
                ChangeKind::Removed => true,
                ChangeKind::Added => !new_ok,
                ChangeKind::Updated => match (ch.edge, ch.path.as_deref()) {
                    (Some(e), _) => e == edge,
                    (None, Some(p)) => p == START,
                    (None, None) => true,
                },
            }
    });
    changed
        || fs.iter().any(|f| {
            f.removes.iter().any(|y| y == x)
                || (!new_ok && f.creates.iter().any(|y| y == x))
                || f.touches.iter().any(|(y, t)| {
                    y == x
                        && match t {
                            Touch::Edge(e) => *e == edge,
                            Touch::Param(p) => p == START,
                            Touch::Exists => false,
                        }
                })
        })
}

/// The offsets op `only` (every op without one) of `sent`, the tx as sent, names relative to
/// an item (`Op::offsets_mut`: a keyframe's time, a split's offset), judged against `before`:
/// the earliest record of another author that changed that item's content offset (a start
/// trim), with those changes → `CHANGED_SINCE_SEEN`. Read before canonicalization, which
/// would pick a key at the base, in a frame the author had not seen.
pub(super) fn offset_hits(
    sent: &Tx,
    only: Option<usize>,
    before: &[CommittedTx],
    theirs: &Theirs,
) -> Vec<Hit> {
    let mut out = Vec::new();
    for (k, op) in sent.ops.iter().enumerate() {
        if only.is_some_and(|o| o != k) {
            continue;
        }
        let mut op = op.clone();
        let items: Vec<String> = op.offsets_mut().into_iter().map(|(i, _)| i).collect();
        let found = before
            .iter()
            .zip(theirs)
            .enumerate()
            .find_map(|(i, (c, f))| {
                f.as_ref()?;
                let changes: Vec<Change> = c
                    .diff
                    .changes
                    .iter()
                    .filter(|ch| {
                        items.contains(&ch.id) && ch.by.is_some_and(|b| b != Rational::zero())
                    })
                    .cloned()
                    .collect();
                (!changes.is_empty()).then_some((i, changes))
            });
        if let Some((rec, changes)) = found {
            out.push(Hit {
                op: k,
                reason: reasons::CHANGED_SINCE_SEEN,
                rec,
                changes,
                shifts: Vec::new(),
            });
        }
    }
    out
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

// ---- the state judgment's positions (`seen_judge`) ----

/// The end of `track` before record (`before` → `after`) when it only appended to the track
/// and `p` is at or past the new end: the position is unhit and follows to that old end.
pub(super) fn exempt(
    before: &Project,
    after: &Project,
    track: &str,
    p: Rational,
) -> Option<Rational> {
    let old = super::seen_reads::append(before, after, track)?;
    let t = super::seen_reads::track(after, track)?;
    (p >= super::seen_reads::end_of(t)).then_some(old)
}

/// Position `p` on `track` read back through record `c`'s shifts there, latest first.
pub(super) fn back(c: &CommittedTx, track: &str, p: &mut Rational) -> Result<(), CoreError> {
    for s in c.diff.shifts.iter().rev().filter(|s| s.track == track) {
        let inverse = Shift {
            track: s.track.clone(),
            from: s.from.checked_add(s.by)?,
            by: s.by.checked_neg()?,
            op: s.op,
        };
        *p = StepMap::from_shifts(vec![inverse])
            .map(track, *p, Assoc::After)?
            .pos;
    }
    Ok(())
}

/// Position `p` read back through record `c` of our own author: to the old end when `c` only
/// appended there ([`exempt`]), else through its shifts.
pub(super) fn follow(
    c: &CommittedTx,
    track: &str,
    p: &mut Rational,
    before: &Project,
    after: &Project,
) -> Result<(), CoreError> {
    match exempt(before, after, track, *p) {
        Some(old) => {
            *p = old;
            Ok(())
        }
        None => back(c, track, p),
    }
}

/// What of record `c` moved a position on `track`: its item changes there and its shifts
/// there.
pub(super) fn geometry(c: &CommittedTx, track: &str) -> (Vec<Change>, Vec<Shift>) {
    let changes = c
        .diff
        .changes
        .iter()
        .filter(|ch| ch.kind == EntityKind::Item && ch.track.as_deref() == Some(track))
        .cloned()
        .collect();
    let shifts = c
        .diff
        .shifts
        .iter()
        .filter(|s| s.track == track)
        .cloned()
        .collect();
    (changes, shifts)
}

/// The changes of record `c` (`theirs`: its ops' footprints) made by the ops that used `list`.
pub(super) fn slot_changes(c: &CommittedTx, theirs: &[Footprint], list: &str) -> Vec<Change> {
    let ops: Vec<u32> = theirs
        .iter()
        .enumerate()
        .filter(|(_, f)| f.uses.iter().any(|u| u == list))
        .map(|(o, _)| u32::try_from(o).unwrap_or(u32::MAX))
        .collect();
    c.diff
        .changes
        .iter()
        .filter(|ch| ops.contains(&ch.op))
        .cloned()
        .collect()
}
