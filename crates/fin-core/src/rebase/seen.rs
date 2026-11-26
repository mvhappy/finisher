//! The seen-rev judgment (arch D41, #303; sub-project 4 §4.3). A write whose author last read
//! the branch at `seenRev` is judged over the window `(w, head]`, `w = min(seenRev, baseRev)`,
//! against the records of other authors there ([`super::Judge`], `seen_judge`). A record of
//! the write's own author that was judged, or (no copy, or her own copy of a judged edit of
//! hers) that has no compared record below it in the window, only moves the frame; any other
//! record of hers is compared as another author's ([`own_frames`], #746, #760).
//!
//! The judgment compares states, not diffs: each op's reads (`seen_reads`: the entities it
//! writes or uses, its positions and list slot) before and after each record
//! of another author; a difference is that record's hit.
//! - **Before the base `(w, baseRev]`** everything is compared: the ops are the ones sent, so
//!   what is judged is what their author could not have seen.
//! - **After the base `(baseRev, head]`** the entities only. The engine
//!   rebases the write as any stale commit, and the store commits it only when the rebased ops
//!   are the ones sent ([`remap_conflict`], whoever wrote the records between).
//!
//! One conflict per op that meets the window: `REMOVED` wins, then `SAME_EDGE`/`SAME_PARAM`,
//! then `CHANGED_SINCE_SEEN`/`MOVED_SINCE_SEEN`; within one tier the earliest record is named
//! (a position, then an entity, before a neighbour or slot finding of the same record). Each
//! conflict's `details.since` is a [`Since`] holding the entries that caused it; the store adds
//! the error's `details.seen` ([`SeenWindow`]). An op that could not be applied is judged by
//! what it names ([`super::Judge::failed_op`]).
//!
//! The readers replay the tx in [`Window::mode`], the mode the store applied it in; without
//! one it is inferred from its ops (`Op::is_internal`), which misreads an internal batch of
//! client op variants (a strict trim and an insert).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::apply::ApplyMode;
use crate::model::Project;
use crate::ops::Op;
use crate::record::Link;
use crate::tx::{Change, CommittedTx, Shift, Tx};

use super::conflict::{Conflict, Conflicts, reasons};
use super::seen_entity::met;

/// The most records a window may hold: one longer is not judged, `CONFLICT {reason:
/// SEEN_TOO_OLD}` naming no record (read the branch again). It bounds the rewind's work under
/// the store's write lock (owner decision 2026-11-24, #609).
pub const SEEN_WINDOW_MAX: usize = 1024;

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
    /// Per record (`before`, then `after`), whether it is her own copy ([`own_frames`]);
    /// empty: none is.
    pub own_copies: &'a [bool],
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

/// Per record of `records` (the window, in rev order), whether it only moves the frame of
/// `author`, ours' author, and is never compared (#746, #760): a record of hers that was judged
/// (it carries `seenRev`: the store judges every write that does, and any planner that re-runs
/// or rebases a record drops it, `history::copied_intent`), or one with no compared record
/// below it in the window, which met nothing she had not seen. A copy (a merge or a
/// cherry-pick) is one only when it is her own copy (`own_copies[i]`, the store's finding: it
/// re-ran an `edit` record of hers that carries `seenRev`, `branch::seen_window`), and then
/// only by the second clause, as her undo: never by the first. Any other record of hers (an
/// undo, redo or own copy above a compared record, a copy not her own) is compared as another
/// author's would be. `own_copies` is aligned to `records`; empty: no copy is her own. The
/// store's cursor stops below the first compared record (`seenThrough`), so the content of
/// such a record is never taken as seen. A `branch` or `branchSet` record (no ops) is a frame
/// for every author.
pub fn own_frames(author: &str, records: &[&CommittedTx], own_copies: &[bool]) -> Vec<bool> {
    let mut compared = false;
    records
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let copy = matches!(
                c.link.as_deref(),
                Some(Link::Merge { .. } | Link::CherryPick { .. })
            );
            // A `branch` or `branchSet` record carries no ops: a frame for every author
            // (spec 4 §4.9.2 "Seen-rev").
            let meta = matches!(
                c.link.as_deref(),
                Some(Link::Branch { .. } | Link::BranchSet { .. })
            );
            let frame = meta
                || (c.tx.author == author
                    && if copy {
                        own_copies.get(i).copied().unwrap_or(false) && !compared
                    } else {
                        c.tx.seen_rev.is_some() || !compared
                    });
            compared |= !frame;
            frame
        })
        .collect()
}

/// The mode a tx is replayed in when the caller names none: internal when an op is.
pub(super) fn infer_mode(tx: &Tx) -> ApplyMode {
    if tx.ops.iter().any(Op::is_internal) {
        ApplyMode::Internal
    } else {
        ApplyMode::Client
    }
}

/// The best finding of each of `n` ops ([`rank`]), as conflicts.
pub(super) fn judged(
    (tx_id, author): (&str, &str),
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
        .map(|h| {
            let c = records[h.rec];
            conflict(tx_id, c, h, c.tx.author == author)
        })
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
    Some(Conflicts::one(conflict(tx_id, first, h, false)))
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

fn conflict(tx_id: &str, c: &CommittedTx, h: Hit, own: bool) -> Conflict {
    let since = Since {
        rev: c.rev,
        author: c.tx.author.clone(),
        changes: h.changes,
        shifts: h.shifts,
    };
    let mut out = Conflict::new(tx_id, h.op, h.reason, Some(c.tx.tx_id.clone()));
    if own {
        out.fix = OWN_FIX.to_string();
    }
    out.details = Some(Box::new(json!({ "since": since })));
    out
}

/// The fix of a conflict naming a record of the write's own author ([`own_frames`]): her
/// undo, redo or copy, never judged, ran over changes she had not read, or her copy re-ran a
/// change that was not her own judged edit.
const OWN_FIX: &str = "your own undo, redo or copy (details.since) ran over or brought changes \
    you had not read; read the branch again and decide";
