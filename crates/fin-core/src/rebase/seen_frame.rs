//! The seen-rev judgment's reads in ours' author's own frame (`seen_judge`, D41, #714, #723).
//! Below a record of ours' author, or an earlier op of ours, what she saw is the branch as it
//! stood with her later edits on it. Two reads follow her frame there:
//!
//! - **An overwrite's span:** its end is a position of its own, read back with
//!   `Assoc::Before` through her records and ours' earlier ops (`seen_pos::back_as`), so a
//!   ripple of hers that closed a range inside the span widens it below her record; an end
//!   exactly at the range she closed stays before it.
//! - **The neighbours of what ours trims or slides:** the read passes over an item ([`Plan`]'s
//!   `skip`) only when such a record or op took it off its place: its diff has the item
//!   `removed`, or moved (`updated`, path `start`), and the item is not on the same track at
//!   the same start after it; and no later record or op of hers put it back (`added`). A
//!   plain "pass over what her later records took off the track" would read past an item her
//!   undo restored where another author had changed it (#714).

use std::collections::BTreeSet;

use crate::apply::{Applier, ApplyEnv, ApplyMode};
use crate::error::CoreError;
use crate::ids::MemIds;
use crate::model::Project;
use crate::ops::util::find_item;
use crate::time::Rational;
use crate::tx::{Change, ChangeKind, CommittedTx, Diff, EntityKind, Tx};

use super::map::{Assoc, Mapping, Unmapped};
use super::seen_reads::Plan;

/// Where an item is: its track and start; `None` when it does not exist.
fn place(project: &Project, id: &str) -> Option<(String, Rational)> {
    let (at, i) = find_item(project, id)?;
    let t = at.get(project);
    Some((t.id.clone(), t.items[i].start))
}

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

/// The items `changes` put back (`added`).
fn put_back(changes: &[Change]) -> impl Iterator<Item = String> + '_ {
    changes
        .iter()
        .filter(|ch| ch.kind == EntityKind::Item && ch.change == ChangeKind::Added)
        .map(|ch| ch.id.clone())
}

/// The items of `taken` off their place from `before` to `after`.
fn off(taken: BTreeSet<&str>, before: &Project, after: &Project) -> Vec<String> {
    taken
        .into_iter()
        .filter(|id| place(before, id) != place(after, id))
        .map(str::to_string)
        .collect()
}

/// Per op of ours, the items its later records and ops put back so far: the neighbour read
/// below a record of hers that took one off still meets it.
#[derive(Debug, Default)]
pub(super) struct Frame {
    kept: Vec<BTreeSet<String>>,
}

impl Frame {
    /// The frame of ours' ops (`own`: their diffs, in order) at `base` (`tx`, applied in
    /// `mode`): each plan that reads neighbours passes over what ours' earlier ops took off
    /// their place and did not put back. The ops are replayed only when an earlier one moved
    /// an item (a removed one is off its place without it).
    pub fn new(
        base: &Project,
        tx: &Tx,
        mode: ApplyMode,
        own: &[Diff],
        plans: &mut [Plan],
    ) -> Result<Frame, CoreError> {
        let n = plans.len();
        let mut kept = vec![BTreeSet::new(); n];
        let last = plans.iter().rposition(|p| !p.neighbours.is_empty());
        let Some(last) = last.filter(|&k| k > 0) else {
            return Ok(Frame { kept });
        };
        let moves = own[..last].iter().any(|d| {
            d.changes
                .iter()
                .any(|ch| ch.kind == EntityKind::Item && ch.path.as_deref() == Some("start"))
        });
        // The state before each op up to `last`, when a move needs it.
        let mut states: Vec<Project> = Vec::new();
        if moves {
            let mut run = Applier::new(base, tx.schema_version, mode, ApplyEnv::default())?;
            run.reserve(&tx.ops);
            let ids = &mut MemIds::after(base);
            states.push(base.clone());
            for (j, op) in tx.ops[..last].iter().enumerate() {
                run.op(j, op, ids)?;
                states.push(run.project().clone());
            }
        }
        let mut skip: BTreeSet<String> = BTreeSet::new();
        for (j, d) in own[..last].iter().enumerate() {
            let taken = taken(&d.changes);
            match states.get(j..j + 2) {
                Some([before, after]) => skip.extend(off(taken, before, after)),
                // Removals only: each is off its place after its op.
                _ => skip.extend(taken.into_iter().map(str::to_string)),
            }
            for id in put_back(&d.changes) {
                skip.remove(&id);
            }
            let k = j + 1;
            if !plans[k].neighbours.is_empty() {
                plans[k].skip = skip.iter().cloned().collect();
            }
        }
        for (k, set) in kept.iter_mut().enumerate() {
            set.extend(own[..k].iter().flat_map(|d| put_back(&d.changes)));
        }
        Ok(Frame { kept })
    }

    /// Steps a record `c` of ours' author (`before` → `after`) before the base: each plan
    /// that reads neighbours passes over what it took off their place, unless a later record
    /// or op of hers put it back.
    pub fn own_record(
        &mut self,
        c: &CommittedTx,
        before: &Project,
        after: &Project,
        plans: &mut [Plan],
    ) {
        let off = off(taken(&c.diff.changes), before, after);
        for (plan, kept) in plans.iter_mut().zip(&mut self.kept) {
            if !plan.neighbours.is_empty() {
                for id in off.iter().filter(|id| !kept.contains(*id)) {
                    if !plan.skip.contains(id) {
                        plan.skip.push(id.clone());
                    }
                }
            }
            kept.extend(put_back(&c.diff.changes));
        }
    }
}

/// The end of the span `len` from position `p` that op `start`'s frame names (`at`: `p` read
/// back to the base), read back to the base through ours' earlier ops (`mapping`) with
/// `Assoc::Before`; inside a range one of them removed, `at` plus `len`.
pub(super) fn span_end(
    mapping: &Mapping,
    start: usize,
    track: &str,
    (p, at): (Rational, Rational),
    len: Rational,
) -> Result<Rational, CoreError> {
    match mapping.map_from(start, track, p.checked_add(len)?, Assoc::Before) {
        Ok(end) => Ok(end),
        Err(Unmapped::Deleted { .. }) => Ok(at.checked_add(len)?),
        Err(Unmapped::Overflow) => Err(super::engine::overflow()),
    }
}
