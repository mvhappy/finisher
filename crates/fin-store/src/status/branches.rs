//! `project.status`'s `branches[]` ([`BranchStatus`]), each with its subtree reason
//! (`readOnly`, U2 stage 2, [`crate::scope`]).

use rusqlite::params;

use super::BranchStatus;
use crate::{Store, StoreError, db};

impl Store {
    pub(super) fn branch_status(&self) -> Result<Vec<BranchStatus>, StoreError> {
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
                read_only: self.branch_read_only(&branch),
                branch,
            });
        }
        Ok(out)
    }
}
