//! `Builder`'s check of `fin apply`'s `expect.rev` against the snapshot it read (plan 7G
//! Decision 6), before any edit is planned: a head that moved is the answer, not an edit it
//! broke.

use fin_core::CoreError;

use super::super::{Globals, lookup};
use super::Builder;

impl Builder<'_> {
    /// `CONFLICT {reason: headMoved, expected, head, txId, branch}` (exit 4, the store's own
    /// error) when the snapshot's head is not `expected`, checked after [`Builder::look_up`]:
    /// a key that already committed answers its commit instead. A dry run compares with `!=`
    /// (it predicts the commit's refusal from the snapshot); a commit refuses here only a head
    /// past `expected` (revs only grow), and leaves a snapshot behind it (a lagging read) to
    /// the server's `expectRev`.
    pub(crate) fn expect_head(
        &mut self,
        globals: &Globals,
        expected: Option<u64>,
    ) -> Result<(), CoreError> {
        let head = self.base.rev;
        let dry = globals.dry_run || self.backend.dry_run_only();
        let Some(expected) = expected.filter(|e| if dry { *e != head } else { *e < head }) else {
            return Ok(());
        };
        if self.replay.is_some() {
            return Ok(());
        }
        // A keyed attempt whose key committed since it was looked up (another attempt's
        // commit moved the head): that commit is the answer.
        if let Some(key) = self.tx_key.clone().filter(|_| !self.backend.dry_run_only()) {
            match lookup(self.backend, &key) {
                Ok(Some(c)) => return self.adopt(c),
                Err(aside) if aside.code == "TX_SET_ASIDE" => return Err(aside),
                _ => {}
            }
        }
        let mut tx = self.tx(Vec::new());
        tx.tx_id = (globals.idem_key.clone()).unwrap_or_else(|| ulid::Ulid::new().to_string());
        // The store names the branch by id; the reference resolves to it when it can.
        if let Some(id) = (super::super::branch::list(self.backend, true).ok())
            .and_then(|views| super::super::branch::find(&views, &self.branch).ok())
            .and_then(|v| v["id"].as_str().map(str::to_string))
        {
            tx.branch = id;
        }
        Err(fin_store::head_moved(&tx, expected, head))
    }
}
