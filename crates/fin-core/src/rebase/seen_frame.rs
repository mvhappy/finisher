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

use std::collections::{BTreeMap, BTreeSet};

use crate::apply::{Applier, ApplyEnv, ApplyMode};
use crate::error::CoreError;
use crate::ids::MemIds;
use crate::model::{Item, Project};
use crate::ops::util::find_item;
use crate::time::Rational;
use crate::tx::{Change, ChangeKind, CommittedTx, Diff, EntityKind, Tx};

use super::map::{Assoc, Mapping};
use super::seen_reads::{Plan, Sides, around};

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
/// length (`seen_reads::lengths`).
fn pass(plan: &mut Plan, changes: &[Change], before: &Project) {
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
            pass(plan, &own[j].changes, &states[j]);
        }
    }
    Ok(())
}

/// Steps a record `c` of ours' author before the base (`before`: the state before it): each
/// plan that reads neighbours passes over what it took ([`pass`]).
pub(super) fn own_record(c: &CommittedTx, before: &Project, plans: &mut [Plan]) {
    for plan in plans.iter_mut().filter(|p| !p.neighbours.is_empty()) {
        pass(plan, &c.diff.changes, before);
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
