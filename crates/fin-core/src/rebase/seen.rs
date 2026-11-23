//! The seen-rev judgment (arch D41, #303; sub-project 4 §4.3). A write whose author last read
//! the branch at `seenRev` is judged over the window `(w, head]`, `w = min(seenRev, baseRev)`,
//! against the records of other authors there ([`seen_conflicts`]). A record of the write's own
//! author is never judged: it only moves the frame.
//!
//! - **Entities, the whole window.** The rebase's rules run unchanged ([`entity_conflict_in`],
//!   [`overwrite_conflict`]), then a wider one: ours changes, removes or puts back an entity that
//!   another author's record touched in any way, created or removed, or one nested in it
//!   (`X/…`) → `CHANGED_SINCE_SEEN`. An entity ours only uses (an asset, a track as a container,
//!   an ordered list) conflicts only when removed; one ours follows keeps its meaning (a removal
//!   is no conflict, a matching touch is); one an earlier op of ours created is never judged.
//! - **Addresses, before the base `(w, baseRev]`** (`seen_pos`). The ops are the ones sent, so
//!   the rule is about what their author could not have seen, read in each op's own frame with
//!   the engine's readers: a shift that moved a position (`MOVED_SINCE_SEEN`), a change of the
//!   item edge a position is anchored to (`CHANGED_SINCE_SEEN`), a change that could have
//!   moved a track end with no shift (`CHANGED_SINCE_SEEN`, `seen_end`), a use of the list a
//!   slot is in (`SAME_PARAM`). A content offset is the entity rule's: a start trim touches the
//!   item.
//! - **After the base `(baseRev, head]`: identity.** The engine rebases the write as any stale
//!   commit, and the store commits it only when the rebased ops are the ones sent
//!   ([`remap_conflict`], whoever wrote the records between).
//!
//! One conflict per op that meets the window: `REMOVED` wins, then `SAME_EDGE`/`SAME_PARAM`,
//! then `CHANGED_SINCE_SEEN`/`MOVED_SINCE_SEEN`; within one tier the earliest record is named
//! (an entity finding before an address finding of the same record). Each conflict's
//! `details.since` is a [`Since`]; the store adds the error's `details.seen` ([`SeenWindow`]).

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::apply::canonicalize;
use crate::error::CoreError;
use crate::model::Project;
use crate::ops::Op;
use crate::tx::{Change, CommittedTx, Diff, Shift, Tx};

use super::conflict::{Conflict, Conflicts, reasons};
use super::engine::own_frame;
use super::footprint::{
    Footprint, committed_footprints, entity_conflict_in, footprint, overwrite_conflict,
};

/// The records of the window in rev order, split at the tx's base, and the project at that
/// base (the frame the tx's ops and `own` diff were made in).
#[derive(Debug, Clone, Copy)]
pub struct Window<'a> {
    pub base: &'a Project,
    /// `(min(seenRev, baseRev), baseRev]`.
    pub before: &'a [CommittedTx],
    /// `(baseRev, head]`.
    pub after: &'a [CommittedTx],
}

/// `Conflict.details.since`: the other author's record a seen-rev conflict names, with the
/// entries of its diff that met ours (`changes` for an entity, `shifts` for a position).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Since {
    pub rev: u64,
    pub author: String,
    pub changes: Vec<Change>,
    pub shifts: Vec<Shift>,
}

/// The `CONFLICT` error's `details.seen`: the window a write was judged over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeenWindow {
    pub seen_rev: u64,
    pub base_rev: u64,
    pub head: u64,
    pub branch: String,
}

/// One finding: op `op` meets record `rec` (an index into the window, `before` first).
#[derive(Debug)]
pub(super) struct Hit {
    pub op: usize,
    pub reason: &'static str,
    pub rec: usize,
    pub changes: Vec<Change>,
    pub shifts: Vec<Shift>,
}

/// Per record of the window, its ops' footprints when another author made it.
pub(super) type Theirs = [Option<Vec<Footprint>>];

/// The conflicts of `tx` (as sent, made at `window.base`) with the window's records of other
/// authors; `own` is its diff at the base. `None` when nothing of another author met it.
/// Pure: no store, no I/O. `INVALID_FORMAT` for a record whose diff does not match its ops.
pub fn seen_conflicts(
    tx: &Tx,
    own: &Diff,
    window: &Window<'_>,
) -> Result<Option<Conflicts>, CoreError> {
    let records: Vec<&CommittedTx> = window.before.iter().chain(window.after).collect();
    if records.iter().all(|c| c.tx.author == tx.author) {
        return Ok(None);
    }
    // Keyframe ops name the keys they meet at the base, as the engine reads them.
    let canonical = canonicalize(window.base, tx);
    let tx = canonical.as_ref().unwrap_or(tx);
    let theirs = records
        .iter()
        .map(|c| {
            (c.tx.author != tx.author)
                .then(|| committed_footprints(c))
                .transpose()
        })
        .collect::<Result<Vec<_>, CoreError>>()?;
    let (own, mapping) = own_frame(&tx.ops, own)?;
    let mut hits = entity_hits(tx, &own, &records, &theirs);
    let before = &theirs[..window.before.len()];
    hits.extend(super::seen_pos::hits(
        window.base,
        tx,
        &mapping,
        window.before,
        before,
    )?);
    let mut best: Vec<Option<Hit>> = (0..tx.ops.len()).map(|_| None).collect();
    for h in hits {
        let slot = &mut best[h.op];
        if slot.as_ref().is_none_or(|b| rank(&h) < rank(b)) {
            *slot = Some(h);
        }
    }
    let all = best
        .into_iter()
        .flatten()
        .map(|h| conflict(&tx.tx_id, records[h.rec], h))
        .collect();
    Ok(Conflicts::new(all))
}

/// The conflict of a write with `seenRev` whose rebase over `after` (the records of
/// `(baseRev, head]`) changed its ops (`sent`, canonical at the base, against `rebased`): it is
/// never remapped (D41), so the first op that differs is `MOVED_SINCE_SEEN`, naming the first
/// record of `after` whoever its author is, with what of it met that op ([`remap_met`]).
/// `None` when the ops are unchanged.
pub fn remap_conflict(
    tx_id: &str,
    sent: &[Op],
    rebased: &[Op],
    after: &[CommittedTx],
) -> Option<Conflicts> {
    let k = sent
        .iter()
        .zip(rebased)
        .position(|(a, b)| a != b)
        .or_else(|| (sent.len() != rebased.len()).then(|| sent.len().min(rebased.len())))?;
    let Some(first) = after.first() else {
        return Some(Conflicts::one(Conflict::new(
            tx_id,
            k,
            reasons::MOVED_SINCE_SEEN,
            None,
        )));
    };
    // One of the two lists holds op `k`: the shorter ends there.
    let (changes, shifts) = sent.get(k).or_else(|| rebased.get(k)).map_or_else(
        || (Vec::new(), first.diff.shifts.clone()),
        |op| remap_met(first, op),
    );
    let h = Hit {
        op: k,
        reason: reasons::MOVED_SINCE_SEEN,
        rec: 0,
        changes,
        shifts,
    };
    Some(Conflicts::one(conflict(tx_id, first, h)))
}

/// What of record `c` met `op`, the first op a remap changed: its shifts on the tracks the
/// op's positions name (every shift when it names none), its changes of the entities the op
/// names.
fn remap_met(c: &CommittedTx, op: &Op) -> (Vec<Change>, Vec<Shift>) {
    let mut op = op.clone();
    let tracks: Vec<String> = op.positions_mut().into_iter().map(|(t, _)| t).collect();
    let shifts = c
        .diff
        .shifts
        .iter()
        .filter(|s| tracks.is_empty() || tracks.contains(&s.track))
        .cloned()
        .collect();
    let ids: Vec<String> = op.ids().into_iter().map(str::to_string).collect();
    (met(c, &ids), shifts)
}

/// The tier of a finding's reason, then its record: lower wins.
fn rank(h: &Hit) -> (u8, usize) {
    let tier = match h.reason {
        reasons::REMOVED => 0,
        reasons::SAME_EDGE | reasons::SAME_PARAM => 1,
        _ => 2,
    };
    (tier, h.rec)
}

fn conflict(tx_id: &str, c: &CommittedTx, h: Hit) -> Conflict {
    let since = Since {
        rev: c.rev,
        author: c.tx.author.clone(),
        changes: h.changes,
        shifts: h.shifts,
    };
    let mut out = Conflict::new(tx_id, h.op, h.reason, Some(c.tx.tx_id.clone()));
    out.details = Some(Box::new(json!({ "since": since })));
    out
}

/// The entity rule's findings, op by op (module docs).
fn entity_hits(tx: &Tx, own: &[Diff], records: &[&CommittedTx], theirs: &Theirs) -> Vec<Hit> {
    // Each footprint tagged with its record's index in the window.
    let tagged: Vec<(usize, &Footprint)> = theirs
        .iter()
        .enumerate()
        .filter_map(|(i, f)| Some((i, f.as_ref()?)))
        .flat_map(|(i, fs)| fs.iter().map(move |f| (i, f)))
        .collect();
    let mut created = BTreeSet::new();
    let mut out = Vec::new();
    for (k, (op, d)) in tx.ops.iter().zip(own).enumerate() {
        let fp = footprint(op, d);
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
        let named = ours(
            fp.touches
                .iter()
                .map(|(x, _)| x)
                .chain(&fp.removes)
                .chain(&fp.uses)
                .collect(),
        );
        let wrote = !(d.changes.is_empty() && d.shifts.is_empty());
        if let Some((reason, rec)) = entity_conflict_in(&fp, &created, &tagged) {
            out.push(hit(k, reason, rec, met(records[rec], &named)));
        }
        if wrote && let Some((reason, rec)) = overwrite_conflict(&fp, &created, &tagged) {
            let put_back = ours(fp.overwrites.iter().collect());
            let fs = theirs[rec].as_deref().unwrap_or_default();
            out.push(hit(
                k,
                reason,
                rec,
                put_back_met(records[rec], fs, &put_back),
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
        let first = theirs.iter().position(|f| {
            f.as_ref()
                .is_some_and(|fs| fs.iter().any(|f| changed.iter().any(|x| meets(x, f))))
        });
        if let Some(rec) = first {
            let changes = met(records[rec], &changed);
            out.push(hit(k, reasons::CHANGED_SINCE_SEEN, rec, changes));
        }
        created.extend(fp.creates.iter().cloned());
    }
    out
}

fn hit(op: usize, reason: &'static str, rec: usize, changes: Vec<Change>) -> Hit {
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
fn met(c: &CommittedTx, names: &[String]) -> Vec<Change> {
    c.diff
        .changes
        .iter()
        .filter(|ch| names.iter().any(|x| within(x, &ch.id)))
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
