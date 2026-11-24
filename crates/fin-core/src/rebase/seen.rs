//! The seen-rev judgment (arch D41, #303; sub-project 4 §4.3). A write whose author last read
//! the branch at `seenRev` is judged over the window `(w, head]`, `w = min(seenRev, baseRev)`,
//! against the records of other authors there ([`seen_conflicts`]). A record of the write's own
//! author is never judged: it only moves the frame.
//!
//! - **Entities, the whole window** (`seen_entity`): ours changes, removes, puts back or
//!   uses an entity another author's record removed, even if a later record put it back
//!   (`REMOVED`); the rebase's rules (`entity_conflict_in`, `overwrite_conflict`); ours changes,
//!   removes or puts back an entity another author's record touched, created or removed, or
//!   one nested in it (`CHANGED_SINCE_SEEN`). One ours follows keeps its meaning; one an
//!   earlier op of ours created is never judged. [`seen_entity_conflicts`] judges this rule
//!   alone for an op that could not be applied, by what it names.
//! - **Addresses, before the base `(w, baseRev]`** (`seen_pos`). The ops are the ones sent, so
//!   the rule is about what their author could not have seen, read in each op's own frame with
//!   the engine's readers: a shift that moved a position (`MOVED_SINCE_SEEN`), a change of the
//!   item edge a position is anchored to (`CHANGED_SINCE_SEEN`), a change that could have
//!   moved a track end with no shift (`CHANGED_SINCE_SEEN`, `seen_end`), a use of the list a
//!   slot is in (`SAME_PARAM`), a content-offset change of the item an item-relative offset
//!   is on (`CHANGED_SINCE_SEEN`; read from the ops as sent, before canonicalization).
//! - **After the base `(baseRev, head]`: identity.** The engine rebases the write as any stale
//!   commit, and the store commits it only when the rebased ops are the ones sent
//!   ([`remap_conflict`], whoever wrote the records between).
//!
//! One conflict per op that meets the window: `REMOVED` wins, then `SAME_EDGE`/`SAME_PARAM`,
//! then `CHANGED_SINCE_SEEN`/`MOVED_SINCE_SEEN`; within one tier the earliest record is named
//! (an offset finding, then an entity finding, before an address finding of the same record).
//! Each conflict's `details.since` is a [`Since`] holding the entries that caused it; the
//! store adds the error's `details.seen` ([`SeenWindow`]).
//!
//! The readers replay the tx in [`Window::mode`], the mode the store applied it in; without
//! one it is inferred from its ops (`Op::is_internal`), which misreads an internal batch of
//! client op variants (a strict trim and an insert).

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::apply::{ApplyMode, canonicalize_mode};
use crate::error::CoreError;
use crate::model::Project;
use crate::ops::Op;
use crate::tx::{Change, CommittedTx, Diff, Shift, Tx};

use super::conflict::{Conflict, Conflicts, reasons};
use super::engine::own_frame;
use super::footprint::{Footprint, committed_footprints, footprint};
use super::seen_entity::{Records, met, op_hits};

/// The records of the window in rev order, split at the tx's base, and the project at that
/// base (the frame the tx's ops and `own` diff were made in).
#[derive(Debug, Clone, Copy)]
pub struct Window<'a> {
    pub base: &'a Project,
    /// `(min(seenRev, baseRev), baseRev]`.
    pub before: &'a [CommittedTx],
    /// `(baseRev, head]`.
    pub after: &'a [CommittedTx],
    /// The mode the tx was applied in; `None`: inferred from its ops.
    pub mode: Option<ApplyMode>,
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
    let theirs = their_footprints(tx, &records)?;
    let before = &theirs[..window.before.len()];
    // Item-relative offsets as sent: canonicalizing a time form at the base reads it in a
    // frame its author had not seen.
    let mut hits = super::seen_pos::offset_hits(tx, None, window.before, before);
    let mode = window.mode.unwrap_or_else(|| infer_mode(tx));
    // Keyframe ops name the keys they meet at the base, as the engine reads them.
    let canonical = canonicalize_mode(window.base, tx, mode);
    let tx = canonical.as_ref().unwrap_or(tx);
    let (own, mapping) = own_frame(&tx.ops, own)?;
    let w = Records {
        records: &records,
        theirs: &theirs,
    };
    let mut created = BTreeSet::new();
    for (k, (op, d)) in tx.ops.iter().zip(&own).enumerate() {
        let fp = footprint(op, d);
        let wrote = !(d.changes.is_empty() && d.shifts.is_empty());
        hits.extend(op_hits(k, &fp, wrote, &created, &w));
        created.extend(fp.creates.iter().cloned());
    }
    hits.extend(super::seen_pos::hits(
        window.base,
        tx,
        mode,
        &mapping,
        window.before,
        before,
    )?);
    Ok(judged(&tx.tx_id, &records, tx.ops.len(), hits))
}

/// The entity rule alone for op `op` of `tx`, one that could not be applied (the store's
/// fresh apply failed): judged by what it names (its footprint with an empty diff), never
/// replayed, under its own index; what our earlier ops name as created is ours.
pub fn seen_entity_conflicts(
    tx: &Tx,
    op: usize,
    window: &Window<'_>,
) -> Result<Option<Conflicts>, CoreError> {
    let records: Vec<&CommittedTx> = window.before.iter().chain(window.after).collect();
    let Some(failed) = tx.ops.get(op) else {
        return Ok(None);
    };
    if records.iter().all(|c| c.tx.author == tx.author) {
        return Ok(None);
    }
    let theirs = their_footprints(tx, &records)?;
    let before = &theirs[..window.before.len()];
    let none = Diff::default();
    let created: BTreeSet<String> = tx.ops[..op]
        .iter()
        .flat_map(|o| footprint(o, &none).creates)
        .collect();
    let w = Records {
        records: &records,
        theirs: &theirs,
    };
    let mut hits = op_hits(op, &footprint(failed, &none), true, &created, &w);
    hits.extend(super::seen_pos::offset_hits(
        tx,
        Some(op),
        window.before,
        before,
    ));
    Ok(judged(&tx.tx_id, &records, tx.ops.len(), hits))
}

/// The mode a tx is replayed in when the caller names none: internal when an op is.
pub(super) fn infer_mode(tx: &Tx) -> ApplyMode {
    if tx.ops.iter().any(Op::is_internal) {
        ApplyMode::Internal
    } else {
        ApplyMode::Client
    }
}

/// Per record, its ops' footprints when another author than `tx`'s made it.
fn their_footprints(
    tx: &Tx,
    records: &[&CommittedTx],
) -> Result<Vec<Option<Vec<Footprint>>>, CoreError> {
    records
        .iter()
        .map(|c| {
            (c.tx.author != tx.author)
                .then(|| committed_footprints(c))
                .transpose()
        })
        .collect()
}

/// The best finding of each of `n` ops ([`rank`]), as conflicts.
pub(super) fn judged(
    tx_id: &str,
    records: &[&CommittedTx],
    n: usize,
    hits: Vec<Hit>,
) -> Option<Conflicts> {
    let mut best: Vec<Option<Hit>> = (0..n).map(|_| None).collect();
    for h in hits {
        let slot = &mut best[h.op];
        if slot.as_ref().is_none_or(|b| rank(&h) < rank(b)) {
            *slot = Some(h);
        }
    }
    let all = best
        .into_iter()
        .flatten()
        .map(|h| conflict(tx_id, records[h.rec], h))
        .collect();
    Conflicts::new(all)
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
/// op's positions name (with none, on the tracks `c` records the op's items on; every shift
/// when it records none of them), its changes of the entities the op names.
fn remap_met(c: &CommittedTx, op: &Op) -> (Vec<Change>, Vec<Shift>) {
    let mut op = op.clone();
    let ids: Vec<String> = op.ids().into_iter().map(str::to_string).collect();
    let mut tracks: Vec<String> = op.positions_mut().into_iter().map(|(t, _)| t).collect();
    if tracks.is_empty() {
        tracks = c
            .diff
            .changes
            .iter()
            .filter(|ch| ids.contains(&ch.id))
            .filter_map(|ch| ch.track.clone())
            .collect();
    }
    let shifts = c
        .diff
        .shifts
        .iter()
        .filter(|s| tracks.is_empty() || tracks.contains(&s.track))
        .cloned()
        .collect();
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
