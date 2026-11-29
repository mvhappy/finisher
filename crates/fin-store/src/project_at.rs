//! [`Store::project_at`] (plan 6E Task 7a, Decision 9): a branch's project at a given rev, for a
//! render job's `prepare`, which snapshots the branch at the rev its preflight checked rather than
//! at whatever head the branch has moved to since.

use serde_json::json;

use fin_core::{CoreError, Project};

use crate::{Store, StoreError, branch, branch_not_found, refresh};

/// `REV_UNAVAILABLE {branch, rev, head, reason: afterHead | folded}`.
fn rev_unavailable(branch: &str, rev: u64, head: u64, reason: &str) -> StoreError {
    CoreError::new(
        "REV_UNAVAILABLE",
        format!("branch {branch:?} cannot be read at rev {rev} (its head is rev {head})"),
    )
    .with_details(json!({ "branch": branch, "rev": rev, "head": head, "reason": reason }))
    .with_fix("read the branch at its current head, or at a rev it still holds (a render: run `fin render` again)")
    .into()
}

impl Store {
    /// The project on `branch` (a reference, as [`Store::snapshot`] takes) after `rev`: the head's
    /// own state at the head, else rewound from the head or replayed from the latest snapshot at
    /// or below `rev`, whichever reads fewer records (as history reads do). Writes nothing.
    ///
    /// `REV_UNAVAILABLE {branch, rev, head, reason}` for a rev past the head (`afterHead`) or one
    /// the store can no longer reconstruct (`folded`: no snapshot at or below it and no inverses
    /// that reach it, as after a compaction); `BRANCH_NOT_FOUND`; `DB_ERROR` for damage.
    pub fn project_at(&self, branch: &str, rev: u64) -> Result<Project, StoreError> {
        self.project_and_hash_at(branch, rev).map(|(p, _)| p)
    }

    /// [`Store::project_at`] with the `txHash` of the record at `rev` on the branch's lineage
    /// (`None` at rev 0), read together: a 4B import rewind deletes the rows at seq ≥ R and the
    /// winning line's records take those seqs again, so the rev alone does not name a state.
    pub fn project_and_hash_at(
        &self,
        branch: &str,
        rev: u64,
    ) -> Result<(Project, Option<String>), StoreError> {
        let id = self.resolve_branch(branch)?;
        let mut heads = self.heads.borrow_mut();
        refresh(&self.conn, &mut heads, &id)?;
        let head = heads.get(&id).ok_or_else(|| branch_not_found(branch))?;
        if rev == head.rev {
            return Ok((head.project.clone(), head.tip.clone()));
        }
        if rev > head.rev {
            return Err(rev_unavailable(branch, rev, head.rev, "afterHead"));
        }
        drop(heads);
        let (project, _) = self.state_basis_at(branch, &id, rev)?;
        Ok((project, branch::lineage::hash_at(&self.conn, &id, rev)?))
    }

    /// [`Store::project_at`] of branch id `id` (`branch`: the reference asked for), and the
    /// snapshot basis that state rests on (`crate::basis`): the head's at its rev and when
    /// rewound from it, else the forward build's.
    pub(crate) fn state_basis_at(
        &self,
        branch: &str,
        id: &str,
        rev: u64,
    ) -> Result<(Project, crate::basis::Basis), StoreError> {
        let mut heads = self.heads.borrow_mut();
        refresh(&self.conn, &mut heads, id)?;
        let head = heads.get(id).ok_or_else(|| branch_not_found(branch))?;
        if rev == head.rev {
            return Ok((head.project.clone(), head.basis.clone()));
        }
        if rev > head.rev {
            return Err(rev_unavailable(branch, rev, head.rev, "afterHead"));
        }
        match branch::lineage::near_head(&self.conn, id, rev, head.rev, &head.project) {
            Err(StoreError::Core(e))
                if e.code == "DB_ERROR" && e.details["reason"] == branch::lineage::NO_SNAPSHOT =>
            {
                Err(rev_unavailable(branch, rev, head.rev, "folded"))
            }
            Ok((project, basis)) => Ok((project, basis.unwrap_or_else(|| head.basis.clone()))),
            Err(e) => Err(e),
        }
    }
}
