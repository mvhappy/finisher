//! `--dry-run`'s answer for a write (spec 4 §4.9.7 question 10): the server's plan, which
//! names the ids the commit mints (`t3_<tag>`), when a server plans (`tx.commit {dryRun:
//! true}`, announced as `tx.commit.dryRun`); offline, or on a server without it, the local plan
//! with `MemIds`, which names bare ids.

use fin_core::{CoreError, MemIds, Tx, apply_tx};
use serde_json::{Value, json};

use super::{Builder, batch_fonts};
use crate::backend::CommitOpts;

impl Builder<'_> {
    /// The dry run's document for `tx` (`pins`: the font pins before the steps' ops): its
    /// bindings and diff, and the minted keyframe keys echoed into `resolved` as a commit's are.
    /// `opts` go to the server's plan (its `expectRev` refuses a head moved since the snapshot).
    /// `None`: the key committed meanwhile, and `self.replay` holds that commit, the answer.
    pub(super) fn dry_answer(
        &mut self,
        tx: &Tx,
        pins: usize,
        mut resolved: Value,
        fonts: Option<Value>,
        opts: &CommitOpts,
    ) -> Result<Option<Value>, CoreError> {
        let planned = match self.backend.dry_run_only() {
            true => None,
            false => (self
                .backend
                .plan_commit(tx, self.base.generation.as_ref(), opts))
            .map_err(|e| self.at_line(e, pins))?,
        };
        // The store answers a committed key's plan with that commit, and nothing in the answer
        // tells it from a plan (`tx.commit {dryRun: true}` carries no marker): a keyed plan
        // looks its key up again, and a commit found is answered as a retry's (spec 4 §3.11,
        // #601).
        if planned.is_some() && self.look_again()? {
            return Ok(None);
        }
        let (bindings, diff) = match planned {
            Some(c) => {
                let sent = Some((tx.ops.as_slice(), pins, self.step_ops.as_slice()));
                let ops = &c.tx.ops;
                let owner =
                    super::super::echo_owner::owner(resolved.is_array(), sent, ops, &self.inputs);
                super::super::keyframe::echo_key(&mut resolved, &c, &owner);
                (c.bindings, c.diff)
            }
            None => {
                let project = &self.base.project;
                let applied = apply_tx(project, tx, &mut MemIds::after(project))?;
                (applied.bindings, applied.diff)
            }
        };
        let mut doc = json!({
            "dryRun": true,
            "txId": tx.tx_id,
            "bindings": bindings,
            "diff": diff,
            "resolved": resolved,
        });
        batch_fonts(&mut doc, fonts);
        Ok(Some(doc))
    }
}
