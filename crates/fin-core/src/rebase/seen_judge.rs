//! The seen-rev judgment as a comparison of states ([`Judge`]; `rebase::seen` has the
//! contract). The window's records are stepped from the head down, each with the states
//! before and after it ([`rewind`] rebuilds them from the head by inverse-applying each
//! record). For a record of another author, each op of ours is hit when what it reads
//! ([`Reads`]) differs between those two states, and the hit is the record's:
//! - an entity it writes or uses that existed before and not after → `REMOVED`;
//! - another entity difference, or an entity it writes that the record's diff names (changed
//!   even where its value came back) → `SAME_EDGE`/`SAME_PARAM` when the rebase's rules
//!   (`entity_conflict_in`, `overwrite_conflict`) name one (they label, never pass), else
//!   `CHANGED_SINCE_SEEN` (an item's value holds the transitions at its cuts: their changes
//!   are named with it, #726);
//! - a position → `MOVED_SINCE_SEEN` (`since.shifts`: the record's shifts on the tracks of
//!   every position that differs; `since.changes`: its item changes there, and its transition
//!   changes on a track where the transition at a position's cut differs); the neighbours of
//!   an item a trim, slide or merge writes → `CHANGED_SINCE_SEEN`; a list slot →
//!   `SAME_PARAM`, as the engine's slot rule.
//!
//! Before the base, `(w, baseRev]`, everything is compared; after it, `(baseRev, head]`, the
//! entities and the neighbours of what a trim, slide or merge writes, not the positions, list
//! slots or her-frame neighbours' lengths (`seen_frame::lengths`): positions there are the
//! engine's and [`super::remap_conflict`]'s. So an append raced by another author's append
//! after the base, which the engine carries past it, is refused by the identity rule
//! (decided, plan Task 3): it costs a re-read and a retry.
//! Before the base an append after an append passes (plan Task 2 point 3).
//!
//! A record of our own author is never compared: our positions are mapped back through its
//! shifts only, even one that appended in form (#714). An entity it put back is still compared
//! below it, where it existed (an undo of a removal hides no earlier change); where it did
//! not, it reads absent both before and after. A record of another author that only appended
//! to a track ([`super::seen_pos::exempt`]) leaves a position at or past the new end unhit,
//! and the position follows to the old end.
//!
//! The judge checks its window: the state after the last record before the base must be
//! `window.base` (the caller takes the base from its rewind), and [`Judge::finish`] refuses a
//! window not stepped through whole.

use std::collections::BTreeSet;

use crate::apply::{ApplyEnv, ApplyMode, apply_owned, canonicalize_mode};
use crate::error::CoreError;
use crate::ids::{IdAlloc, IdKind, MemIds};
use crate::model::{Project, SCHEMA_VERSION};
use crate::ops::Op;
use crate::record::invalid_format;
use crate::time::Rational;
use crate::tx::{CommittedTx, Diff, Tx};

use super::conflict::{Conflict, Conflicts, reasons};
use super::engine::own_frame;
use super::footprint::{Footprint, committed_footprints, footprint};
use super::map::{Assoc, Unmapped};
use super::seen::{Hit, SEEN_WINDOW_MAX, Window, infer_mode, judged};
use super::seen_entity::{label, removed_changes};
use super::seen_frame::{earlier, follow, neighbours_differ, own_record, span_end};
use super::seen_legs::{groups, legs, unshift};
use super::seen_pos::{back, back_as, exempt, geometry, slot_changes};
use super::seen_reads::{Plan, Reads, Role, kinds};

#[cfg(feature = "test-hooks")]
thread_local! {
    /// The mutation canary ([`canary_drop_entity_hits`]).
    static DROP_ENTITY_HITS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A mutation canary for the property tests: with `on`, the judge drops its entity hits on
/// this thread, which the commutation property must then catch. Only in the test-only
/// `test-hooks` build (an integration test cannot reach a `#[cfg(test)]` item of the library).
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn canary_drop_entity_hits(on: bool) {
    DROP_ENTITY_HITS.with(|c| c.set(on));
}

/// The seen-rev judgment of one write over its window (module docs).
pub struct Judge<'a> {
    tx_id: String,
    author: String,
    records: Vec<&'a CommittedTx>,
    /// Records `..before` are before the base.
    before: usize,
    plans: Vec<Plan>,
    /// Per op, its footprint and what our earlier ops created (the labels' inputs).
    labels: Vec<(Footprint, BTreeSet<String>)>,
    /// The project at the base: the rewind must meet it.
    base: &'a Project,
    hits: Vec<Hit>,
    /// The record the next step names is below this one.
    next: usize,
}

impl<'a> Judge<'a> {
    /// The judge of `tx` (as sent, made at `window.base`; `own`: its diff there), before any
    /// step. The ops are read as `window.mode` applied them (inferred when `None`).
    pub fn new(tx: &Tx, own: &Diff, window: &'a Window<'a>) -> Result<Judge<'a>, CoreError> {
        let records: Vec<&CommittedTx> = window.before.iter().chain(window.after).collect();
        let mode = window.mode.unwrap_or_else(|| infer_mode(tx));
        // Keyframe ops name the keys they meet at the base, as the engine reads them.
        let canonical = canonicalize_mode(window.base, tx, mode)?;
        let ops = &canonical.ops;
        let (own, mapping) = own_frame(ops, own)?;
        let slots = if super::places::any(&tx.ops) {
            super::places::places(window.base, tx, mode)?
        } else {
            Vec::new()
        };
        let n = ops.len();
        let legs = legs(window.base, tx, mode)?;
        let mut created = BTreeSet::new();
        let (mut plans, mut labels) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for (k, (op, d)) in ops.iter().zip(&own).enumerate() {
            let fp = footprint(op, d);
            let mut sent = tx.ops[k].clone();
            let kind = kinds(&sent);
            let mut found = entities(&fp, &created, kind.copies);
            // A put-back item comes back into its link group: the group is read too, by its
            // value; none our transaction made, as `entities`. A group already listed is
            // upgraded, as `entities` merges roles. No footprint lists a group today (a
            // restore's names what its items use, never their group), so the upgrade has no
            // reachable case to test; it keeps the read whole if one ever does.
            for g in groups(&tx.ops[k]) {
                if g.contains('$') || created.contains(&g) {
                    continue;
                }
                match found.iter_mut().find(|(x, _)| *x == g) {
                    Some((_, r)) => *r = (*r).min(Role::Writes),
                    None => found.push((g, Role::Writes)),
                }
            }
            let mut plan = Plan {
                entities: found,
                slot: slots
                    .get(k)
                    .and_then(Option::as_ref)
                    .map(|s| s.list().to_string())
                    .filter(|l| kind.slot && !l.contains('$')),
                ..Plan::default()
            };
            if kind.positions {
                // The positions it names, its linked members' legs, then where its own shifts
                // start, each read back through the op's own earlier shifts to its input frame.
                let leg = legs.get(k).cloned().unwrap_or_default();
                let mut named: Vec<(String, Rational, Option<Rational>)> = sent
                    .positions_mut()
                    .into_iter()
                    .enumerate()
                    .map(|(j, (t, p))| (t, *p, leg.spans.get(j).copied().flatten()))
                    .chain(leg.members)
                    .collect();
                for (i, s) in d.shifts.iter().enumerate() {
                    let mut p = s.from;
                    unshift(&d.shifts[..i], &s.track, &mut p)?;
                    named.push((s.track.clone(), p, None));
                }
                let mut seen_at: Vec<(String, Rational)> = Vec::new();
                for (t, p, len) in named {
                    // A track our own transaction made: nobody else's record is on it.
                    if t.contains('$') || seen_at.iter().any(|(u, q)| *u == t && *q == p) {
                        continue;
                    }
                    seen_at.push((t.clone(), p));
                    // Inside a range our own earlier op removed: no place on the branch.
                    match mapping.map_from(n - k, &t, p, Assoc::After) {
                        Ok(at) => {
                            let end = len.map(|l| span_end(&mapping, n - k, &t, p, l));
                            plan.positions.push((t, at));
                            plan.spans.push(end.transpose()?);
                        }
                        Err(Unmapped::Deleted { .. }) => {}
                        Err(Unmapped::Overflow) => return Err(super::engine::overflow()),
                    }
                }
            }
            if kind.neighbours {
                plan.neighbours = plan
                    .entities
                    .iter()
                    .filter(|(_, r)| *r == Role::Writes)
                    .map(|(x, _)| x.clone())
                    .collect();
            }
            plans.push(plan);
            let earlier = created.clone();
            created.extend(fp.creates.iter().cloned());
            labels.push((fp, earlier));
        }
        earlier(window.base, tx, mode, &own, &mut plans)?;
        Ok(Judge {
            tx_id: tx.tx_id.clone(),
            author: tx.author.clone(),
            before: window.before.len(),
            next: records.len(),
            records,
            plans,
            labels,
            base: window.base,
            hits: Vec::new(),
        })
    }

    /// Judges record `rec` of the window (`before` first, then `after`), given the states
    /// before and after it. Records are stepped from the head down, each once.
    pub fn step(&mut self, rec: usize, before: &Project, after: &Project) -> Result<(), CoreError> {
        if rec + 1 != self.next {
            return Err(invalid_format(
                "seen window",
                format!("record {rec} stepped after record {}", self.next),
            ));
        }
        self.next = rec;
        // The base is the state after the last record before it (before the first record
        // when the window holds none before it).
        let at_base = match self.before {
            0 => (rec == 0).then_some(before),
            b => (rec + 1 == b).then_some(after),
        };
        if at_base.is_some_and(|p| p != self.base) {
            return Err(invalid_format(
                "seen window",
                "the rewound state at the base is not the window's base",
            ));
        }
        let c = self.records[rec];
        let addresses = rec < self.before;
        if c.tx.author == self.author {
            if addresses {
                // Through its shifts only, even where it appended in form: a put-back onto a
                // track emptied since followed to the old end would hide another author's
                // change at our place (#714). A span's end stays before a range it re-inserted.
                own_record(c, before, &mut self.plans);
                for plan in &mut self.plans {
                    let ends = plan.spans.iter_mut();
                    for ((t, p), end) in plan.positions.iter_mut().zip(ends) {
                        back(c, t, p)?;
                        if let Some(e) = end {
                            back_as(c, t, e, Assoc::Before)?;
                        }
                    }
                }
            }
            return Ok(());
        }
        let mut theirs: Option<Vec<Footprint>> = None;
        for k in 0..self.plans.len() {
            let plan = &self.plans[k];
            // Positions at or past the end an append made: unhit, they follow to the old end.
            let exempt: Vec<Option<Rational>> = if addresses {
                plan.positions
                    .iter()
                    .map(|(t, p)| exempt(before, after, t, *p))
                    .collect()
            } else {
                Vec::new()
            };
            let (b, a) = (
                Reads::of(plan, before, addresses),
                Reads::of(plan, after, addresses),
            );
            // An entity ours writes that the record's diff names: changed, even where its value
            // came back (a move of its group that left it where it was; a set to its value).
            let named = plan.entities.iter().any(|(id, role)| {
                matches!(role, Role::Writes | Role::Whole | Role::Follows)
                    && c.diff.changes.iter().any(|ch| ch.id == *id)
            });
            if b != a || named {
                let fs = match &mut theirs {
                    Some(fs) => fs,
                    None => theirs.insert(committed_footprints(c)?),
                };
                let hits = self.differences(k, rec, (&b, &a), &exempt, fs);
                self.hits.extend(hits);
            }
            // A span keeps its length through another author's record.
            let plan = &mut self.plans[k];
            follow(plan, &b, &a);
            let ends = plan.spans.iter_mut();
            for (((t, p), end), old) in plan.positions.iter_mut().zip(ends).zip(&exempt) {
                let len = end.map(|e| e.checked_sub(*p)).transpose()?;
                match old {
                    Some(old) => *p = *old,
                    None => back(c, t, p)?,
                }
                if let (Some(e), Some(l)) = (end, len) {
                    *e = p.checked_add(l)?;
                }
            }
        }
        Ok(())
    }

    /// The findings of op `k` against record `rec`, whose reads before and after it differ.
    fn differences(
        &self,
        k: usize,
        rec: usize,
        (b, a): (&Reads, &Reads),
        exempt: &[Option<Rational>],
        theirs: &[Footprint],
    ) -> Vec<Hit> {
        let c = self.records[rec];
        let plan = &self.plans[k];
        let (fp, created) = &self.labels[k];
        let hit = |reason, changes, shifts| Hit {
            op: k,
            reason,
            rec,
            changes,
            shifts,
        };
        let mut out = Vec::new();
        // A position first: within one record, what moved names it best; what met each that
        // differs is named.
        let moved: Vec<(&str, bool)> = plan
            .positions
            .iter()
            .zip(b.positions.iter().zip(&a.positions))
            .zip(exempt)
            .filter(|((_, (x, y)), old)| old.is_none() && x != y)
            .map(|(((t, _), (x, y)), _)| (t.as_str(), x.cut != y.cut))
            .collect();
        if !moved.is_empty() {
            let (changes, shifts) = geometry(c, &moved);
            out.push(hit(reasons::MOVED_SINCE_SEEN, changes, shifts));
        }
        let (mut removed, mut changed, mut whole) = (Vec::new(), Vec::new(), false);
        // The transitions at a changed item's cuts, which its value holds.
        let mut cuts: Vec<String> = Vec::new();
        // The containers of what changed: a change of theirs may be what moved it.
        let mut chain: Vec<String> = Vec::new();
        for (((id, role), eb), ea) in plan.entities.iter().zip(&b.entities).zip(&a.entities) {
            let named = matches!(role, Role::Writes | Role::Whole | Role::Follows)
                && c.diff.changes.iter().any(|ch| ch.id == *id);
            if eb == ea {
                if named {
                    changed.push(id.clone());
                }
                continue;
            }
            match (role, eb.is_some(), ea.is_some()) {
                // A followed entity's removal is no conflict; one made or changed since is.
                (Role::Follows, true, false) => {}
                (_, true, false) => removed.push(id.clone()),
                (r, _, _) => {
                    whole |= *r == Role::Whole;
                    changed.push(id.clone());
                    cuts.extend([eb, ea].into_iter().flatten().flat_map(|e| e.cuts.clone()));
                }
            }
            for x in [eb, ea].into_iter().flatten().flat_map(|e| &e.chain) {
                if !chain.contains(x) {
                    chain.push(x.clone());
                }
            }
        }
        #[cfg(feature = "test-hooks")]
        if DROP_ENTITY_HITS.with(std::cell::Cell::get) {
            removed.clear();
            changed.clear();
        }
        if !removed.is_empty() {
            out.push(hit(
                reasons::REMOVED,
                removed_changes(c, &removed, &chain),
                Vec::new(),
            ));
        }
        if !changed.is_empty() {
            let names = [changed, cuts].concat();
            let (reason, changes) = label(c, (fp, created), theirs, (&names, &chain), whole);
            // A ripple moves an item with a shift only.
            let shifts = c
                .diff
                .shifts
                .iter()
                .filter(|s| chain.contains(&s.track))
                .cloned()
                .collect();
            out.push(hit(reason, changes, shifts));
        }
        let above = |n: usize| plan.above.get(n).copied().unwrap_or_default();
        let nb = plan
            .neighbours
            .iter()
            .zip(b.neighbours.iter().zip(&a.neighbours));
        let mut nb = nb.enumerate();
        if let Some((_, (item, _))) = nb.find(|(n, (_, (x, y)))| neighbours_differ(x, y, above(*n)))
        {
            let track = [b, a]
                .iter()
                .flat_map(|r| r.entities.iter().zip(&plan.entities))
                .find_map(|(e, (id, _))| {
                    (id == item).then(|| e.as_ref()?.chain.first().cloned())?
                });
            let geo = |t: String| geometry(c, &[(&t, false)]);
            let (changes, shifts) = track.map(geo).unwrap_or_default();
            out.push(hit(reasons::CHANGED_SINCE_SEEN, changes, shifts));
        }
        if let (Some(list), true) = (&plan.slot, b.slot != a.slot) {
            out.push(hit(
                reasons::SAME_PARAM,
                slot_changes(c, theirs, list),
                Vec::new(),
            ));
        }
        out
    }

    /// The conflicts found, one per op hit: `None` when nothing of another author met it.
    /// `INVALID_FORMAT` when a record of the window was never stepped.
    pub fn finish(self) -> Result<Option<Conflicts>, CoreError> {
        if self.next != 0 {
            return Err(invalid_format(
                "seen window",
                format!("records below {} were never stepped", self.next),
            ));
        }
        Ok(judged(
            &self.tx_id,
            &self.records,
            self.plans.len(),
            self.hits,
        ))
    }

    /// The judgment of op `op` of `tx`, one that could not be applied (the store's fresh apply
    /// failed): judged by what it names (its footprint with an empty diff) against the
    /// window's records of other authors, never replayed, under its own index; what our
    /// earlier ops name as created is ours.
    pub fn failed_op(
        tx: &Tx,
        op: usize,
        window: &Window<'_>,
    ) -> Result<Option<Conflicts>, CoreError> {
        let records: Vec<&CommittedTx> = window.before.iter().chain(window.after).collect();
        let Some(failed) = tx.ops.get(op) else {
            return Ok(None);
        };
        let none = Diff::default();
        let created: BTreeSet<String> = tx.ops[..op]
            .iter()
            .flat_map(|o| footprint(o, &none).creates)
            .collect();
        let fp = footprint(failed, &none);
        let mut hits = Vec::new();
        for (i, c) in records.iter().enumerate() {
            if c.tx.author != tx.author {
                let theirs = committed_footprints(c)?;
                hits.extend(super::seen_entity::failed_hits(
                    op, i, c, &fp, &created, &theirs,
                ));
            }
        }
        Ok(judged(&tx.tx_id, &records, tx.ops.len(), hits))
    }
}

/// The entities footprint `fp` names, each with how it is read; none our transaction made
/// (`created`, or a placeholder).
/// `copies`: what it uses is read by its value.
fn entities(fp: &Footprint, created: &BTreeSet<String>, copies: bool) -> Vec<(String, Role)> {
    let used = if copies { Role::Writes } else { Role::Uses };
    let follows = |x: &String| fp.follows.contains(x);
    let all = fp
        .overwrites
        .iter()
        .map(|x| (x, Role::Whole))
        .chain(fp.touches.iter().map(|(x, _)| {
            let role = if follows(x) {
                Role::Follows
            } else {
                Role::Writes
            };
            (x, role)
        }))
        .chain(fp.removes.iter().map(|x| (x, Role::Writes)))
        // One it makes under a literal id (a pin's key, a put-back): nobody else's may be there.
        .chain(fp.creates.iter().map(|x| (x, Role::Writes)))
        .chain(fp.uses.iter().map(|x| (x, used)));
    let mut out: Vec<(String, Role)> = Vec::new();
    for (x, role) in all {
        if x.contains('$') || created.contains(x) {
            continue;
        }
        match out.iter_mut().find(|(y, _)| y == x) {
            Some((_, r)) => *r = (*r).min(role),
            None => out.push((x.clone(), role)),
        }
    }
    out
}

/// The window's states from `head` down: each record's inverse (`inverses[i]`, as its apply
/// returned it, in window order) replayed on the state after it gives the state before it, and
/// `f(i, before, after)` is called for each record, the last first. An inverse that does not
/// apply leaves the window unjudgeable: `CONFLICT {reason: SEEN_TOO_OLD}` for `tx_id` (read
/// the branch again), and the state it left half rewound is never handed on.
///
/// The head is copied twice, never per record: both copies are rewound in place, `before` one
/// record ahead of `after`, so each inverse is applied twice (an inverse's apply is a few ops;
/// a copy of a large project is not).
pub fn rewind(
    tx_id: &str,
    head: &Project,
    inverses: &[&[Op]],
    mut f: impl FnMut(usize, &Project, &Project) -> Result<(), CoreError>,
) -> Result<(), CoreError> {
    if inverses.is_empty() {
        return Ok(());
    }
    let (mut before, mut after) = (head.clone(), head.clone());
    for (i, inverse) in inverses.iter().enumerate().rev() {
        let mut ids = LazyIds {
            frame: &after,
            start: None,
            ids: None,
        };
        before = undo(tx_id, before, inverse, &mut ids)?;
        let start = ids.start;
        f(i, &before, &after)?;
        if i > 0 {
            // The same inverse on the same state from the same counters: it applies as it did
            // on `before` (and takes no id when that took none).
            after = undo(tx_id, after, inverse, &mut start.unwrap_or_default())?;
            // Checked in debug builds only: a release build relies on apply being deterministic
            // (the same state and the same counters give the same result).
            debug_assert!(after == before, "an inverse replayed twice differs");
        }
    }
    Ok(())
}

/// `project` with `inverse` replayed on it (Replay mode), in place; `SEEN_TOO_OLD` when it
/// does not apply.
fn undo(
    tx_id: &str,
    project: Project,
    inverse: &[Op],
    ids: &mut dyn IdAlloc,
) -> Result<Project, CoreError> {
    let env = ApplyEnv::default();
    apply_owned(
        project,
        SCHEMA_VERSION,
        inverse,
        ids,
        ApplyMode::Replay,
        env,
    )
    .map(|a| a.project)
    .map_err(|_| too_old(tx_id))
}

/// The ids an inverse replayed on `frame` takes: `MemIds::after(frame)`, counted only when it
/// takes one. An inverse names its entities by their ids, so it seldom does, and the count is
/// a pass over every id of the project.
struct LazyIds<'p> {
    frame: &'p Project,
    /// The counters as `frame` set them, once counted.
    start: Option<MemIds>,
    ids: Option<MemIds>,
}

impl IdAlloc for LazyIds<'_> {
    fn next(&mut self, kind: IdKind) -> String {
        let (frame, start) = (self.frame, &mut self.start);
        self.ids
            .get_or_insert_with(|| start.insert(MemIds::after(frame)).clone())
            .next(kind)
    }
}

/// `CONFLICT {reason: SEEN_TOO_OLD}`: the window cannot be judged.
fn too_old(tx_id: &str) -> CoreError {
    Conflicts::one(Conflict::new(tx_id, 0, reasons::SEEN_TOO_OLD, None)).into()
}

/// [`Judge`] over `window`, its states rebuilt from `head` (the state after its last record)
/// with each record's inverse ([`rewind`]). A window of more than [`SEEN_WINDOW_MAX`] records
/// is `SEEN_TOO_OLD` before anything is judged or rewound.
pub fn judge_rewinding(
    tx: &Tx,
    own: &Diff,
    window: &Window<'_>,
    head: &Project,
    inverses: &[&[Op]],
) -> Result<Option<Conflicts>, CoreError> {
    if window.before.len() + window.after.len() > SEEN_WINDOW_MAX {
        return Err(too_old(&tx.tx_id));
    }
    let mut judge = Judge::new(tx, own, window)?;
    rewind(&tx.tx_id, head, inverses, |i, b, a| judge.step(i, b, a))?;
    judge.finish()
}
