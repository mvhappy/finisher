//! The write path's refusals ([`super`] module docs): the guard, the subtree, `REMOTE_OWNER`,
//! the lease's held-back refusal, `CATCHING_UP`, a partial branch, and [`writable`].

use fin_core::CoreError;
use fin_core::branch::BranchInfo;
use rusqlite::Connection;

use super::WriteCtx;
use crate::StoreError;
use crate::db;

impl WriteCtx<'_> {
    /// The guard's check of `info`, a branch this write changes through another branch's
    /// log (a `branchSet` on its parent's).
    ///
    /// A branch this Finisher reads only in part (arch D39, `crate::partial`) is refused here,
    /// before anything is applied: `NEWER_FORMAT` `{class: "additive"}`.
    ///
    /// A branch held here as a relay (spec 4 §4.9.4 `relayFor`, `crate::tick::relay`) is
    /// refused `REMOTE_OWNER` as any foreign branch: its lease passes the lease's checks, but a
    /// lease is no authority, and the relay adds nothing to the order.
    pub(crate) fn guarded(&mut self, info: &BranchInfo) -> Result<(), StoreError> {
        self.refuse_subtree(&info.id)?;
        if !self.dry_run
            && let Some(a) = self.authority.foreign(self.txn, &info.id)?
        {
            return Err(crate::branch::authority::refusal(
                self.project_id,
                &info.id,
                &a,
            ));
        }
        self.refuse_deferred()?;
        self.refuse_lease(&info.id)?;
        crate::guard::check(&self.guard, info)?;
        self.refuse_catching_up(&info.id)?;
        self.refuse_partial(&info.id)
    }

    /// `PROJECT_READ_ONLY` when branch `id` is read-only by its subtree (`crate::scope`,
    /// `details {reason, projectId, branch, scope}`); else the lease's refusal held back for
    /// it, if any. Dry runs are never refused.
    pub(crate) fn refuse_scoped(&mut self, id: &str) -> Result<(), StoreError> {
        self.refuse_subtree(id)?;
        self.refuse_deferred()
    }

    fn refuse_subtree(&self, id: &str) -> Result<(), StoreError> {
        match self.scopes.get(id) {
            Some(s) if !self.dry_run => Err(crate::scope::error(self.project_id, id, s)),
            _ => Ok(()),
        }
    }

    /// The lease's refusal of branch `id` (`LEASE_HELD`, `LEASE_LOST`), after the subtree and
    /// `REMOTE_OWNER` (spec 4 §4.9.3 precedence). A branch outside the write's set is noted for
    /// the next round ([`super::leases`]).
    pub(crate) fn refuse_lease(&mut self, id: &str) -> Result<(), StoreError> {
        if !self.leased {
            return Ok(());
        }
        match self.epochs.get(id) {
            Some(Ok(_)) => Ok(()),
            Some(Err(e)) => {
                self.met.get_or_insert_with(|| e.clone());
                Err(e.clone().into())
            }
            None => {
                self.needs.insert(id.to_string());
                Ok(())
            }
        }
    }

    /// The epoch branch `id`'s rows are written at: its lease's (0 in a dry run or a round
    /// rolled back for a branch outside its set).
    pub(crate) fn epoch_of(&mut self, id: &str) -> Result<u64, StoreError> {
        if !self.leased {
            return Ok(0);
        }
        match self.epochs.get(id) {
            Some(Ok(e)) => Ok(*e),
            Some(Err(e)) => {
                self.met.get_or_insert_with(|| e.clone());
                Err(e.clone().into())
            }
            None => {
                self.needs.insert(id.to_string());
                Ok(0)
            }
        }
    }

    fn refuse_deferred(&mut self) -> Result<(), StoreError> {
        match self.deferred.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// `PROJECT_READ_ONLY` (`CATCHING_UP`) when branch `id`, written to or read as a merge,
    /// pick, drop or fork source, rests on a differing seed (#578, spec §3.8). A dry run is
    /// not refused: like every read-only reason, it only plans.
    pub(crate) fn refuse_catching_up(&self, id: &str) -> Result<(), StoreError> {
        if self.dry_run {
            return Ok(());
        }
        match crate::diffs::catching_up(self.txn, id)? {
            Some(seed) => {
                let failed = db::meta(self.txn, crate::diffs::SEED_REBUILD_FAILED)?;
                Err(crate::import::catching_up_error(
                    self.project_id,
                    id,
                    &seed,
                    failed.as_deref(),
                ))
            }
            None => Ok(()),
        }
    }

    /// `NEWER_FORMAT` `{class: "additive"}` when branch `id` is partial (`crate::partial`):
    /// older code writes after an additive step only while it has understood every record
    /// (owner decision 2026-11-23).
    pub(crate) fn refuse_partial(&mut self, id: &str) -> Result<(), StoreError> {
        match self.head(id)?.partial {
            Some(mark) => Err(mark.refusal(id)),
            None => Ok(()),
        }
    }
}

/// The branch a write appends content to, for reference `r` (Decision 12): `BRANCH_NOT_FOUND`,
/// `DB_ERROR` for a branch with rows but no index row (reads take it as a root; a write
/// would grow history the log cannot explain), or `BRANCH_ARCHIVED` (`details {branch, name}`, `fix` to restore it) for an archived one
/// (Decision 13). Resolved under the write lock, before the write reads a head.
pub(crate) fn writable(conn: &Connection, r: &str) -> Result<BranchInfo, StoreError> {
    let info = match crate::branch::index::resolve(conn, r) {
        Ok(info) => info,
        Err(e) => {
            // An orphan (U2 stage 2, spec 4 §4.9.2): `details.reason: orphaned`.
            if e.code() == "BRANCH_NOT_FOUND"
                && let Some(orphan) = crate::import::orphan_refusal(conn, r)?
            {
                return Err(orphan);
            }
            return Err(e);
        }
    };
    if info.parent.is_none() && info.id != crate::MAIN {
        // Rows without an index row: readable as a root, never written to (`DB_ERROR`, the
        // fix is a rebuild).
        return Err(crate::branch::index::missing(&info.id));
    }
    if info.archived {
        return Err(CoreError::new(
            "BRANCH_ARCHIVED",
            format!("branch {}#{} is archived", info.name, info.id),
        )
        .with_details(serde_json::json!({ "branch": info.id, "name": info.name }))
        .with_fix(format!("fin branch archive {} --restore", info.id))
        .into());
    }
    Ok(info)
}
