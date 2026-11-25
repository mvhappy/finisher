//! Undo and redo derived from the log (spec §4.5, arch §6.4; plan 4B Decisions 2, 22–25).
//!
//! **Stacks** ([`derive_stacks`]) are never stored. For one stack ([`StackKey`]: the owner's,
//! every person author's, or one agent's, arch D44) on one branch they come from the branch's
//! own records (seq above its fork) on that stack ([`StackKey::of_record`]), oldest first:
//! - an `edit`, `cherryPick` or `revert` record, or the first record of a `merge` group,
//!   pushes a unit on the undo stack (a whole merge group is one unit, its id the `mergeId`)
//!   and clears the redo stack;
//! - an `undo` pops the units it `undoes` and pushes the undo record on the redo stack;
//! - a `redo` pops its undo from the redo stack and pushes **the redo record** as a unit of
//!   its own, `source = Redo` (Decision 23);
//! - everything else (other stacks, `checkpoint`, `branch`, `branchSet`) is skipped;
//! - last, a unit with a record that was merged away ([`LogView::merged_away`]) drops the undo
//!   stack from that unit down, and an undo record merged away drops the redo stack from it
//!   down (Decision 22; arch §6.4 drops both stacks when the branch is merged).
//!
//! The stacks need only each record's kind, author and links ([`StackRec`]), which a store
//! reads without parsing records ([`LogView::stack_records`]); a plan then reads the unit's
//! records and the records since (plan 4B Task 20).
//!
//! **Planning** an undo takes the top unit's stored inverses (its records newest first, or the
//! redo record's), in the frame right after the unit (the state at its last seq), and rebases
//! them over the branch's records since, mirrors included (an undo inside the interval
//! mirrors its unit, a redo its undo: [`steps_from`]), re-running each op at the head with full
//! policy ([`rebase_apply`], `Internal`: inverses may remove and restore). A redo does the same
//! with the top undo record's inverse. One op per op, in order, so an undo's ops stay its
//! units' inverses, newest unit first, and a later stale rebase can pair them again.

use std::collections::{BTreeSet, HashSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::stack_key::{StackKey, stack_key};
use super::{LogRec, LogView, Planned};
use crate::apply::{ApplyMode, apply_tx_mode};
use crate::error::CoreError;
use crate::ids::{IdAlloc, MemIds};
use crate::model::SCHEMA_VERSION;
use crate::ops::Op;
use crate::rebase::{Conflict, Conflicts, Rebase, rebase_apply, steps_from};
use crate::record::{Link, RecordKind};
use crate::tx::{CommittedTx, Tx};

/// One entry of an undo or redo stack.
///
/// - `id`: what an `undo` names in `undoes` (a record's txId, a merge group's `mergeId`, the
///   redo record's txId for a redo unit), or, on the redo stack, the undo record's txId;
/// - `records`: the txIds of its records, oldest first: whose stored `inverse` an undo (or,
///   for an undo record, a redo) takes;
/// - `last_seq`: the seq of its last record, the frame its inverses apply in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnitEntry {
    pub id: String,
    pub records: Vec<String>,
    pub last_seq: u64,
    /// The record whose stored `inverse` an undo uses: the unit's records, or the redo
    /// record that recreated it (Decision 23).
    pub source: UnitSource,
}

/// Where an undo takes a unit's inverse from ([`UnitEntry::source`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UnitSource {
    /// The unit's own records.
    Records,
    /// The redo record `tx_id`, which recreated an undone unit.
    Redo { tx_id: String },
}

/// A stack's undo and redo stacks on a branch, bottom first (the top is the last entry).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Stacks {
    pub undo: Vec<UnitEntry>,
    pub redo: Vec<UnitEntry>,
}

/// A record as the stacks read it: no intent ops, inverses or diff ([`derive_stacks`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackRec {
    pub seq: u64,
    pub tx_id: String,
    pub kind: RecordKind,
    /// The intent's author (Decision 25), for messages.
    pub author: String,
    /// The stack the record is on ([`StackKey::of_record`]).
    pub key: StackKey,
    pub merge_id: Option<String>,
    /// The units an `undo` names (`undoes`), newest first.
    pub undoes: Vec<String>,
    /// The undo a `redo` reverses.
    pub redoes: Option<String>,
}

impl StackRec {
    pub fn of(rec: &LogRec) -> StackRec {
        let r = &rec.record;
        StackRec {
            seq: rec.seq,
            tx_id: r.tx_id.clone(),
            kind: r.kind,
            author: r.intent.author.clone(),
            key: StackKey::of_record(r.kind, &r.intent.author, r.intent.stack.as_deref()),
            merge_id: r.merge_id.clone(),
            undoes: r.undoes.clone().unwrap_or_default(),
            redoes: r.redoes.clone(),
        }
    }
}

/// The stacks `key` from a branch's own records `own` (oldest first), dropping from the
/// top-most unit with a record in `merged_away` down (module docs).
pub fn derive_stacks(own: &[StackRec], key: &StackKey, merged_away: &HashSet<String>) -> Stacks {
    let mut s = Stacks::default();
    // The merge group the top unit is, while its records follow one another.
    let mut group: Option<&str> = None;
    for r in own {
        if r.kind == RecordKind::Merge
            && let (Some(g), Some(m), Some(top)) = (group, r.merge_id.as_deref(), s.undo.last_mut())
            && g == m
        {
            top.records.push(r.tx_id.clone());
            top.last_seq = r.seq;
            continue;
        }
        group = None;
        if r.key != *key {
            continue;
        }
        let unit = |id: &str, source: UnitSource| UnitEntry {
            id: id.to_string(),
            records: vec![r.tx_id.clone()],
            last_seq: r.seq,
            source,
        };
        match r.kind {
            RecordKind::Edit | RecordKind::CherryPick | RecordKind::Revert => {
                s.undo.push(unit(&r.tx_id, UnitSource::Records));
                s.redo.clear();
            }
            RecordKind::Merge => {
                let id = r.merge_id.as_deref().unwrap_or(&r.tx_id);
                s.undo.push(unit(id, UnitSource::Records));
                s.redo.clear();
                group = r.merge_id.as_deref();
            }
            RecordKind::Undo => {
                for u in &r.undoes {
                    if let Some(i) = s.undo.iter().rposition(|e| e.id == *u) {
                        s.undo.remove(i);
                    }
                }
                s.redo.push(unit(&r.tx_id, UnitSource::Records));
            }
            RecordKind::Redo => {
                if let Some(i) = r
                    .redoes
                    .as_deref()
                    .and_then(|u| s.redo.iter().rposition(|e| e.id == u))
                {
                    s.redo.remove(i);
                }
                let source = UnitSource::Redo {
                    tx_id: r.tx_id.clone(),
                };
                s.undo.push(unit(&r.tx_id, source));
            }
            _ => {}
        }
    }
    // Merged away: each stack drops from its top-most entry with such a record down (an
    // entry on the redo stack is an undo record, merged with the rest).
    for stack in [&mut s.undo, &mut s.redo] {
        if let Some(i) = stack
            .iter()
            .rposition(|u| u.records.iter().any(|t| merged_away.contains(t)))
        {
            stack.drain(..=i);
        }
    }
    s
}

/// What a planner reads first: the branch's fork and head, and the stacks of one key.
pub(super) struct Read {
    pub(super) fork: u64,
    pub(super) head_seq: u64,
    pub(super) head: crate::model::Project,
    pub(super) stacks: Stacks,
}

pub(super) fn read(log: &dyn LogView, branch: &str, key: &StackKey) -> Result<Read, CoreError> {
    let fork = log.lineage(branch)?.fork_seq();
    let (head_seq, head) = log.head(branch)?;
    let own = log.stack_records(branch, fork, head_seq)?;
    let stacks = derive_stacks(&own, key, &log.merged_away(branch)?);
    Ok(Read {
        fork,
        head_seq,
        head,
        stacks,
    })
}

/// The `undo` record, written by `author`, of the top unit of stack `key` on `branch` (module
/// docs): `Undo { undoes: [id] }` with the unit's inverses rebased to the head, and `stack`
/// when `key` is not the author's own ([`StackKey::written_for`]). `NOTHING_TO_UNDO` when the
/// undo stack is empty; `CONFLICT` (`details.conflicts`) when an op cannot be carried to the
/// head.
pub fn plan_undo(
    log: &dyn LogView,
    branch: &str,
    key: &StackKey,
    author: &str,
    tx_id: &str,
    ids: &mut dyn IdAlloc,
) -> Result<Planned, CoreError> {
    let r = read(log, branch, key)?;
    let Some(unit) = r.stacks.undo.last() else {
        return Err(nothing("NOTHING_TO_UNDO", "undo", branch, key, author));
    };
    let sources = match &unit.source {
        UnitSource::Records => unit.records.clone(),
        UnitSource::Redo { tx_id } => vec![tx_id.clone()],
    };
    // The unit's records end at its last seq, one after another (a merge group's included),
    // and the records since follow them.
    let first = unit.last_seq.saturating_sub(sources.len() as u64);
    let read = log.records(branch, first.max(r.fork), r.head_seq)?;
    let mut ops = Vec::new();
    let mut recs = Vec::new();
    for id in sources.iter().rev() {
        let rec = own_record(&read, id)?;
        ops.extend(rec.record.inverse.iter().cloned());
        recs.push(rec);
    }
    let absorbs = super::absorbs::of_inverses(log, &recs)?;
    let link = Link::Undo {
        undoes: vec![unit.id.clone()],
    };
    let tx = Tx {
        stack: key.written_for(author),
        ..intent(tx_id, author, branch, unit.last_seq, ops)
    };
    rebase_inverse(log, &r, &read, unit.last_seq, (tx, &absorbs), link, ids)
}

/// The `redo` record, written by `author`, of the top undo of stack `key` on `branch`:
/// `Redo { redoes: <undo txId> }` with that undo record's inverse rebased to the head, and
/// `stack` as for [`plan_undo`]. `NOTHING_TO_REDO` when the redo stack is empty (a new edit
/// on the stack clears it), or `{reason: foreignUndo}` when its top undo is not `author`'s to
/// redo ([`refuse_foreign`]); `CONFLICT` as for [`plan_undo`].
pub fn plan_redo(
    log: &dyn LogView,
    branch: &str,
    key: &StackKey,
    author: &str,
    tx_id: &str,
    ids: &mut dyn IdAlloc,
) -> Result<Planned, CoreError> {
    let r = read(log, branch, key)?;
    let Some(undo) = r.stacks.redo.last() else {
        return Err(nothing("NOTHING_TO_REDO", "redo", branch, key, author));
    };
    let read = log.records(branch, undo.last_seq.saturating_sub(1), r.head_seq)?;
    let rec = own_record(&read, &undo.id)?;
    refuse_foreign(&rec.record.intent.author, &undo.id, branch, key, author)?;
    let ops = rec.record.inverse.clone();
    let absorbs = super::absorbs::of_inverses(log, &[rec])?;
    let link = Link::Redo {
        redoes: undo.id.clone(),
    };
    let tx = Tx {
        stack: key.written_for(author),
        ..intent(tx_id, author, branch, undo.last_seq, ops)
    };
    rebase_inverse(log, &r, &read, undo.last_seq, (tx, &absorbs), link, ids)
}

/// A redo of an undo another author wrote is refused (#659, owner 2026-11-25; agent spec §5.3).
/// Writers are compared by [`stack_key`]: every person is the owner (arch D44), so one device
/// redoes another's undo; an agent is itself. The top undo of stack `key`, by `undo_author`, is
/// `author`'s to redo when they are one writer, or when it is the stack's own and `author` acts
/// on the stack from outside it (a rollback redoing the session's undo, agent spec §5.3). So a
/// person's or a parent's rollback undo is redone by its writer only: never by the session's
/// own `fin redo`, nor by another rollback's writer. `NOTHING_TO_REDO` with `reason:
/// foreignUndo`, `undo` and `undoAuthor` otherwise.
fn refuse_foreign(
    undo_author: &str,
    undo: &str,
    branch: &str,
    key: &StackKey,
    author: &str,
) -> Result<(), CoreError> {
    let (writer, redoer) = (stack_key(undo_author), stack_key(author));
    if writer == redoer || (writer == *key && redoer != *key) {
        return Ok(());
    }
    Err(CoreError::new(
        "NOTHING_TO_REDO",
        format!(
            "{author} cannot redo on branch {branch}: the top undo {undo} on stack {key} was \
             written by {undo_author}, and only they redo it"
        ),
    )
    .with_details(json!({
        "branch": branch, "author": author, "stack": key.to_string(),
        "reason": "foreignUndo", "undo": undo, "undoAuthor": undo_author,
    }))
    .with_fix(
        "an undo written onto a stack from outside it (a person's or a parent session's \
         rollback) is redone only by whoever wrote it",
    ))
}

pub(super) fn intent(tx_id: &str, author: &str, branch: &str, at: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: tx_id.to_string(),
        author: author.to_string(),
        branch: branch.to_string(),
        base_rev: at,
        schema_version: SCHEMA_VERSION,
        ops,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
    }
}

/// `tx` (inverses written for the state after seq `at`, with its split-undo removals: see
/// `Rebase::absorbs`) rebased over the branch's own records after `at` (`read` holds them,
/// oldest first) and applied at the head.
fn rebase_inverse(
    log: &dyn LogView,
    r: &Read,
    read: &[LogRec],
    at: u64,
    tx: (Tx, &BTreeSet<usize>),
    link: Link,
    ids: &mut dyn IdAlloc,
) -> Result<Planned, CoreError> {
    let k = read.partition_point(|c| c.seq <= at);
    rebase_over(log, (r.head_seq, &r.head), &read[k..], tx, link, ids)
}

/// `tx` (inverses written for the state after `tx.base_rev` on `tx.branch`) rebased over
/// `since` (the branch's records after that seq, oldest first, with their mirrors) and applied
/// at `head`, in `Internal` mode. `CONFLICT` with the one conflict when an op cannot be
/// carried there.
pub(super) fn rebase_over(
    log: &dyn LogView,
    head: (u64, &crate::model::Project),
    since: &[LogRec],
    tx: (Tx, &BTreeSet<usize>),
    link: Link,
    ids: &mut dyn IdAlloc,
) -> Result<Planned, CoreError> {
    try_rebase_over(log, head, since, tx, link, ids)?
        .map_err(|c| CoreError::from(Conflicts::one(c)))
}

/// [`rebase_over`], with the conflict as a value (`Ok(Err(c))`); `Err` when the log's reads
/// fail or `tx` does not apply in its own frame.
pub(super) fn try_rebase_over(
    log: &dyn LogView,
    (head_seq, head): (u64, &crate::model::Project),
    since: &[LogRec],
    (tx, absorbs): (Tx, &BTreeSet<usize>),
    link: Link,
    ids: &mut dyn IdAlloc,
) -> Result<Result<Planned, Conflict>, CoreError> {
    let frame = log.state_at(&tx.branch, tx.base_rev)?;
    // The inverses' own maps, in their frame (they name literal ids: nothing is allocated).
    let own = apply_tx_mode(&frame, &tx, &mut MemIds::after(&frame), ApplyMode::Internal)?;
    let since: Vec<CommittedTx> = since
        .iter()
        .map(LogRec::committed)
        .collect::<Result<_, _>>()?;
    let steps = steps_from(&since.iter().collect::<Vec<_>>())?;
    let reads = super::FrameReads::read(&frame, &tx, ApplyMode::Internal)?;
    let authors = super::Authors {
        log,
        recs: since.iter().map(|c| &c.tx),
        own: (&tx.tx_id, &tx.author),
    };
    Ok(rebase_apply(
        head,
        &Rebase::new(&tx, &own.diff, &steps)
            .with_env(super::env_of(log))
            .with_absorbs(absorbs)
            .with_places(&reads.places)
            .with_anchors(&reads.anchors)
            .with_history(log.when_lost()),
        ids,
        ApplyMode::Internal,
    )
    .map(|rebased| Planned {
        link,
        intent: Tx {
            base_rev: head_seq,
            ..rebased.tx
        },
        applied: rebased.applied,
        placements: authors.fill(rebased.placements),
    })
    .map_err(|c| authors.fill_conflict(c)))
}

/// The own record `tx_id` (a unit's record): one the stacks were derived from.
pub(super) fn own_record<'a>(own: &'a [LogRec], tx_id: &str) -> Result<&'a LogRec, CoreError> {
    own.iter().find(|c| c.record.tx_id == tx_id).ok_or_else(|| {
        CoreError::new(
            "DB_ERROR",
            format!("the undo stacks name record {tx_id}, which the branch does not hold"),
        )
        .with_details(json!({ "txId": tx_id }))
    })
}

/// `NOTHING_TO_UNDO` / `NOTHING_TO_REDO` on stack `key`: `details` name the branch, the
/// author asking and the stack (`owner` or the agent's author).
pub(super) fn nothing(
    code: &'static str,
    what: &str,
    branch: &str,
    key: &StackKey,
    author: &str,
) -> CoreError {
    CoreError::new(
        code,
        format!("{} on branch {branch}", nothing_msg(what, key)),
    )
    .with_details(json!({ "branch": branch, "author": author, "stack": key.to_string() }))
    .with_fix(match what {
        "undo" => {
            "undo takes the edits on this stack made on this branch since its fork, newest \
                 first (a person's from every device, an agent session's its own); check the \
                 branch (--branch)"
        }
        _ => "redo follows an undo on the same stack; a new edit on that stack clears it",
    })
}

/// `<who> has nothing to <what>`, without the branch.
pub(super) fn nothing_msg(what: &str, key: &StackKey) -> String {
    match key {
        StackKey::Owner => format!("the owner has nothing to {what}"),
        StackKey::Own(a) => format!("{a} has nothing to {what}"),
    }
}
