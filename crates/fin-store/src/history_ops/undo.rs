//! `Store::undo`, `Store::redo` and `Store::undo_stacks` (spec §4.5; plan 4B Tasks 12, 15): the
//! stacks are derived from the log for one stack on one branch (the owner's, whatever device
//! wrote, or one non-person author's: `fin_core::history::stack_key`, arch D44), the record is planned by
//! `fin_core::history` over the write's own transaction, and appended through the one write
//! path. A follower that imports an `undo` or `redo` record replays its intent like any
//! other record: nothing is re-planned there.

use fin_core::history::{
    LogView, StackKey, Stacks, derive_stacks, plan_redo, plan_undo, plan_undo_to, stack_key,
};
use fin_core::rebase::placement::Placement;
use fin_core::{CommittedTx, CoreError, Link, Tx};
use serde_json::json;

use super::{SqlLog, targets};
use crate::branch::create::{check_key, key_reused};
use crate::branch::index;
use crate::commit::{check_args_hash, same_author, same_scope};
use crate::db::{self, Counters};
use crate::write::{Draft, WriteCtx};
use crate::{HistoryResult, Store, StoreError};

/// A history operation's request (`undo`, `redo`).
///
/// - `tx_id`: the idempotency key, the record's txId (Decision 26);
/// - `author`: the record's author, and whose stacks when `stack` is `None`
///   (`stack_key(author)`: the owner's for every person author, arch D44);
/// - `stack`: the stack acted on, as `StackKey` writes it (`owner` or a reserved author); only
///   server code sets it (a rollback by a person acting on a session's stack, design point 8),
///   never a client: the chain strips it and the native boundary refuses it in a tx;
/// - `branch`: a branch reference (an id, an active name or `<name>#<id>`);
/// - `dry_run`: plan against the local database and keep nothing, on a follower too;
/// - `args_hash`: the command input's hash (`blake3:<hex>`, as for edits), stored on the
///   record's intent; a retry of the txId with another hash is `IDEM_KEY_REUSED`
///   (Decision 26);
/// - `to`: `undo --to <checkpoint>`, a checkpoint name on the branch's lineage: one undo
///   record for every unit of the author's made after it (Task 15). `None` for a plain undo;
///   a redo takes none (`INVALID_OP`).
/// - `after_seq`: as `to`, every unit of the author's made after that seq of the branch's
///   lineage, in one record (plan 7B Task 8: a session's rollback, one record per branch);
///   not with `to`, and a redo takes none (`INVALID_OP`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryReq {
    pub tx_id: String,
    pub author: String,
    #[serde(default)]
    pub stack: Option<String>,
    pub branch: String,
    #[serde(default)]
    pub dry_run: bool,
    pub args_hash: Option<String>,
    pub to: Option<String>,
    #[serde(default)]
    pub after_seq: Option<u64>,
}

impl HistoryReq {
    /// The stack acted on: `stack`, else `stack_key(author)`. `INVALID_OP` (`details.field`
    /// `stack`) for a `stack` that is neither `owner` nor a reserved author.
    pub fn key(&self) -> Result<StackKey, StoreError> {
        match &self.stack {
            None => Ok(stack_key(&self.author)),
            Some(s) => StackKey::parse(s).ok_or_else(|| {
                CoreError::new(
                    "INVALID_OP",
                    format!("stack {s:?} is neither the owner's nor a non-person author's"),
                )
                .with_details(json!({ "txId": self.tx_id, "field": "stack", "stack": s }))
                .with_fix(
                    "name the stack as owner or as an agent, mcp, plugin, policy or system author",
                )
                .into()
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Undo,
    Redo,
}

impl Store {
    /// Undoes the top unit of the request's stack ([`HistoryReq::key`]) on `branch`: one `undo` record whose ops are the unit's
    /// stored inverses (or, for a unit a redo made, the redo record's), rebased over the
    /// branch's records since with full policy (spec §4.5, Decision 23). Returns the record
    /// and the unit id it undoes.
    ///
    /// Errors, in order: `INVALID_OP` (empty txId); a retried txId answers with its record
    /// (`IDEM_KEY_REUSED` when it holds another kind); `PROJECT_READ_ONLY`;
    /// `BRANCH_NOT_FOUND`, `BRANCH_ARCHIVED`; `NOTHING_TO_UNDO` (`details {branch, author,
    /// stack}`: only the stack's own records since the branch's fork count, Decision 22); `CONFLICT`
    /// (`details.conflicts`) when an op cannot be carried to the head. A dry run plans it
    /// against the local database and keeps nothing, on a follower too (Decision 26).
    ///
    /// With `to`, every unit of the author's made after that checkpoint, newest first, in one
    /// record (`fin_core::history::plan_undo_to`), all or nothing: `NOT_FOUND`
    /// (`details.kind` `checkpoint`) before `NOTHING_TO_UNDO`, and a `CONFLICT` lists every
    /// unit that cannot be carried to the head. `undone` names the units.
    pub fn undo(&mut self, r: HistoryReq) -> Result<HistoryResult, StoreError> {
        self.history(&r, Which::Undo)
    }

    /// Redoes the top undo of the request's stack on `branch`: one `redo` record whose ops are that undo
    /// record's stored inverse, rebased like an undo. `NOTHING_TO_REDO` when there is none
    /// (the author's newer edit clears them); otherwise as [`Store::undo`]. `undone` names
    /// the undo it reverses.
    pub fn redo(&mut self, r: HistoryReq) -> Result<HistoryResult, StoreError> {
        self.history(&r, Which::Redo)
    }

    /// Stack `key`'s undo and redo stacks on `branch` (a reference), as `undo` and `redo` see
    /// them now.
    pub fn undo_stacks(&self, branch: &str, key: &StackKey) -> Result<Stacks, StoreError> {
        let id = index::resolve(&self.conn, branch)?.id;
        let log = SqlLog::new(&self.conn);
        let fork = log.lineage(&id)?.fork_seq();
        let head = db::latest_rev(&self.conn, &id)?.unwrap_or(fork);
        let own = log.stack_records(&id, fork, head)?;
        Ok(derive_stacks(&own, key, &log.merged_away(&id)?))
    }

    /// An undo's `origins` (7A Decision 27): its units' records (a merge group's copies) with
    /// their origin chains (a copy leads to what it copied). A redo names none.
    fn undo_origins(
        &self,
        which: Which,
        mut out: HistoryResult,
    ) -> Result<HistoryResult, StoreError> {
        if which == Which::Undo {
            let units = super::origins::units(&self.conn, &out.undone)?;
            out.origins = super::origins::chains(&self.conn, units)?;
        }
        Ok(out)
    }

    fn history(&mut self, r: &HistoryReq, which: Which) -> Result<HistoryResult, StoreError> {
        check_key(&r.tx_id)?;
        check_args_hash(r.args_hash.as_deref(), &r.tx_id)?;
        r.key()?;
        if which == Which::Redo && (r.to.is_some() || r.after_seq.is_some()) {
            return Err(
                CoreError::new("INVALID_OP", "redo takes no checkpoint (--to)")
                    .with_details(json!({ "txId": r.tx_id, "to": r.to, "afterSeq": r.after_seq }))
                    .with_fix("one redo reverses one undo record, an undo --to included: fin redo")
                    .into(),
            );
        }
        if r.to.is_some() && r.after_seq.is_some() {
            return Err(CoreError::new(
                "INVALID_OP",
                "an undo goes back to a checkpoint or after a seq, not both",
            )
            .with_details(json!({ "txId": r.tx_id, "to": r.to, "afterSeq": r.after_seq }))
            .with_fix("give one of to and afterSeq")
            .into());
        }
        loop {
            if let Some(c) =
                self.write(&r.tx_id, r.dry_run, &[&r.branch], |ctx| plan(ctx, r, which))?
            {
                return self.undo_origins(which, result(c, r.dry_run));
            }
            // Deduped; gone again (an import rewound it since): the operation runs again.
            if let Some(existing) = db::find_tx(&self.conn, &r.tx_id)? {
                // The author first (D3, #305): another principal's record is never described further.
                let existing = same_author(&r.author, existing)?;
                let out = match (which, existing.link.as_deref()) {
                    (Which::Undo, Some(Link::Undo { .. }))
                    | (Which::Redo, Some(Link::Redo { .. })) => result(
                        (
                            {
                                let bound = existing.tx.branch.clone();
                                let args = r.args_hash.as_deref();
                                let existing = same_stack(r, existing)?;
                                same_scope(
                                    &self.conn, &r.author, args, &r.branch, &bound, existing,
                                )?
                            },
                            db::placements_of(&self.conn, &r.tx_id)?,
                        ),
                        false,
                    ),
                    _ => return Err(key_reused(&existing)),
                };
                return self.undo_origins(which, out);
            }
        }
    }
}

/// `existing`, unless its record acts on another stack than `r` names (#309): a retry on the
/// author's own stack of a key a rollback wrote on a session's is another command
/// (`IDEM_KEY_REUSED`, `details {txId, rev, stack, requestedStack}`).
fn same_stack(r: &HistoryReq, existing: CommittedTx) -> Result<CommittedTx, StoreError> {
    let requested = r.key()?;
    if existing.tx.stack == requested.written_for(&r.author) {
        return Ok(existing);
    }
    // An undo or redo record (the only kinds asked here): `StackKey::of_record`.
    let theirs = existing
        .tx
        .stack
        .as_deref()
        .and_then(StackKey::parse)
        .unwrap_or_else(|| stack_key(&existing.tx.author));
    Err(CoreError::new(
        "IDEM_KEY_REUSED",
        format!(
            "txId {} already committed on the stack {theirs} at rev {}",
            existing.tx.tx_id, existing.rev
        ),
    )
    .with_details(json!({
        "txId": existing.tx.tx_id,
        "rev": existing.rev,
        "stack": theirs.to_string(),
        "requestedStack": requested.to_string(),
    }))
    .with_fix("use a new idempotency key (txId): this one acted on another stack")
    .into())
}

/// The answer: the record and where its items went back (a retry: as the record stored them).
fn result((c, placements): (CommittedTx, Vec<Placement>), dry_run: bool) -> HistoryResult {
    HistoryResult {
        undone: targets(c.link.as_deref()),
        committed: vec![c],
        dry_run,
        no_op: None,
        origins: Vec::new(),
        placements,
    }
}

fn plan(
    ctx: &mut WriteCtx<'_>,
    r: &HistoryReq,
    which: Which,
) -> Result<(CommittedTx, Vec<Placement>), StoreError> {
    let txn = ctx.txn;
    super::merge_id_taken(txn, &r.tx_id)?;
    let branch = ctx.target(&r.branch)?.id;
    let mut ids = Counters::load(txn)?;
    let measurer = ctx.measurer.clone();
    let when_lost = ctx.when_lost;
    let head = ctx.head(&branch)?;
    let log = SqlLog::with_head(txn, &branch, head.rev, &head.project)
        .measuring(measurer.as_deref())
        .losing(when_lost);
    let key = r.key()?;
    let (key, author) = (&key, r.author.as_str());
    let planned = match (which, &r.to, r.after_seq) {
        (Which::Undo, Some(name), _) => {
            let (_, seq) = super::checkpoint::find(txn, &branch, name)?;
            plan_undo_to(&log, &branch, key, author, seq, &r.tx_id, &mut ids)
        }
        (Which::Undo, None, Some(seq)) => {
            plan_undo_to(&log, &branch, key, author, seq, &r.tx_id, &mut ids)
        }
        (Which::Undo, None, None) => plan_undo(&log, &branch, key, author, &r.tx_id, &mut ids),
        (Which::Redo, _, _) => plan_redo(&log, &branch, key, author, &r.tx_id, &mut ids),
    }?;
    ids.save(txn)?;
    let placements = planned.placements;
    ctx.append_placed(
        Draft {
            branch,
            link: planned.link,
            intent: Tx {
                args_hash: r.args_hash.clone(),
                ..planned.intent
            },
            inverse: planned.applied.inverse,
            bindings: planned.applied.bindings,
            diff: planned.applied.diff,
            project: planned.applied.project,
        },
        placements.clone(),
    )
    .map(|c| (c, placements))
}
