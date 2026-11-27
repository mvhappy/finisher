//! `project.status`'s `branches[]` ([`BranchStatus`]), each with its own reason (`readOnly`):
//! its subtree's (U2 stage 2, [`crate::scope`]), else `REMOTE_OWNER`, else its lease's (U2
//! stage 3 Task 8, scope: the branch itself). The project's reason is `status.readOnly`.

use rusqlite::params;

use super::BranchStatus;
use crate::{Store, StoreError, db};

impl Store {
    pub(super) fn branch_status(&self) -> Result<Vec<BranchStatus>, StoreError> {
        if self.phase.disconnected.is_some() {
            return Ok(self.disconnected_branches());
        }
        let mut out = vec![];
        let ix = crate::branch::index::load(&self.conn)?;
        // `main` first, then by numeric id (the index's order), then branches without an
        // index row, by name.
        let mut all = db::branches(&self.conn)?;
        let mut ordered: Vec<String> = ix
            .list()
            .into_iter()
            .map(|(_, i)| i.id.clone())
            .filter(|id| all.contains(id))
            .collect();
        all.retain(|b| !ordered.contains(b));
        ordered.append(&mut all);
        for branch in ordered {
            let info = ix
                .get(&branch)
                .map(|i| crate::branch::authority::with_archive(&self.conn, i.clone()))
                .transpose()?;
            let info = info.as_ref();
            let through: Option<i64> = self.conn.query_row(
                "SELECT MAX(seq) FROM txs WHERE branch = ?1 AND exported = 1",
                params![branch],
                |r| r.get(0),
            )?;
            out.push(BranchStatus {
                name: info.map_or_else(|| branch.clone(), |i| i.name.clone()),
                parent: info.and_then(|i| i.parent.clone()),
                fork_seq: info.map_or(0, |i| i.fork_seq),
                state: info.map_or(fin_core::branch::BranchState::Active, |i| i.state()),
                head: self.head_of(&branch),
                generation: crate::history::current(&self.conn, &branch)?,
                exported_through: through.map_or(Ok(0), db::to_u64)?,
                read_only: self.branch_own_read_only(&branch),
                branch,
            });
        }
        Ok(out)
    }

    /// `branch`'s own reason: [`Store::branch_read_only`], else its lease's, else a differing
    /// seed's (#578).
    fn branch_own_read_only(&self, branch: &str) -> Option<crate::BranchReadOnly> {
        let own = |reason| crate::BranchReadOnly {
            reason,
            scope: branch.to_string(),
        };
        self.branch_read_only(branch)
            .or_else(|| self.lease_read_only_of(branch).map(own))
            .or_else(|| {
                // A differing seed's: scoped to the branch whose seed it is (#578).
                let (seed, _) = self.seed_of(branch)?;
                Some(crate::BranchReadOnly {
                    reason: crate::ReadOnlyReason::CatchingUp,
                    scope: seed,
                })
            })
    }

    /// The rows while the database is lost (#762): the branches the head cache knows, `main`
    /// first, each read-only by the project's `DISCONNECTED` reason. Nothing else about a
    /// branch (name, parent, generation) is known without the database.
    fn disconnected_branches(&self) -> Vec<BranchStatus> {
        let heads = self.heads.borrow();
        let mut ids: Vec<&String> = heads.keys().collect();
        ids.sort_by_key(|id| (id.as_str() != crate::MAIN, id.len(), id.as_str().to_owned()));
        ids.into_iter()
            .map(|id| BranchStatus {
                branch: id.clone(),
                name: id.clone(),
                parent: None,
                fork_seq: 0,
                state: fin_core::branch::BranchState::Active,
                head: heads.get(id).map_or(0, |h| h.rev),
                generation: 0,
                exported_through: 0,
                read_only: self.branch_read_only(id),
            })
            .collect()
    }
}
