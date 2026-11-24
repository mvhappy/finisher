//! The seen-rev judgment's entity rule over the whole window (`rebase::seen`, D41), op by op.
//!
//! - **Removed.** Ours changes or uses an entity another author's record removed: the earliest
//!   such record → `REMOVED`, even when a later record put the entity back (an undo of the
//!   removal): ours was written without having seen either. An entity ours follows keeps its
//!   meaning (its removal is no conflict); one an earlier op of ours created is never judged.
//! - **The rebase's rules** ([`entity_conflict_in`], [`overwrite_conflict`]) unchanged.
//! - **Wider.** Ours changes, removes or puts back an entity another author's record touched in
//!   any way, created or removed, or one nested in it (`X/…`) → `CHANGED_SINCE_SEEN`.
//!
//! Each finding carries the entries of the record that caused it (`since.changes`): for a
//! removal, the removals of what ours needs; for a same edge or parameter, the changes of that
//! edge or parameter; for the wider rule, the changes of what ours changes.

use std::collections::BTreeSet;

use crate::tx::{Change, ChangeKind, CommittedTx};

use super::conflict::reasons;
use super::footprint::{Footprint, Touch, entity_conflict_in, overwrite_conflict};
use super::seen::{Hit, Theirs};

/// The window's records (`before` first) and, per record, its ops' footprints when another
/// author made it.
pub(super) struct Records<'a> {
    pub records: &'a [&'a CommittedTx],
    pub theirs: &'a Theirs,
}

impl Records<'_> {
    /// Each footprint of another author, tagged with its record's index in the window.
    fn tagged(&self) -> Vec<(usize, &Footprint)> {
        self.theirs
            .iter()
            .enumerate()
            .filter_map(|(i, f)| Some((i, f.as_ref()?)))
            .flat_map(|(i, fs)| fs.iter().map(move |f| (i, f)))
            .collect()
    }
}

/// The findings of op `k` (footprint `fp`; `wrote`: whether its own diff recorded anything),
/// `created` holding what our earlier ops created.
pub(super) fn op_hits(
    k: usize,
    fp: &Footprint,
    wrote: bool,
    created: &BTreeSet<String>,
    w: &Records<'_>,
) -> Vec<Hit> {
    let tagged = w.tagged();
    let ours = |ids: Vec<&String>| -> Vec<String> {
        let mut v: Vec<String> = ids
            .into_iter()
            .filter(|x| !x.starts_with('$') && !created.contains(*x))
            .cloned()
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let mut out = Vec::new();
    // What ours needs to exist: what it touches or uses, but what it follows.
    let needed = ours(
        fp.touches
            .iter()
            .map(|(x, _)| x)
            .chain(&fp.uses)
            .filter(|x| !fp.follows.contains(*x))
            .collect(),
    );
    out.extend(removed_hit(k, &needed, w));
    // A removal is found above, earliest first, whatever was re-created since.
    if let Some((reason, rec)) = entity_conflict_in(fp, created, &tagged)
        && reason != reasons::REMOVED
    {
        let mut changes = same_met(w.records[rec], fp);
        if changes.is_empty() {
            changes = met(w.records[rec], &needed);
        }
        out.push(hit(k, reason, rec, changes));
    }
    if wrote && let Some((reason, rec)) = overwrite_conflict(fp, created, &tagged) {
        let put_back = ours(fp.overwrites.iter().collect());
        let fs = w.theirs[rec].as_deref().unwrap_or_default();
        out.push(hit(
            k,
            reason,
            rec,
            put_back_met(w.records[rec], fs, &put_back),
        ));
    }
    // The wider rule: what ours changes, removes or puts back (not what it follows).
    let changed = ours(
        fp.touches
            .iter()
            .map(|(x, _)| x)
            .filter(|x| !fp.follows.contains(*x))
            .chain(&fp.removes)
            .chain(&fp.overwrites)
            .collect(),
    );
    let first = w.theirs.iter().position(|f| {
        f.as_ref()
            .is_some_and(|fs| fs.iter().any(|f| changed.iter().any(|x| meets(x, f))))
    });
    if let Some(rec) = first {
        let changes = met(w.records[rec], &changed);
        out.push(hit(k, reasons::CHANGED_SINCE_SEEN, rec, changes));
    }
    out
}

/// The earliest record of another author that removed an entity of `needed`, with its
/// removals of them.
fn removed_hit(k: usize, needed: &[String], w: &Records<'_>) -> Option<Hit> {
    w.theirs.iter().enumerate().find_map(|(i, f)| {
        let gone: Vec<&String> = needed
            .iter()
            .filter(|x| f.iter().flatten().any(|f| f.removes.contains(*x)))
            .collect();
        (!gone.is_empty()).then(|| {
            let changes = w.records[i]
                .diff
                .changes
                .iter()
                .filter(|ch| ch.change == ChangeKind::Removed && gone.contains(&&ch.id))
                .cloned()
                .collect();
            hit(k, reasons::REMOVED, i, changes)
        })
    })
}

pub(super) fn hit(op: usize, reason: &'static str, rec: usize, changes: Vec<Change>) -> Hit {
    Hit {
        op,
        reason,
        rec,
        changes,
        shifts: Vec::new(),
    }
}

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

/// The changes of record `c` that removed an entity of `ids`.
pub(super) fn removed_changes(c: &CommittedTx, ids: &[String]) -> Vec<Change> {
    c.diff
        .changes
        .iter()
        .filter(|ch| ch.change == ChangeKind::Removed && ids.contains(&ch.id))
        .cloned()
        .collect()
}

/// The reason and `since.changes` of record `c` (`theirs`: its ops' footprints) changing the
/// entities `changed` (in containers `chain`) that op `fp` writes (`created`: what our earlier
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
/// (`theirs`: its ops' footprints), for an op that could not be applied: its entities removed
/// (`REMOVED`), the rebase's rules, or any change of one it writes or of one nested in it
/// (`CHANGED_SINCE_SEEN`).
pub(super) fn failed_hits(
    op: usize,
    rec: usize,
    c: &CommittedTx,
    fp: &Footprint,
    created: &BTreeSet<String>,
    theirs: &[Footprint],
) -> Vec<Hit> {
    let one: [Option<Vec<Footprint>>; 1] = [Some(theirs.to_vec())];
    let records = [c];
    let w = Records {
        records: &records,
        theirs: &one,
    };
    op_hits(op, fp, true, created, &w)
        .into_iter()
        .map(|h| Hit { rec, ..h })
        .collect()
}
