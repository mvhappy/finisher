//! The seen-rev judgment's entity labels (`seen_judge`, D41). The judge finds that an entity
//! an op writes changed by comparing states; what it is called comes from the rebase's rules,
//! which label and never pass:
//! - an entity that existed before the record and not after → `REMOVED` (the removals of it);
//! - the same edge or parameter ([`entity_conflict_in`]), a put-back's ([`overwrite_conflict`])
//!   → `SAME_EDGE`/`SAME_PARAM` (the changes of that edge or parameter, or on what is put back);
//! - otherwise `CHANGED_SINCE_SEEN` (the record's changes of those entities, of what is nested in
//!   them and of their containers).
//!
//! An op that could not be applied has no states to compare: [`failed_hits`] judges what it
//! names against each record's diff instead.

use std::collections::BTreeSet;

use crate::tx::{Change, ChangeKind, CommittedTx};

use super::conflict::reasons;
use super::footprint::{Footprint, Touch, entity_conflict_in, overwrite_conflict};
use super::seen::Hit;

/// Whether `y` is `x` or nested in it (`x/…`).
fn within(x: &str, y: &str) -> bool {
    y == x || y.strip_prefix(x).is_some_and(|r| r.starts_with('/'))
}

/// Whether `f` touched, created or removed `x` or an entity nested in it.
fn meets(x: &str, f: &Footprint) -> bool {
    f.touches.iter().any(|(y, _)| within(x, y))
        || f.creates.iter().chain(&f.removes).any(|y| within(x, y))
}

/// The changes of record `c` on the entities `names` (or nested in them).
pub(super) fn met(c: &CommittedTx, names: &[String]) -> Vec<Change> {
    c.diff
        .changes
        .iter()
        .filter(|ch| names.iter().any(|x| within(x, &ch.id)))
        .cloned()
        .collect()
}

/// The changes of record `c` of an edge or parameter ours (`fp`) changes too.
fn same_met(c: &CommittedTx, fp: &Footprint) -> Vec<Change> {
    c.diff
        .changes
        .iter()
        .filter(|ch| {
            fp.touches.iter().any(|(x, t)| {
                *x == ch.id
                    && match t {
                        Touch::Edge(e) => ch.edge == Some(*e),
                        Touch::Param(p) => ch.path.as_ref() == Some(p),
                        Touch::Exists => false,
                    }
            })
        })
        .cloned()
        .collect()
}

/// The changes of record `c` (`fs`: its ops' footprints) on what ours puts back (`names`): of
/// one of them or nested in it, on a put-back track or timeline, or made by an op that placed
/// something on one (a marker's change names neither: its op uses the timeline).
fn put_back_met(c: &CommittedTx, fs: &[Footprint], names: &[String]) -> Vec<Change> {
    let on = |ch: &Change, x: &String| {
        let f = usize::try_from(ch.op).ok().and_then(|o| fs.get(o));
        within(x, &ch.id)
            || ch.track.as_ref() == Some(x)
            || ch.timeline.as_ref() == Some(x)
            || f.is_some_and(|f| f.tracks.contains(x) || f.uses.contains(x))
    };
    c.diff
        .changes
        .iter()
        .filter(|ch| names.iter().any(|x| on(ch, x)))
        .cloned()
        .collect()
}

// ---- the state judgment's labels (`seen_judge`) ----

/// The changes of record `c` that removed an entity of `ids`: its own removal, one of what is
/// nested in it, or of what it was in (an effect goes with its item: `chain`, the containers
/// read). A link group dissolved by an unlink is a removal of the group.
pub(super) fn removed_changes(c: &CommittedTx, ids: &[String], chain: &[String]) -> Vec<Change> {
    c.diff
        .changes
        .iter()
        .filter(|ch| {
            ch.change == ChangeKind::Removed
                && (chain.contains(&ch.id)
                    || ids.iter().any(|x| within(x, &ch.id) || within(&ch.id, x)))
        })
        .cloned()
        .collect()
}

/// The reason and `since.changes` of record `c` (`theirs`: its ops' footprints) changing the
/// entities `changed` (in containers `chain`; with the transitions at a changed item's cuts,
/// which its value holds) that op `fp` writes (`created`: what our earlier
/// ops made; `whole`: one of them is put back whole): the rebase's rules name the same edge or
/// parameter, or a put-back ([`overwrite_conflict`]); otherwise `CHANGED_SINCE_SEEN` with the
/// changes of those entities or of their containers.
pub(super) fn label(
    c: &CommittedTx,
    (fp, created): (&Footprint, &BTreeSet<String>),
    theirs: &[Footprint],
    (changed, chain): (&[String], &[String]),
    whole: bool,
) -> (&'static str, Vec<Change>) {
    let tagged: Vec<(usize, &Footprint)> = theirs.iter().map(|f| (0, f)).collect();
    if whole && let Some((reason, _)) = overwrite_conflict(fp, created, &tagged) {
        let put_back: Vec<String> = fp
            .overwrites
            .iter()
            .filter(|x| !x.starts_with('$') && !created.contains(*x))
            .cloned()
            .collect();
        return (reason, put_back_met(c, theirs, &put_back));
    }
    if let Some((reason, _)) = entity_conflict_in(fp, created, &tagged)
        && reason != reasons::REMOVED
    {
        let mut changes = same_met(c, fp);
        if changes.is_empty() {
            changes = met_in(c, changed, chain);
        }
        return (reason, changes);
    }
    (reasons::CHANGED_SINCE_SEEN, met_in(c, changed, chain))
}

/// The changes of record `c` on the entities `names` (or nested in them) or on their
/// containers `chain` themselves.
fn met_in(c: &CommittedTx, names: &[String], chain: &[String]) -> Vec<Change> {
    c.diff
        .changes
        .iter()
        .filter(|ch| names.iter().any(|x| within(x, &ch.id)) || chain.contains(&ch.id))
        .cloned()
        .collect()
}

/// The findings of op `op` (footprint `fp`, from what it names) against record `rec`, `c`
/// (`theirs`: its ops' footprints), for an op that could not be applied: an entity it needs
/// that `c` removed (`REMOVED`), the rebase's rules, or a change of one it writes or of one
/// nested in it (`CHANGED_SINCE_SEEN`). What our earlier ops made (`created`) is ours.
pub(super) fn failed_hits(
    op: usize,
    rec: usize,
    c: &CommittedTx,
    fp: &Footprint,
    created: &BTreeSet<String>,
    theirs: &[Footprint],
) -> Vec<Hit> {
    let ours = |ids: Vec<&String>| -> Vec<String> {
        let mut v: Vec<String> = ids
            .into_iter()
            .filter(|x| !x.starts_with('$') && !created.contains(*x) && !fp.follows.contains(x))
            .cloned()
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let hit = |reason, changes| Hit {
        op,
        reason,
        rec,
        changes,
        shifts: Vec::new(),
    };
    let mut out = Vec::new();
    let needed = ours(fp.touches.iter().map(|(x, _)| x).chain(&fp.uses).collect());
    let gone: Vec<String> = needed
        .iter()
        .filter(|x| theirs.iter().any(|f| f.removes.contains(x)))
        .cloned()
        .collect();
    if !gone.is_empty() {
        out.push(hit(reasons::REMOVED, removed_changes(c, &gone, &[])));
    }
    let tagged: Vec<(usize, &Footprint)> = theirs.iter().map(|f| (0, f)).collect();
    if let Some((reason, _)) = entity_conflict_in(fp, created, &tagged)
        && reason != reasons::REMOVED
    {
        let mut changes = same_met(c, fp);
        if changes.is_empty() {
            changes = met(c, &needed);
        }
        out.push(hit(reason, changes));
    }
    let writes = ours(
        fp.touches
            .iter()
            .map(|(x, _)| x)
            .chain(&fp.removes)
            .chain(&fp.overwrites)
            .chain(&fp.creates)
            .collect(),
    );
    if theirs.iter().any(|f| writes.iter().any(|x| meets(x, f))) {
        out.push(hit(reasons::CHANGED_SINCE_SEEN, met(c, &writes)));
    }
    out
}
