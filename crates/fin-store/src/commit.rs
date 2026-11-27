//! `Store::commit`: dedupe by `txId`, rebase a stale tx over what was committed since its base,
//! apply it, and append it in one SQLite transaction together with the id counters it used,
//! through the shared write path ([`Store::write`]).

use std::time::{SystemTime, UNIX_EPOCH};

use fin_core::{
    ApplyEnv, ApplyMode, CommittedTx, CoreError, Link, Tx, apply_tx_env, rebase_tx_env,
};
use serde_json::{Value, json};

use crate::branch::lineage;
use crate::branch::seen_window::{self, SeenRead};
use crate::db::{self, Counters};
use crate::write::{Draft, WriteCtx};
use crate::{Generation, Store, StoreError};

impl Store {
    /// Commits `tx` to its branch and returns it as committed.
    ///
    /// - An empty `txId` or empty `ops` is `INVALID_OP`, checked before anything else.
    /// - The tx is normalised first ([`fin_core::normalize`]): `clip.*` aliases become their
    ///   `item.*` ops, a schema-1 client tx is upgraded (or refused `SCHEMA_VERSION`), and
    ///   op values are made canonical. The stored intent is the normalised tx. A tx that
    ///   normalising refuses is still answered from the log when its `txId` is committed.
    /// - `tx.branch` is a branch reference (an id, an active name or `<name>#<id>`); the
    ///   stored intent holds the id. An unknown one is `BRANCH_NOT_FOUND`, an archived one
    ///   `BRANCH_ARCHIVED` (both checked after the dedupe, the read-only state and the fence).
    /// - A `txId` that is already committed returns that `CommittedTx` unchanged (idempotent
    ///   retries); the head does not move. Another author's key (both authors non-empty) is
    ///   `IDEM_KEY_REUSED` first (`details {txId, rev, author, requestedAuthor}`, D3, #305), then
    ///   a key a record of another kind holds (a checkpoint, an undo, …: `details {txId, rev,
    ///   branch, kind}`, #340). When both carry an `argsHash` and they differ, the
    ///   key was reused for another command: `IDEM_KEY_REUSED` (`details {txId, rev,
    ///   committedOps}`). The same txId sent to another branch (a reference that resolves to
    ///   another branch id) is `IDEM_KEY_REUSED` too, hash or not (`details {txId, rev,
    ///   branch, requestedBranch}`, D3). A malformed `argsHash` (not `blake3:<64 hex>`) is
    ///   `INVALID_OP`.
    ///   A new txId that is the id of a merge group is `IDEM_KEY_REUSED` too.
    /// - `baseRev` behind the head: the tx is rebased over the txs committed since, in the
    ///   frame of the state at `baseRev` (`fin_core::rebase_tx`); a conflict is `CONFLICT` with
    ///   `details.txId` (incoming), `details.againstTx` (the committed tx to blame, or null when
    ///   the re-run at the head failed) and `details.conflicts`. A tx that does not apply at
    ///   its own base fails with that error, unless the op that failed there (or one before
    ///   it) conflicts with what was committed since.
    ///   Each conflict naming a record carries `details.since {rev, author}` (arch D41).
    /// - `baseRev` ahead of the head is `BASE_REV_AHEAD`.
    /// - `seenRev` (arch D41, #303; `branch::seen_window`): the rev the author last read. It
    ///   needs [`CommitOpts::seen_generation`] (else `INVALID_OP {field: seenGeneration}`),
    ///   checked under the lock after the base's generation: a cursor from a rewound line is
    ///   `HISTORY_REWOUND` with `details.seenRev`, even when its rev exists again. Above the head
    ///   it is `BASE_REV_AHEAD {field: "seenRev"}`. After `expectRev` and those checks, the
    ///   write is judged over `(min(seenRev, baseRev), head]` against other authors' records
    ///   (`fin_core::rebase::judge_rewinding`, on the apply's own diff at the base); a stale one
    ///   must then rebase to the ops sent, canonical at the base, else `CONFLICT {reason:
    ///   MOVED_SINCE_SEEN}` naming the first record after its base, whoever wrote it. A window
    ///   over `SEEN_WINDOW_MAX` revs is `CONFLICT {reason: SEEN_TOO_OLD}`, before any record is
    ///   read. A write that does not apply is the `CONFLICT` of the record that removed or
    ///   changed what the failed op names, when another author's did, else its own error. Every
    ///   such `CONFLICT` carries `details.seen {seenRev, baseRev, head, branch}`; the stored
    ///   `seenRev` is the one sent. A dry run judges too; a committed txId's retry is answered
    ///   from the log whatever its `seenRev`.
    /// - While the project is read-only ([`Store::read_only`]: a fork, a conflict copy, a
    ///   newer format, an import error, the lease held elsewhere or lost, or not yet caught up
    ///   after acquiring it): `PROJECT_READ_ONLY` with `details.reason` and `fix`.
    /// - Without a held lease: `PROJECT_READ_ONLY` with `details.reason` `LEASE_LOST`. The full
    ///   fence (`lease.check()`, folder I/O) runs before the database lock is taken; under the
    ///   lock, right before the SQLite commit, only the in-memory part
    ///   (`lease.quick_check()`). The row records the epoch the fence returned (`txs.epoch`).
    ///
    /// The stored tx is the rebased one (`baseRev` = the head it was applied to), with the diff,
    /// inverse and bindings of that same apply. Ids are allocated from the `ids` table inside the
    /// same SQLite transaction as the `txs` insert, so a failed commit consumes none.
    pub fn commit(&mut self, tx: Tx) -> Result<CommittedTx, StoreError> {
        self.commit_at_generation(tx, None)
    }

    /// [`Store::commit`], for a caller that read the branch at `generation`
    /// ([`Store::generation_token`], [`Store::ops_since_at`]). A generation of another
    /// database (this one was rebuilt since) is refused with `HISTORY_REWOUND`
    /// (`details.reason` `REBUILT`, `rev` 0) whatever its base. When an import has rewound the branch
    /// since then from a rev at or below `baseRev` (the caller built the tx on records that
    /// are gone), the commit is refused with `HISTORY_REWOUND` (`details {branch, rev,
    /// generation, expected, baseRev}`) instead of being rebased onto other history; a
    /// `baseRev` before every such rewind rebases as usual. `None` skips the check. Checked
    /// after the dedupe, the read-only state and the fence, under the database lock.
    ///
    /// A superseded tx is in quarantine, not in `txs`, so its `txId` is not deduped: a retry
    /// of it whose `baseRev` is below the fork (or one sent without a generation) is committed
    /// again, rebased on top of the winning line. Callers that must not re-apply an edit the
    /// project lost pass the generation, or ask [`Store::tx_status`] first.
    pub fn commit_at_generation(
        &mut self,
        tx: Tx,
        generation: Option<&Generation>,
    ) -> Result<CommittedTx, StoreError> {
        self.commit_expecting(tx, generation, &CommitOpts::default())
    }

    /// [`Store::commit_at_generation`] with [`CommitOpts`]: with `expect_rev`, a branch head
    /// other than that rev refuses the commit with `CONFLICT {reason: headMoved, expected,
    /// head, txId, branch}` instead of rebasing it (plan 7G Decision 6). Checked under the
    /// database lock after the dedupe (a retry of a txId that committed answers that commit,
    /// whatever the head is now), the read-only state, the fence and the generation.
    pub fn commit_expecting(
        &mut self,
        tx: Tx,
        generation: Option<&Generation>,
        opts: &CommitOpts,
    ) -> Result<CommittedTx, StoreError> {
        self.commit_with(tx, generation, opts, false)
    }

    /// The plan of [`Store::commit_at_generation`] (`tx.commit {dryRun: true}`, spec 4 §4.9.7
    /// question 10): the `CommittedTx` the commit would make, under the namespace the device's
    /// claim would take, against the local database and rolled back. Nothing is kept, claimed
    /// or cached, and the read-only, lease and fence checks are skipped (a follower plans too).
    /// A txId already committed answers that commit.
    pub fn plan_commit_at_generation(
        &mut self,
        tx: Tx,
        generation: Option<&Generation>,
    ) -> Result<CommittedTx, StoreError> {
        self.plan_commit_expecting(tx, generation, &CommitOpts::default())
    }

    /// [`Store::plan_commit_at_generation`] with [`CommitOpts`]: a dry run of
    /// [`Store::commit_expecting`], so with `expect_rev` another head is refused as the commit
    /// would be (`CONFLICT {reason: headMoved}`).
    pub fn plan_commit_expecting(
        &mut self,
        tx: Tx,
        generation: Option<&Generation>,
        opts: &CommitOpts,
    ) -> Result<CommittedTx, StoreError> {
        self.commit_with(tx, generation, opts, true)
    }

    /// [`Store::commit_at_generation`], or with `dry_run` its plan: the commit as it would be
    /// made, against the local database, rolled back, with no read-only or lease check (so on
    /// a follower too; Decision 26).
    #[cfg(test)]
    pub(crate) fn commit_in(
        &mut self,
        tx: Tx,
        generation: Option<&Generation>,
        dry_run: bool,
    ) -> Result<CommittedTx, StoreError> {
        self.commit_with(tx, generation, &CommitOpts::default(), dry_run)
    }

    fn commit_with(
        &mut self,
        tx: Tx,
        generation: Option<&Generation>,
        opts: &CommitOpts,
        dry_run: bool,
    ) -> Result<CommittedTx, StoreError> {
        // Every answer starts with none (#634): a refusal of its shape, and a retry answered
        // before any write.
        self.seen_through = None;
        check_shape(&tx)?;
        // The stored intent never holds a `clip.*` alias, nor a schema-1 shape (plan 4C
        // Decision 6).
        let tx = match fin_core::normalize(tx.clone()) {
            Ok(normal) => normal,
            // A retry of a committed txId is answered from the log whatever shape it is sent
            // in (a schema-1 retry of a schema-2 command included): the dedupe comes first.
            Err(e) => match db::find_tx(&self.conn, &tx.tx_id)? {
                Some(existing) => {
                    self.write_outcome = Some(crate::WriteOutcome::Deduped);
                    return same_args(&self.conn, &tx, existing);
                }
                None => return Err(e.into()),
            },
        };
        // Everything in `plan` runs under the write lock, against the head as stored: another
        // `Store` on this database may have committed since our cache was filled.
        loop {
            if let Some(c) = self.write(&tx.tx_id, dry_run, &[&tx.branch], |ctx| {
                plan(ctx, &tx, generation, opts)
            })? {
                return Ok(c);
            }
            // Deduped: answer with the committed tx. Gone again (rewound by an import between
            // the two reads): it is not committed any more, so the commit runs again.
            if let Some(existing) = db::find_tx(&self.conn, &tx.tx_id)? {
                return same_args(&self.conn, &tx, existing);
            }
        }
    }
}

/// The commit of `tx` inside a write: the head, the generation and base checks, the rebase of
/// a stale tx (or the apply of a fresh one), the ids it used, and the record.
fn plan(
    ctx: &mut WriteCtx<'_>,
    tx: &Tx,
    generation: Option<&Generation>,
    opts: &CommitOpts,
) -> Result<CommittedTx, StoreError> {
    let txn = ctx.txn;
    #[cfg(any(test, feature = "test-hooks"))]
    probe::mark(0);
    // A txId that names a merge group would make the group's undo unit ambiguous.
    crate::history_ops::merge_id_taken(txn, &tx.tx_id)?;
    // The branch by id (the stored intent holds it); an archived or guarded one takes no
    // commits.
    let tx = &Tx {
        branch: ctx.target(&tx.branch)?.id,
        ..tx.clone()
    };
    // One head for the whole plan (`txn` is a copy of the reference, so it reads beside it).
    let measurer = ctx.measurer.clone();
    let env = ApplyEnv::measuring(measurer.as_deref());
    let head = ctx.head(&tx.branch)?;
    if let Some(g) = generation {
        crate::history::check(txn, &tx.branch, g, tx.base_rev)?;
    }
    seen_window::check_cursor(txn, tx, opts.seen_generation.as_ref())?;
    if let Some(expected) = opts.expect_rev
        && expected != head.rev
    {
        return Err(head_moved(tx, expected, head.rev).into());
    }
    if opts.active_only && crate::branch::index::get(txn, &tx.branch)?.is_some_and(|i| i.merged) {
        return Err(CoreError::new(
            "CONFLICT",
            format!(
                "branch {} is merged: the commit asked for an active branch",
                tx.branch
            ),
        )
        .with_details(json!({ "reason": "branchMerged", "txId": tx.tx_id, "branch": tx.branch }))
        .with_fix("commit it on an active branch, or without activeOnly")
        .into());
    }
    if tx.base_rev > head.rev {
        return Err(CoreError::new("BASE_REV_AHEAD", format!("baseRev {} is ahead of head {}", tx.base_rev, head.rev))
            .with_details(json!({ "txId": tx.tx_id, "baseRev": tx.base_rev, "head": head.rev, "branch": tx.branch }))
            .with_fix("read the project head and send its rev as baseRev")
            .into());
    }
    seen_window::check_ahead(tx, head.rev)?;
    // A tx with `seenRev`: its window, refused before any record is read when too long.
    let seen = match tx.seen_rev {
        Some(s) => Some(SeenRead::read(txn, tx, s, head.rev)?),
        None => None,
    };
    let mut ids = Counters::load(txn)?;
    // A stale tx is rebased by the engine in the frame of its base: the tx applied there
    // gives the maps of its own ops, and the re-run at the head is the apply. Below a
    // branch's fork, the frame and the records since come from its ancestors. With `seenRev`
    // the window is judged on the engine's own diff at the base, then the rebased ops must be
    // the ones sent.
    let (tx, applied) = if tx.base_rev < head.rev {
        // `records_since` fills pending diffs first (a seeded rebuild), and the snapshots
        // that writes then serve `state_near_head`.
        let read;
        let since = match &seen {
            Some(w) => w.after(),
            None => {
                read = lineage::records_since(txn, &tx.branch, tx.base_rev)?;
                &read[..]
            }
        };
        let base = lineage::state_near_head(txn, &tx.branch, tx.base_rev, head.rev, &head.project)?;
        let rebased =
            rebase_tx_env(&base, &head.project, tx, since, &mut ids, env).map_err(|e| {
                let e = with_tx_id(e, &tx.tx_id);
                match &seen {
                    Some(w) => w.failed(tx, &base, e),
                    None => seen_window::with_since(e, since),
                }
            })?;
        if let Some(w) = &seen {
            w.judge(
                tx,
                &rebased.own,
                &base,
                &head.project,
                Some(&rebased.tx.ops),
            )?;
        }
        (rebased.tx, rebased.applied)
    } else {
        // The intent names the keys its keyframe ops met (spec §5.12). A tx that cannot be
        // canonicalised fails the apply below with the same error.
        let sent = tx;
        let tx = fin_core::canonicalize(&head.project, tx).unwrap_or_else(|_| tx.clone());
        let applied =
            apply_tx_env(&head.project, &tx, &mut ids, ApplyMode::Client, env).map_err(|e| {
                match &seen {
                    Some(w) => w.failed(sent, &head.project, e),
                    None => e,
                }
            })?;
        if let Some(w) = &seen {
            w.judge(sent, &applied.diff, &head.project, &head.project, None)?;
        }
        (tx, applied)
    };
    ids.save(txn)?;
    // A rewind since the cursor's generation, above its rev (`check_cursor` passed): the
    // own-records advance stops below it, where that generation still holds (#634 re-check).
    let rewound = match (&seen, opts.seen_generation.as_ref()) {
        (Some(_), Some(g)) => crate::history::rewound_from(txn, &tx.branch, g)?,
        _ => None,
    };
    let author = tx.author.clone();
    #[cfg(any(test, feature = "test-hooks"))]
    probe::mark(1);
    // A matte this server placed is referenced from here on (#363): its record entry goes.
    crate::placed_mattes::forget_named(txn, &tx)?;
    let committed = ctx.append(Draft {
        branch: tx.branch.clone(),
        link: Link::Edit,
        intent: tx,
        inverse: applied.inverse,
        bindings: applied.bindings,
        diff: applied.diff,
        project: applied.project,
    })?;
    // The own-records rule (#634): what the author's cursor may move to once this commits.
    ctx.seen_through = seen.as_ref().map(|w| {
        let t = w.through(&author, committed.rev);
        rewound.map_or(t, |from| t.min(from.saturating_sub(1)))
    });
    Ok(committed)
}

/// Test hook (U2 stage 3 Task 0's writer benchmark, `tests/writer_bench.rs`): when this
/// thread's last commit started planning (inside the write transaction, after the dedupe and
/// the fence) and when its planning ended (before the append, the derived rows and the
/// commit). Thread-local, so concurrent stores on other threads do not mix.
#[cfg(any(test, feature = "test-hooks"))]
mod probe {
    use std::cell::Cell;
    use std::time::Instant;

    thread_local! {
        static MARKS: Cell<[Option<Instant>; 2]> = const { Cell::new([None, None]) };
    }

    pub(super) fn mark(i: usize) {
        MARKS.with(|m| {
            let mut v = m.get();
            v[i] = Some(Instant::now());
            m.set(v);
        });
    }

    pub(super) fn take() -> Option<(Instant, Instant)> {
        let [a, b] = MARKS.with(|m| m.replace([None, None]));
        Some((a?, b?))
    }
}

#[cfg(any(test, feature = "test-hooks"))]
impl Store {
    /// Test hook: `(planning started, planning ended)` of this thread's last commit, cleared
    /// by the read ([`probe`]).
    #[doc(hidden)]
    pub fn take_plan_marks_for_test() -> Option<(std::time::Instant, std::time::Instant)> {
        probe::take()
    }
}

/// How a commit is made, beyond the tx itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitOpts {
    /// The branch head the tx was written against (`tx.commit`'s `expectRev`): another head
    /// refuses the commit rather than rebasing it.
    pub expect_rev: Option<u64>,
    /// The generation the write's `seenRev` was read at (arch D41, #303): checked under the
    /// write lock as a base's generation is, against `seenRev`. Required with `seenRev`;
    /// ignored without one (`branch::seen_window::check_cursor` says why).
    pub seen_generation: Option<Generation>,
    /// Refuse the commit on a branch that is `merged` (`CONFLICT {reason: branchMerged}`),
    /// checked in the write transaction: the server's own file facts (#639), which must not make
    /// a merged branch active again, whenever a merge lands.
    pub active_only: bool,
}

/// `CONFLICT {reason: headMoved, expected, head, txId, branch}` (exit 4): the store's refusal
/// of an `expectRev` that is not the head, and `fin apply`'s when its snapshot shows it moved.
pub fn head_moved(tx: &Tx, expected: u64, head: u64) -> CoreError {
    CoreError::new(
        "CONFLICT",
        format!("the branch head is rev {head}, not the expected rev {expected}"),
    )
    .with_details(json!({
        "reason": "headMoved",
        "expected": expected,
        "head": head,
        "txId": tx.tx_id,
        "branch": tx.branch,
    }))
    .with_fix(format!(
        "read the branch at rev {head} (fin log), check the edits still hold, and send them with expect rev {head}; or leave expect out to rebase them"
    ))
}

pub(crate) fn now_ms() -> i64 {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    i64::try_from(ms).unwrap_or(i64::MAX)
}

/// `e` with `details.txId`: every error a stale commit's rebase (`rebase_tx_env`) fails with,
/// so each op's error (fin-core's `at_base`, with `opIndex` and `baseRev`), `SCHEMA_VERSION`,
/// `CONFLICT`, and a damaged record's `INVALID_FORMAT` or `UNBOUND_PLACEHOLDER` (the steps
/// since the base). Each of those codes' details rows declares `txId` (optional), kept by
/// `fin-errors`' `tests/op_relays.rs`: every row with `opIndex` declares it, and the others by
/// name.
fn with_tx_id(mut e: CoreError, tx_id: &str) -> CoreError {
    if let Value::Object(map) = &mut e.details {
        map.insert("txId".to_string(), json!(tx_id));
    }
    e
}

/// `existing`, the commit `tx`'s id names, unless it is outside the commit's scope
/// ([`same_scope`]: D3, readiness audit NODE-7, #305): another author's first, then a record
/// of another kind than an edit (`IDEM_KEY_REUSED {txId, rev, branch, kind}`, as history writes
/// answer, #340), then the `argsHash` and the branch.
fn same_args(
    conn: &rusqlite::Connection,
    tx: &Tx,
    existing: CommittedTx,
) -> Result<CommittedTx, StoreError> {
    let existing = same_author(&tx.author, existing)?;
    // An edit's record holds no link (`db::committed_link`); `Link::Edit` is the same kind.
    if !matches!(existing.link.as_deref(), None | Some(Link::Edit)) {
        return Err(crate::branch::create::key_reused(&existing));
    }
    let bound = existing.tx.branch.clone();
    let args = tx.args_hash.as_deref();
    same_scope(conn, &tx.author, args, &tx.branch, &bound, existing)
}

/// `existing` (the record a keyed request's idempotency key names), unless the request is
/// outside the key's scope (owner decision D3: principal + project + branch + kind + args
/// hash; the project is the store's, the kind each caller's own `Link` check, made after the
/// author and before this: [`same_args`] for a commit, the history handlers for theirs).
/// Checked in this order:
/// - `author`, the request's (the principal as the store knows it: the server stamps every
///   credential principal's, `chain.ts` `stampAuthor`), and the record's differ, both
///   non-empty: `IDEM_KEY_REUSED {txId, rev, author, requestedAuthor}`, first, so another
///   principal's ops never appear (#305);
/// - both hold an `argsHash` and they differ: `IDEM_KEY_REUSED {txId, rev, committedOps}`;
/// - `requested`, the request's branch reference, resolves to another branch than `bound`, the
///   one the key is bound to (the record's own: a commit's, an undo's, a merge's or pick's
///   target, a fork's parent; or the branch a `branchSet` sets): `IDEM_KEY_REUSED {txId, rev,
///   branch, requestedBranch}`.
///
/// One check for every keyed write: a commit and each history write.
pub(crate) fn same_scope(
    conn: &rusqlite::Connection,
    author: &str,
    args_hash: Option<&str>,
    requested: &str,
    bound: &str,
    existing: CommittedTx,
) -> Result<CommittedTx, StoreError> {
    let existing = same_author(author, existing)?;
    let existing = same_args_hash(args_hash, existing)?;
    same_branch(conn, requested, bound, existing)
}

/// `existing`, unless `author` and the record's author are both non-empty and differ: the key
/// is another principal's (D3, #305). The details name both authors, never the record's ops.
pub(crate) fn same_author(author: &str, existing: CommittedTx) -> Result<CommittedTx, StoreError> {
    let theirs = existing.tx.author.as_str();
    if author.is_empty() || theirs.is_empty() || author == theirs {
        return Ok(existing);
    }
    Err(CoreError::new(
        "IDEM_KEY_REUSED",
        format!(
            "txId {} already committed by another author at rev {}",
            existing.tx.tx_id, existing.rev
        ),
    )
    .with_details(json!({
        "txId": existing.tx.tx_id,
        "rev": existing.rev,
        "author": theirs,
        "requestedAuthor": author,
    }))
    .with_fix("use a new idempotency key (txId): this one is another author's")
    .into())
}

/// `existing`, unless the branch reference `r` resolves to another branch than `bound`, the one
/// its key is bound to: `IDEM_KEY_REUSED` (`details {txId, rev, branch, requestedBranch}`). A
/// reference that names no branch now (renamed or archived since) leaves the key's own
/// branch standing: the retry is answered from the log.
fn same_branch(
    conn: &rusqlite::Connection,
    r: &str,
    bound: &str,
    existing: CommittedTx,
) -> Result<CommittedTx, StoreError> {
    if r == bound {
        return Ok(existing);
    }
    match crate::branch::index::resolve(conn, r) {
        Ok(info) if info.id != bound => Err(CoreError::new(
            "IDEM_KEY_REUSED",
            format!(
                "txId {} already committed to branch {} at rev {}, not to {}",
                existing.tx.tx_id, bound, existing.rev, info.id
            ),
        )
        .with_details(json!({
            "txId": existing.tx.tx_id,
            "rev": existing.rev,
            "branch": bound,
            "requestedBranch": info.id,
        }))
        .with_fix("use a new idempotency key (txId) for a commit to another branch")
        .into()),
        _ => Ok(existing),
    }
}

/// `existing` (the record a request's idempotency key names), unless the request and the
/// record's intent both hold an `argsHash` and they differ: `IDEM_KEY_REUSED` (Decision 26).
pub(crate) fn same_args_hash(
    args_hash: Option<&str>,
    existing: CommittedTx,
) -> Result<CommittedTx, StoreError> {
    match (args_hash, existing.tx.args_hash.as_deref()) {
        (Some(ours), Some(theirs)) if ours != theirs => Err(CoreError::new(
            "IDEM_KEY_REUSED",
            format!(
                "txId {} already committed a different command at rev {}",
                existing.tx.tx_id, existing.rev
            ),
        )
        .with_details(json!({
            "txId": existing.tx.tx_id,
            "rev": existing.rev,
            "committedOps": existing.tx.ops,
        }))
        .with_fix("use a new idempotency key (txId) for a different command")
        .into()),
        _ => Ok(existing),
    }
}

/// A tx needs an id to dedupe on and at least one op to be worth a rev.
fn check_shape(tx: &Tx) -> Result<(), CoreError> {
    if tx.tx_id.trim().is_empty() {
        return Err(CoreError::new("INVALID_OP", "transaction txId is empty")
            .with_details(json!({ "field": "txId" }))
            .with_fix("send a non-empty txId (a ULID, or the caller's idempotency key)"));
    }
    if tx.ops.is_empty() {
        return Err(CoreError::new("INVALID_OP", "transaction has no ops")
            .with_details(json!({ "field": "ops", "txId": tx.tx_id }))
            .with_fix("send at least one op"));
    }
    check_args_hash(tx.args_hash.as_deref(), &tx.tx_id)
}

/// A request's `argsHash`, when present, is `blake3:<64 lowercase hex>` (`INVALID_OP`).
pub(crate) fn check_args_hash(args_hash: Option<&str>, tx_id: &str) -> Result<(), CoreError> {
    if let Some(h) = args_hash {
        let hex = h.strip_prefix("blake3:").unwrap_or_default();
        if hex.len() != 64
            || !hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(CoreError::new(
                "INVALID_OP",
                "transaction argsHash is not blake3:<64 lowercase hex>",
            )
            .with_details(json!({ "field": "argsHash", "txId": tx_id }))
            .with_fix(
                "send the blake3 hash of the command input as blake3:<hex>, or no argsHash",
            ));
        }
    }
    Ok(())
}
