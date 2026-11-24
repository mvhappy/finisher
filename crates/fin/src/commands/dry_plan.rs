//! `--dry-run`'s answer for a write (spec 4 §4.9.7 question 10): the server's plan, which
//! names the ids the commit mints (`t3_<tag>`), when a server plans (`tx.commit {dryRun:
//! true}`, announced as `tx.commit.dryRun`); offline, or on a server without it, the local plan
//! with `MemIds`, which names bare ids.

use fin_core::{CoreError, MemIds, Tx, apply_tx};
use serde_json::{Value, json};

use super::{Builder, batch_fonts};
use crate::backend::{CommitOpts, ServerPlan};

impl Builder<'_> {
    /// The dry run's document for `tx` (`pins`: the font pins before the steps' ops): its
    /// bindings and diff, and the minted keyframe keys echoed into `resolved` as a commit's are.
    /// `opts` go to the server's plan (its `expectRev` refuses a head moved since the snapshot).
    /// `None`: the key committed meanwhile, and `self.replay` holds that commit, the answer.
    /// A planning failure is answered by that commit when the key made one meanwhile (#386);
    /// the lookup's own failure is the answer as it is (no lookup again, #617).
    pub(super) fn dry_answer(
        &mut self,
        tx: &Tx,
        pins: usize,
        mut resolved: Value,
        fonts: Option<Value>,
        opts: &CommitOpts,
    ) -> Result<Option<Value>, CoreError> {
        let planned = match self.backend.dry_run_only() {
            true => Ok(None),
            false => (self
                .backend
                .plan_commit(tx, self.base.generation.as_ref(), opts))
            .map_err(|e| self.at_line(e, pins)),
        };
        let planned = match planned {
            Ok(p) => p,
            Err(e) => return self.committed_or(e),
        };
        if let Some(p) = &planned
            && self.planned_commit(p)?
        {
            return Ok(None);
        }
        let (bindings, diff) = match planned {
            Some(ServerPlan { commit: c, .. }) => {
                let sent = Some((tx.ops.as_slice(), pins, self.step_ops.as_slice()));
                let ops = &c.tx.ops;
                let owner =
                    super::super::echo_owner::owner(resolved.is_array(), sent, ops, &self.inputs);
                super::super::keyframe::echo_key(&mut resolved, &c, &owner);
                (c.bindings, c.diff)
            }
            None => {
                let project = &self.base.project;
                match apply_tx(project, tx, &mut MemIds::after(project)) {
                    Ok(applied) => (applied.bindings, applied.diff),
                    Err(e) => return self.committed_or(e),
                }
            }
        };
        let mut doc = json!({
            "kind": "planned",
            "dryRun": true,
            "txId": tx.tx_id,
            "bindings": bindings,
            "diff": diff,
            "resolved": resolved,
        });
        batch_fonts(&mut doc, fonts);
        Ok(Some(doc))
    }

    /// Whether the server's answer is the key's commit, not a plan (then `self.replay` holds
    /// it): the store answers a committed key's plan with that commit (spec 4 §3.11). A server
    /// that marks it says so (`deduped`, #617), and its commit is checked as a lookup's is
    /// (another author's, command's or branch's is `IDEM_KEY_REUSED`); an older server's
    /// unmarked answer is told from a plan by looking the key up again (#601).
    fn planned_commit(&mut self, p: &ServerPlan) -> Result<bool, CoreError> {
        match p.deduped {
            Some(true) => self.adopt(p.commit.clone()).map(|()| true),
            Some(false) => Ok(false),
            None => self.look_again(),
        }
    }

    /// A planning failure `e`: `None` when the key committed meanwhile (`self.replay` holds the
    /// commit), else `e`.
    fn committed_or(&mut self, e: CoreError) -> Result<Option<Value>, CoreError> {
        match self.look_again()? {
            true => Ok(None),
            false => Err(e),
        }
    }
}
