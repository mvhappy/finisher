//! The seen-rev judgment's reads in ours' author's own frame (`seen_judge`, D41, #714, #723).
//! Below a record of ours' author, or an earlier op of ours, what she saw is the branch as it
//! stood with her later edits on it. Two reads follow her frame there:
//!
//! - **An overwrite's span:** its end is a position of its own, read back with
//!   `Assoc::Before` through her records and ours' earlier ops (`seen_pos::back_as`), so a
//!   ripple of hers that closed a range inside the span widens it below her record; an end
//!   exactly at the range she closed stays before it.
//! - **The neighbours of what ours trims or slides:** below such a record or op, the read
//!   passes over an item on one side of ours' item ([`Plan`]'s `skip`, [`pass`]) only when
//!   (1) its diff has the item `removed` or moved (`updated`, path `start`); (2) in the state
//!   before it, the item lies beside ours' item on that side, with nothing between them but
//!   items the read already passes over; and (3) it is not ours' item's neighbour on that side
//!   in her frame (`Plan::beside`: the base with ours' earlier ops applied). So an item she
//!   only slid, moved within its place, put back, or moved away and back is still read where
//!   another author changed it (#714), and one she removed or moved past ours' item is not.
//!
//! These reads run below the records of hers the judge takes as moving her frame only: those
//! that were judged, and those, no copy or her own copy of a judged edit of hers, with no
//! compared record below them in the window (`seen::own_frames`, #746, #760). Any other
//! record of hers (another copy, or an undo, redo or own copy above a compared record, never
//! judged) is compared as another author's, so it cannot carry his unseen change into what
//! ours reads (#703 P1-P3). Her judged write from the same seen rev that changes what she saw
//! after his record is itself refused at commit.

use std::collections::{BTreeMap, BTreeSet};

use crate::apply::{Applier, ApplyEnv, ApplyMode};
use crate::error::CoreError;
use crate::ids::MemIds;
use crate::model::{Item, Project};
use crate::ops::Op;
use crate::ops::util::find_item;
use crate::time::Rational;
use crate::tx::{Change, ChangeKind, CommittedTx, Diff, EntityKind, Tx};

use super::map::{Assoc, Mapping};
use super::seen_reads::{Around, Plan, Reads, Sides, around};

/// The items `changes` take out of their place: removed, or moved (`updated`, path `start`).
fn taken(changes: &[Change]) -> BTreeSet<&str> {
    changes
        .iter()
        .filter(|ch| ch.kind == EntityKind::Item && !ch.id.contains('$'))
        .filter(|ch| {
            ch.change == ChangeKind::Removed
                || (ch.change == ChangeKind::Updated && ch.path.as_deref() == Some("start"))
        })
        .map(|ch| ch.id.as_str())
        .collect()
}

/// Whether `changes` move an item's place: added, removed or moved (path `start`).
fn places(changes: &[Change]) -> bool {
    changes.iter().any(|ch| {
        ch.kind == EntityKind::Item
            && (matches!(ch.change, ChangeKind::Added | ChangeKind::Removed)
                || ch.path.as_deref() == Some("start"))
    })
}

/// The neighbours' ids of each item `plan` reads the neighbours of, in `project`; one ours'
/// earlier ops made (`bound`: placeholder to the id its replay took) by its placeholder,
/// which no item of a lower state holds, though its id may.
fn beside(
    project: &Project,
    plan: &Plan,
    bound: &BTreeMap<String, String>,
) -> Vec<(Option<String>, Option<String>)> {
    let none = (None, None);
    let name = |id: String| {
        bound
            .iter()
            .find(|(_, v)| **v == id)
            .map_or(id, |(k, _)| k.clone())
    };
    plan.neighbours
        .iter()
        .map(|x| {
            let (prev, next) = around(project, x, &Sides::default(), &none).unwrap_or_default();
            (prev.map(|n| name(n.0)), next.map(|n| name(n.0)))
        })
        .collect()
}

/// Below a record or op with `changes`, applied to `before`: `plan`'s neighbour read passes
/// over each item it took that lies beside an item read, walking outwards on each side in
/// `before` over items already passed over on that side, until the first item it left alone
/// or that is that item's neighbour on that side in ours' author's frame (`plan.beside`).
/// What is passed over on one side is still read on the other (`Plan::skip` is per side).
///
/// Stopping at the first item it left alone (condition 2) stops the read nearer to ours' item:
/// the read stops at the first item it does not pass over, so an item beyond one she left
/// alone is met only where that one is absent, and passing over it too could only hide a
/// change there.
///
/// The per-side skip is defensive: no case needs it. An item passed over on one side that lies
/// on the other side in a lower state is either her-frame neighbour on that side, which
/// [`around`] never passes over, or not, and then passing over it there matches her frame;
/// what lies beyond it is still read, and a her-frame neighbour elsewhere is read by its
/// length ([`lengths`]).
///
/// It also notes each her-frame neighbour that one of `ops` moves by name (`item.move`), or
/// moves with its link group by naming another member (in `before`): her move set its start,
/// or moved it by the named member's delta. Only the neighbour's own length is then compared
/// ([`lengths`]); another author's change to the named member's start alone, which sets that
/// delta, is not met by this read (#703). A record of hers that could carry such a change is
/// never judged, and is compared as his instead (#746). A put-back or a slide only shifts it.
/// On the next side, where her move sets the facing start, it notes only a move off ours'
/// item's own track (in `before`), whose ripple may shift ours' item by the neighbour's
/// length (#753).
fn pass(plan: &mut Plan, (changes, ops): (&[Change], &[Op]), before: &Project) {
    plan.moved.resize(plan.neighbours.len(), (false, false));
    let group = |x: &str| -> Option<String> {
        let (at, i) = find_item(before, x)?;
        at.get(before).items[i].common.link.clone()
    };
    let named = |x: &Option<String>| {
        let Some(x) = x.as_deref() else {
            return false;
        };
        let link = group(x);
        ops.iter().any(|o| match o {
            Op::ItemMove(m) => m.item == x || link.is_some() && group(&m.item) == link,
            _ => false,
        })
    };
    let track = |x: &str| find_item(before, x).map(|(at, _)| at);
    let along = |x: &Option<String>, n: usize| {
        let own = track(&plan.neighbours[n]);
        own.is_some() && x.as_deref().and_then(track) == own
    };
    for (n, (prev, next)) in plan.beside.iter().enumerate().take(plan.neighbours.len()) {
        plan.moved[n].0 |= named(prev);
        plan.moved[n].1 |= named(next) && along(next, n);
    }
    let taken = taken(changes);
    if taken.is_empty() {
        return;
    }
    plan.skip.resize(plan.neighbours.len(), Sides::default());
    for (n, x) in plan.neighbours.iter().enumerate() {
        let Some((at, i)) = find_item(before, x) else {
            continue;
        };
        let items = &at.get(before).items;
        let (prev, next) = plan.beside.get(n).cloned().unwrap_or_default();
        let walk =
            |side: &mut dyn Iterator<Item = &Item>, own: Option<String>, skip: &mut Vec<String>| {
                for z in side {
                    if own.as_deref() == Some(z.id.as_str()) {
                        break;
                    }
                    if skip.contains(&z.id) {
                        continue;
                    }
                    if !taken.contains(z.id.as_str()) {
                        break;
                    }
                    skip.push(z.id.clone());
                }
            };
        let (before_it, after_it) = &mut plan.skip[n];
        walk(&mut items[..i].iter().rev(), prev, before_it);
        walk(&mut items[i + 1..].iter(), next, after_it);
    }
}

/// Ours' ops in her frame at `base` (`tx`, applied in `mode`; `own`: their diffs, in order):
/// each plan that reads neighbours reads `beside` in the state before its op, and passes over
/// what ours' earlier ops took ([`pass`], the latest first, each in the state before it). The
/// ops are replayed only when an earlier one adds, removes or moves an item; otherwise the
/// base's neighbours hold.
pub(super) fn earlier(
    base: &Project,
    tx: &Tx,
    mode: ApplyMode,
    own: &[Diff],
    plans: &mut [Plan],
) -> Result<(), CoreError> {
    let Some(last) = plans.iter().rposition(|p| !p.neighbours.is_empty()) else {
        return Ok(());
    };
    if !own[..last].iter().any(|d| places(&d.changes)) {
        for plan in plans.iter_mut().filter(|p| !p.neighbours.is_empty()) {
            plan.beside = beside(base, plan, &BTreeMap::new());
        }
        return Ok(());
    }
    // The state before each op up to `last`.
    let mut states = vec![base.clone()];
    let mut run = Applier::new(base, tx.schema_version, mode, ApplyEnv::default())?;
    run.reserve(&tx.ops);
    let ids = &mut MemIds::after(base);
    for (j, op) in tx.ops[..last].iter().enumerate() {
        run.op(j, op, ids)?;
        states.push(run.project().clone());
    }
    for (k, plan) in plans[..=last].iter_mut().enumerate() {
        if plan.neighbours.is_empty() {
            continue;
        }
        plan.beside = beside(&states[k], plan, run.bound());
        for j in (0..k).rev() {
            pass(plan, (&own[j].changes, &tx.ops[j..=j]), &states[j]);
        }
    }
    Ok(())
}

/// Steps a record `c` of ours' author before the base (`before`: the state before it): each
/// plan that reads neighbours passes over what it took ([`pass`]). A her-frame neighbour her
/// record names in its diff may have its length set by her (her own put-back of it): what was
/// read above the record is no reference for it below ([`follow`]); for one it does not name,
/// it still is.
pub(super) fn own_record(c: &CommittedTx, before: &Project, plans: &mut [Plan]) {
    let names = |x: &Option<String>| {
        x.as_deref()
            .is_some_and(|x| c.diff.changes.iter().any(|ch| ch.id == x))
    };
    for plan in plans.iter_mut().filter(|p| !p.neighbours.is_empty()) {
        pass(plan, (&c.diff.changes, &c.tx.ops), before);
        for (above, (prev, next)) in plan.above.iter_mut().zip(&plan.beside) {
            if names(prev) {
                above.0 = None;
            }
            if names(next) {
                above.1 = None;
            }
        }
    }
}

/// A her-frame neighbour's length, and its facing edge (its end before the item, its start
/// after it) where only a change of both is one ours meets ([`lengths`]).
pub(super) type Side = (Rational, Option<Rational>);

/// The [`Side`]s of an item's neighbours in ours' author's frame, before it and after it;
/// `None` for one that does not exist or that the read by position meets on that side.
pub(super) type Lengths = (Option<Side>, Option<Side>);

/// The [`Lengths`] of `beside` (an item's neighbours' ids in ours' author's frame) in
/// `project`, where the item exists: a neighbour she moved beside the item, from its other side
/// or from further away, is read below her records though the read by position never meets it,
/// and its length is what her move carries to the item's side (#723). Where the read by
/// position meets it, that read covers it, so a change to its far edge refuses nothing, except
/// on the prev side when her `item.move` named it (`moved`), even within its place: there her
/// move set its start, and its facing end is its start plus its length. On the next side her
/// move sets its facing start. Where the item does not exist (below the record that made it),
/// this read meets nothing; the range ours sweeps is read by position there (`seen_sweep`).
///
/// Its facing edge is read with it, but for a neighbour her move set the start of (`moved`):
/// on the prev side, one she moved; on the next side, one she moved off ours' item's own track,
/// whose ripple may shift ours' item by its length. For any other, ours meets its facing edge
/// only: another author's change to its far edge alone (its length, with its facing edge where
/// it was) refuses nothing, as where the read by position meets it ([`neighbours_differ`],
/// #753). Such a neighbour is one ours' item, not the neighbour, was moved beside, or one she
/// moved onto the next side from another track.
pub(super) fn lengths(
    project: &Project,
    beside: &(Option<String>, Option<String>),
    near: Option<&Around>,
    moved: (bool, bool),
) -> Lengths {
    let Some((prev, next)) = near.cloned() else {
        return Lengths::default();
    };
    let of = |x: &Option<String>, met: Option<(String, Rational)>, (moved, prev): (bool, bool)| {
        let x = x.as_deref()?;
        if !(moved && prev) && met.is_some_and(|(id, _)| id == x) {
            return None;
        }
        let (at, k) = find_item(project, x)?;
        let item = &at.get(project).items[k];
        let facing = match prev {
            true => item.end().ok(),
            false => Some(item.start),
        };
        Some((item.duration, facing.filter(|_| !moved)))
    };
    (
        of(&beside.0, prev, (moved.0, true)),
        of(&beside.1, next, (moved.1, false)),
    )
}

/// Whether an item's neighbours read before a record (`b`) and after it (`a`) differ: its
/// neighbours by position, or the length of a her-frame neighbour, compared where it exists
/// before the record with the nearest state above where it was read (`above`, [`follow`]).
/// One that only appears there is no length her move carries (an item another author made,
/// beside ours' item only in her frame); one removed and put back with another length is.
/// Where it exists on both sides and its facing edge is read ([`lengths`]), a length change
/// counts only with a change of that edge (#753).
pub(super) fn neighbours_differ(
    b: &(Option<Around>, Lengths),
    a: &(Option<Around>, Lengths),
    above: Lengths,
) -> bool {
    let differ = |x: Option<Side>, y: Option<Side>, above: Option<Side>| match (x, y) {
        (Some((l, edge)), Some((m, other))) => l != m && (edge.is_none() || edge != other),
        (Some((l, _)), None) => above.is_some_and(|(m, _)| l != m),
        _ => false,
    };
    b.0 != a.0 || differ(b.1.0, a.1.0, above.0) || differ(b.1.1, a.1.1, above.1)
}

/// After a record of another author (`b`, `a`: `plan` read before and after it), the lengths
/// read nearest above the next record down ([`neighbours_differ`]).
pub(super) fn follow(plan: &mut Plan, b: &Reads, a: &Reads) {
    plan.above.resize(plan.neighbours.len(), Lengths::default());
    for ((above, (_, b)), (_, a)) in plan.above.iter_mut().zip(&b.neighbours).zip(&a.neighbours) {
        above.0 = b.0.or(a.0).or(above.0);
        above.1 = b.1.or(a.1).or(above.1);
    }
}

/// The end of the span `len` from position `p` that op `start`'s frame names, read back to
/// the base through ours' earlier ops (`mapping`) with `Assoc::Before`: an end inside a range
/// one of them inserted collapses to that range's edge (`Mapping::map_edge`), never to `p`'s
/// place plus `len`.
pub(super) fn span_end(
    mapping: &Mapping,
    start: usize,
    track: &str,
    p: Rational,
    len: Rational,
) -> Result<Rational, CoreError> {
    mapping.map_edge(start, track, p.checked_add(len)?, Assoc::Before)
}
