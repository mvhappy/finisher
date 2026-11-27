//! The one write path (plan 4B Task 7): [`Store::write`] runs a commit or a history
//! operation in one SQLite transaction, and [`WriteCtx::append`] appends each of its records.
//!
//! Every operation resolves the branch it changes with [`WriteCtx::target`], which checks the
//! store's [write guard](crate::guard) inside the transaction, dry runs included.
//!
//! A real write checks, in this order: the dedupe on its first txId, the read-only state, the
//! leases of the branches it changes, acquired if not held and fenced (the full check runs
//! before the database lock is taken, trusted for [`TRUSTS_CHECK`]; [`leases`]), the dedupe
//! again under the lock, each branch's answer as the operation reaches it; then re-checks every
//! fenced lease in memory at the same epoch, and commits. A branch's records carry its own
//! lease's epoch (spec 4 §4.9.3 "Epochs are per branch"). A **dry run**
//! (Decision 26) plans against the local database in a transaction that is rolled back, with
//! no read-only, lease or fence check, so it also works on a follower. It is IMMEDIATE too:
//! planning writes (ids, filled diffs, index rows), and a DEFERRED transaction that read first
//! fails at once with `SQLITE_BUSY` when another connection (a leader beside a follower on the
//! same database) committed in between, where an IMMEDIATE one waits for the busy timeout.
//! Heads the write moved are staged in the context and adopted into the store's cache only
//! after the commit.
//!
//! Not everything a write reads stays inside it: the dedupe answer (`db::find_tx`) and plain
//! reads (`Store::ops_since`) may fill pending diffs ([`crate::diffs`]) outside any write
//! transaction, so those derived diffs persist even around a dry run on a follower. They are
//! what a replay computes, so that changes no state.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use fin_core::branch::BranchInfo;
use fin_core::{CommittedTx, CoreError, Diff, Link, Op, Project, Tx};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use crate::branch::lineage;
use crate::db::{self, SNAPSHOT_EVERY};
use crate::{Head, ReadOnlyReason, Store, StoreError, branch_not_found, refresh};

mod leases;
pub(crate) mod phase;
mod refuse;
pub(crate) use leases::refusal as lease_refusal;
pub(crate) use refuse::writable;

/// How old a passed lease check a write may rely on. Safe because a write only touches the
/// local database: every write to the folder (each segment export) takes its own full check.
/// A record written in the last second of a lease another server has already taken becomes a
/// diverged tail, which import sets aside (spec §3.6 step 7).
pub(crate) const TRUSTS_CHECK: std::time::Duration = std::time::Duration::from_secs(1);

/// What the last [`Store::write`] did (plan D, Decision 22), noted on the store and read with
/// [`Store::take_write_outcome`]: it is the one place that knows whether a write ran, was a
/// retry of a committed txId, or was rolled back as a plan, whatever result type its caller
/// returns. A write that fails leaves no note; a retry loop that writes again overwrites it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    /// Committed.
    Written,
    /// A retry of a committed txId, answered from the log; nothing was written.
    Deduped,
    /// A dry run: planned and rolled back.
    Planned,
}

/// One record to append: its link, intent (`baseRev` = the head it applies to), and the
/// inverse, bindings, diff and resulting project of that apply.
#[derive(Debug, Clone)]
pub(crate) struct Draft {
    pub branch: String,
    pub link: Link,
    pub intent: Tx,
    pub inverse: Vec<Op>,
    pub bindings: BTreeMap<String, String>,
    pub diff: Diff,
    pub project: Project,
}

/// What an operation inside [`Store::write`] works with.
pub(crate) struct WriteCtx<'a> {
    pub txn: &'a Transaction<'a>,
    /// Whether rows are written at lease epochs: not in a dry run or a write whose refusal is
    /// held back (rows at 0, rolled back).
    leased: bool,
    /// Per branch of the write's set ([`leases`]): the epoch its rows are written at, or its
    /// lease's refusal.
    epochs: BTreeMap<String, Result<u64, CoreError>>,
    /// Branches this round changed that are not in its set: the write runs again with them.
    needs: BTreeSet<String>,
    /// A lease refusal this round handed out: the write is refused even if `f` caught it.
    met: Option<CoreError>,
    /// Read by the history operations to shape their reports.
    pub dry_run: bool,
    /// `committedAt` of every record of this write (unix ms).
    pub now: i64,
    cache: &'a mut HashMap<String, Head>,
    staged: HashMap<String, Head>,
    /// `total_changes()` of the connection when the write began: once the transaction has
    /// changed rows (records, ids, filled diffs, index rows), what it reads is no longer
    /// committed state, so heads are not refreshed into the shared cache any more.
    changes_at_start: u64,
    /// Branches whose `merged` flag this write's records can change ([`WriteCtx::settle`]).
    touched: crate::derived::Touched,
    /// The store's measurer ([`crate::Store::set_measurer`]): what this write's re-runs
    /// check caption overflow with.
    pub measurer: Option<std::sync::Arc<dyn fin_core::layout::TextMeasurer>>,
    /// The guard of [`Store::with_guard`] at the write's start ([`crate::guard`]).
    guard: crate::WriteGuard,
    /// What an undo, redo or copy of this write does with an item whose neighbours are both
    /// gone ([`crate::Store::with_when_lost`]).
    pub when_lost: fin_core::rebase::placement::WhenLost,
    /// A commit with `seenRev`: its `seenThrough` (`branch::seen_window`), noted on the store
    /// only when the write is committed ([`crate::Store::take_seen_through`]).
    pub seen_through: Option<u64>,
    /// This server's device hash in the project (`devices::device_hash`): a new branch's
    /// `appender` (spec 4 §4.9.4).
    pub device: String,
    project_id: &'a str,
    /// The branches read-only by their subtree (`crate::scope`).
    scopes: &'a crate::scope::Scopes,
    /// Who this folder may append for (`crate::branch::authority`).
    authority: crate::branch::authority::Authority<'a>,
    /// The lease's refusal, held back while a subtree reason may outrank it (spec 4 §4.9.3):
    /// answered at the first branch this write changes that has none ([`Self::refuse_scoped`]),
    /// or once `f` is done. The write runs rolled back then (`epoch: None`).
    deferred: Option<StoreError>,
}

impl WriteCtx<'_> {
    /// The branch this write changes, for reference `r`: [`writable`], then the guard
    /// ([`crate::guard`]: `BRANCH_PROTECTED`, `BRANCH_NOT_ALLOWED`), inside the transaction.
    pub(crate) fn target(&mut self, r: &str) -> Result<BranchInfo, StoreError> {
        let info = writable(self.txn, r)?;
        self.guarded(&info)?;
        Ok(info)
    }

    /// The head of `branch` as this write sees it: moved by its own appends, else the
    /// database's (`BRANCH_NOT_FOUND` when there is none).
    pub(crate) fn head(&mut self, branch: &str) -> Result<&Head, StoreError> {
        if !self.staged.contains_key(branch) {
            if self.txn.total_changes() == self.changes_at_start {
                // Committed state only: safe to keep in the cache whatever this write does.
                refresh(self.txn, self.cache, branch)?;
                return self
                    .cache
                    .get(branch)
                    .ok_or_else(|| branch_not_found(branch).into());
            }
            // The cached head still is the branch's head in this transaction (no row of it
            // was added or replaced, and no other connection wrote since its partial mark
            // was derived): use it without copying the project.
            if let Some(h) = self.cache.get(branch)
                && h.seen == Some(crate::heads::data_version(self.txn)?)
                && db::latest_rev(self.txn, branch)? == Some(h.rev)
                && lineage::hash_at(self.txn, branch, h.rev)? == h.tip
            {
                return Ok(&self.cache[branch]);
            }
            let mut one = HashMap::new();
            if let Some(h) = self.cache.get(branch) {
                one.insert(branch.to_string(), h.clone());
            }
            refresh(self.txn, &mut one, branch)?;
            let head = one.remove(branch).ok_or_else(|| branch_not_found(branch))?;
            self.staged.insert(branch.to_string(), head);
        }
        Ok(&self.staged[branch])
    }

    /// Writes the `merged` flags this write's appends changed so far (Decision 21), so what
    /// the write reads next sees them. [`Store::write`] settles once more after the
    /// operation.
    pub(crate) fn settle(&mut self) -> Result<(), StoreError> {
        self.touched.settle(self.txn)
    }

    /// Appends `d` at the head of its branch: the record (seq = head + 1, `parentHash` = the
    /// head's tip, the fork hash at a branch's start), its `txs` row at this write's epoch
    /// and its `record_links` row, the branch index row a `branch` or `branchSet` record
    /// changes, a snapshot every [`SNAPSHOT_EVERY`] seqs, and the staged head. Returns the
    /// record as committed, with its link (`None` for an edit).
    pub(crate) fn append(&mut self, d: Draft) -> Result<CommittedTx, StoreError> {
        self.append_placed(d, Vec::new())
    }

    /// [`Self::append`] of a history record that stores where its items went back
    /// (`Record::placements`).
    pub(crate) fn append_placed(
        &mut self,
        d: Draft,
        placements: Vec<fin_core::rebase::placement::Placement>,
    ) -> Result<CommittedTx, StoreError> {
        if d.intent.branch != d.branch {
            return Err(CoreError::new(
                "DB_ERROR",
                format!(
                    "record {} names branch {:?} but is appended to {:?}",
                    d.intent.tx_id, d.intent.branch, d.branch
                ),
            )
            .into());
        }
        let first = matches!(d.link, Link::Branch { .. });
        let head = self.head(&d.branch)?;
        // Older code writes after an additive step only while it has understood every record
        // of the branch (arch D39, owner decision 2026-11-23; `crate::partial`). A new
        // branch's own first record (metadata, no content) is written whatever its fork state
        // (U2 stage 2): the branch then stays partial for its content writes.
        if let Some(mark) = &head.partial
            && !first
        {
            return Err(mark.refusal(&d.branch));
        }
        // A stored `seenRev` asserts the store judged the record (#746): only an edit carries it;
        // a planner that re-runs or rebases a record drops it.
        debug_assert!(
            d.intent.seen_rev.is_none() || matches!(d.link, Link::Edit),
            "record {} carries seenRev but is no edit",
            d.intent.tx_id
        );
        debug_assert_eq!(
            d.intent.base_rev, head.rev,
            "a draft's intent is applied at the head"
        );
        let seq = head.rev + 1;
        let parent = head.tip.clone();
        // This write's own record leaves the mark as it was (none): the head keeps the
        // watermark it was derived at, so the next refresh scans nothing on its account.
        let seen = head.seen;
        let basis = head.basis.clone();
        // A new branch's first record keeps the mark of its fork state (its content writes
        // stay refused while partial); any other append was refused above when marked.
        let partial = if first { head.partial } else { None };
        let mut record = db::new_record(
            seq,
            d.link,
            d.intent.clone(),
            d.inverse,
            d.bindings.clone(),
            parent,
            self.now,
        )?;
        record.placements = placements;
        let link = db::committed_link(&record)?;
        let epoch = self.epoch_of(&d.branch)?;
        let tip = db::insert_tx(self.txn, &d.branch, &record, &d.diff, epoch)?;
        crate::branch::index::absorb(self.txn, &d.branch, seq, &record, &tip)?;
        self.touched.record(&d.branch, link.as_deref());
        // A snapshot of the new head's own state: the head rests on it now.
        let basis = if seq.is_multiple_of(SNAPSHOT_EVERY) {
            let hash = db::insert_snapshot(self.txn, &d.branch, seq, &d.project)?;
            basis.restarted(seq, hash)
        } else {
            basis
        };
        self.staged.insert(
            d.branch,
            Head {
                rev: seq,
                tip: Some(tip),
                project: d.project,
                partial,
                read: None,
                basis,
                seen,
            },
        );
        Ok(CommittedTx {
            rev: seq,
            tx: d.intent,
            diff: d.diff,
            bindings: d.bindings,
            link,
            min_schema_version: fin_core::upgrade::served_floor(
                record.schema_version,
                record.min_schema_version,
            ),
        })
    }
}

/// Whether a record with `tx_id` is committed.
fn committed(conn: &Connection, tx_id: &str) -> Result<bool, StoreError> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM txs WHERE tx_id = ?1")?
        .exists(params![tx_id])?)
}

/// The write path's test hooks ([`Store::before_next_commit_for_test`],
/// [`Store::before_next_lease_check_for_test`]).
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Default)]
pub(crate) struct WriteHooks {
    before_commit: Option<Box<dyn FnOnce() + Send>>,
    before_lease_check: Option<Box<dyn FnOnce() + Send>>,
}

/// One round of a write ([`leases`]): its answer, or the branches it changed outside its set.
enum Round<R> {
    Done(Option<R>),
    Needs(BTreeSet<String>),
}

impl Store {
    /// Runs `f` as one write (module docs). A record with txId `first_tx_id` already
    /// committed answers `Ok(None)` before anything else, without running `f`. Real writes:
    /// the read-only check (`PROJECT_READ_ONLY`), the leases of `targets` (references of the
    /// branches the write changes; [`leases`] finds any others) acquired and fenced, an
    /// IMMEDIATE transaction, `f`, every fenced lease checked in memory at its epoch
    /// (`PROJECT_READ_ONLY`, reason `LEASE_LOST`, `details.branch`), commit; then the heads `f`
    /// moved are cached. `dry_run`: an IMMEDIATE transaction with no read-only, lease or fence
    /// check (rows at epoch 0), `f`, rollback; nothing is cached or consumed. Any error rolls
    /// everything back. `f` may run more than once (each run but the last rolled back). Each
    /// `Ok` return notes its [`WriteOutcome`]; an error leaves none.
    pub(crate) fn write<R>(
        &mut self,
        first_tx_id: &str,
        dry_run: bool,
        targets: &[&str],
        mut f: impl FnMut(&mut WriteCtx<'_>) -> Result<R, StoreError>,
    ) -> Result<Option<R>, StoreError> {
        self.write_outcome = None;
        self.seen_through = None;
        let want = if dry_run {
            BTreeSet::new()
        } else {
            self.resolve_targets(targets)
        };
        // Every lease this write acquires, in any round (and in its folder phase,
        // [`phase`]): all let go if it is refused.
        let (gate, mut taken) = self.take_prepared(dry_run);
        let out = self.write_rounds(first_tx_id, dry_run, want, &mut taken, &mut f);
        if let Err(e) = &out
            && leases::lets_go(e)
        {
            self.release_taken(&taken, gate);
        }
        out
    }

    /// [`Store::write`]'s rounds ([`leases`]), at most [`leases::ROUNDS`].
    fn write_rounds<R>(
        &mut self,
        first_tx_id: &str,
        dry_run: bool,
        mut want: BTreeSet<String>,
        taken: &mut Vec<String>,
        f: &mut impl FnMut(&mut WriteCtx<'_>) -> Result<R, StoreError>,
    ) -> Result<Option<R>, StoreError> {
        let mut needs = BTreeSet::new();
        for _ in 0..leases::ROUNDS {
            match self.write_round(first_tx_id, dry_run, &want, taken, f)? {
                Round::Done(out) => return Ok(out),
                Round::Needs(more) => {
                    want.extend(more.iter().cloned());
                    needs = more;
                }
            }
        }
        Err(self.out_of_rounds(&needs).into())
    }

    fn write_round<R>(
        &mut self,
        first_tx_id: &str,
        dry_run: bool,
        want: &BTreeSet<String>,
        taken: &mut Vec<String>,
        f: &mut impl FnMut(&mut WriteCtx<'_>) -> Result<R, StoreError>,
    ) -> Result<Round<R>, StoreError> {
        // A retry of a committed write is answered whatever the state (it writes nothing).
        if committed(&self.conn, first_tx_id)? {
            self.write_outcome = Some(WriteOutcome::Deduped);
            return Ok(Round::Done(None));
        }
        let mut deferred = None;
        // The reason behind `deferred`, kept after `f` takes the refusal.
        let mut held_back = None;
        let mut fenced = leases::Fenced::default();
        let mut set_refusal = None;
        let leased = if dry_run {
            false
        } else {
            // A twin answers `SERVER_ID_SHARED`, not the lease it released (spec 4 §4.9.1).
            if let Some(e) = self.shared_refusal() {
                return Err(e);
            }
            if let Some(reason) = self.project_read_only() {
                return Err(crate::import::read_only_error(&self.project_id, reason));
            }
            // A device claims its id namespace before its first id (spec 4 §4.9.1).
            if self.namespace.is_none() {
                self.ensure_namespace()?;
            }
            // Acquisitions read the folder: before the database write lock is taken.
            let answer = self.acquire_set(want, taken)?;
            set_refusal = answer.set_refusal.clone();
            // A refused set is refused at its branch (precedence), whatever the gate says.
            let gate = self.gate_refusal(want).filter(|_| set_refusal.is_none());
            if let Some(e) = gate {
                if !self.branch_reasons_possible() {
                    return Err(e.into());
                }
                held_back = Some(e.clone());
                let e = e.into();
                // A subtree reason and `REMOTE_OWNER` outrank the lease's (spec 4 §4.9.3),
                // and which branch this write changes is known only inside `f`: it runs
                // rolled back.
                deferred = Some(e);
            } else {
                // The full fences read the folder (seconds on a slow share): before the lock
                // too; each answer is applied as `f` reaches its branch. A fence marks the write
                // in flight on its branch's activity and keeps it marked until the commit lands
                // or rolls back (no idle release between).
                fenced = self.fence_set(want, answer);
            }
            deferred.is_none()
        };
        // A plan on a device that has claimed nothing (a follower) mints under the tag its
        // claim would take (spec 4 §4.9.1), set in its rolled-back transaction only.
        let planned = if (dry_run || deferred.is_some()) && self.namespace.is_none() {
            Some(crate::devices::planned_tag(&self.conn, &self.device())?)
        } else {
            None
        };
        // IMMEDIATE for dry runs too (module docs).
        let txn = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if committed(&txn, first_tx_id)? {
            drop(txn);
            self.write_outcome = Some(WriteOutcome::Deduped);
            return Ok(Round::Done(None));
        }
        if let Some(tag) = &planned {
            db::set_meta(&txn, crate::counters::NAMESPACE_TAG, tag)?;
        }
        let measurer = self.measurer.clone();
        let mut ctx = WriteCtx {
            measurer,
            guard: self.guard.clone(),
            when_lost: self.when_lost,
            txn: &txn,
            leased,
            epochs: std::mem::take(&mut fenced.epochs),
            needs: BTreeSet::new(),
            met: None,
            dry_run,
            now: crate::commit::now_ms(),
            cache: self.heads.get_mut(),
            staged: HashMap::new(),
            changes_at_start: txn.total_changes(),
            touched: crate::derived::Touched::default(),
            seen_through: None,
            device: crate::devices::device_hash(&self.project_id, &self.server_id),
            project_id: &self.project_id,
            scopes: &self.import.scopes,
            authority: crate::branch::authority::Authority {
                home: self.home,
                claims: &self.import.claims,
                own: crate::devices::device_hash(&self.project_id, &self.server_id),
            },
            deferred,
        };
        let out = f(&mut ctx)?;
        if let Some(e) = ctx.deferred.take() {
            drop(ctx);
            txn.rollback()?;
            return Err(e);
        }
        if let Some(e) = ctx.met.take().or(set_refusal) {
            drop(ctx);
            txn.rollback()?;
            return Err(e.into());
        }
        if !ctx.needs.is_empty() {
            // Branches outside the set: acquired, then the write runs again ([`leases`]).
            let needs = std::mem::take(&mut ctx.needs);
            drop(ctx);
            txn.rollback()?;
            return Ok(Round::Needs(needs));
        }
        ctx.settle()?;
        let WriteCtx {
            staged,
            seen_through,
            ..
        } = ctx;
        if !leased {
            txn.rollback()?;
            if !dry_run {
                // A real write without leases had its refusal held back: `f` met it and may
                // have caught it, but the write is refused all the same, never a silent plan.
                // Unreachable: a real write runs unleased only with its refusal held back.
                debug_assert!(
                    held_back.is_some(),
                    "an unleased real write without a refusal"
                );
                let reason = ReadOnlyReason::LeaseLost;
                let e = held_back
                    .unwrap_or_else(|| crate::import::read_only_core(&self.project_id, reason));
                return Err(e.into());
            }
            self.write_outcome = Some(WriteOutcome::Planned);
            return Ok(Round::Done(Some(out)));
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(f) = self.hooks.before_lease_check.take() {
            f();
        }
        // In memory only, under the lock: still the same leases, not lost since (a beat or
        // another check may have seen a newer claim) and not past their self-fence deadline.
        leases::recheck_set(&self.export.leases, &self.project_id, &fenced)?;
        // The floor across restarts of each epoch this write is the first to commit under,
        // beside its rows (`crate::tick::floor`): committed with them or not at all.
        let raised = crate::tick::raise_in(
            &txn,
            &self.ctl.unraised,
            fenced.fences.iter().map(|(b, _)| b),
        )?;
        #[cfg(any(test, feature = "test-hooks"))]
        if std::mem::take(&mut self.fail_after_apply) {
            // Dropping `txn` rolls back, exactly as a crash before the commit would.
            return Err(CoreError::new(
                "TEST_FAULT",
                "injected failure after apply, before the SQLite commit",
            )
            .into());
        }
        // Held through the commit: a credential ended meanwhile waits for it (`crate::guard`).
        let _live = crate::guard::live_credential(&self.guard)?;
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(f) = self.hooks.before_commit.take() {
            f();
        }
        txn.commit()?;
        self.floors_committed(&raised);
        for b in staged.keys() {
            self.ctl.note_committed(b);
        }
        drop(fenced);
        self.heads.get_mut().extend(staged);
        self.write_outcome = Some(WriteOutcome::Written);
        self.seen_through = seen_through;
        Ok(Round::Done(Some(out)))
    }
}

impl Store {
    /// Test hook: the next write runs `f` once it holds its credential's read lock, just
    /// before the SQLite commit (a write in flight, `crate::guard`).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn before_next_commit_for_test(&mut self, f: impl FnOnce() + Send + 'static) {
        self.hooks.before_commit = Some(Box::new(f));
    }

    /// Test hook: the next real write runs `f` under its database lock right before it checks
    /// its leases in memory (between its fences and its commit, U2 stage 3 Task 6).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn before_next_lease_check_for_test(&mut self, f: impl FnOnce() + Send + 'static) {
        self.hooks.before_lease_check = Some(Box::new(f));
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
